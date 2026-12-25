/**
 * ConsorsOffice `host-fonts-v1` (PD-128) bridge over MessagePort.
 *
 * Sandboxed iframes (`Origin: null`) cannot read local OS fonts. This module provides:
 * - `createShellFontBridge` + `syncHostFontsToWasm`: exact ConsorsOffice `host-fonts-v1`
 *   relay emitting `{ schemaVersion: 1, reason: 'shell_fonts', requestId, op: 'list' | 'read', ... }`
 *   and resolving via `hostFontsReply` RPC.
 * - `HostFontsBridge`: legacy direct MessagePort bridge kept exported for backwards compatibility.
 */

export const HOST_FONTS_PROTOCOL = 'host-fonts-v1' as const;
export const SHELL_FONTS_REASON = 'shell_fonts' as const;
export const FONT_REQUEST_TIMEOUT_MS = 20_000;
const REPLY_KEYS: readonly string[] = ['requestId', 'list', 'data', 'error'];

export interface HostFontFaceMeta {
  /** Opaque shell identifier for this font face (never a raw filesystem path). */
  id: string;
  /** Logical family name (e.g. "Liberation Sans", "Carlito", "Noto Sans KR"). */
  family: string;
  weight?: number;
  style?: 'normal' | 'italic' | 'oblique';
  faceIndex?: number;
}

export interface HostFontSnapshot {
  revision: string;
  faces: readonly HostFontFaceMeta[];
}

export interface HostFontData {
  bytes: ArrayBuffer;
  faceIndex: number;
}

export type ShellFontsRequest =
  | {
      schemaVersion: 1;
      reason: typeof SHELL_FONTS_REASON;
      requestId: number;
      op: 'list';
    }
  | {
      schemaVersion: 1;
      reason: typeof SHELL_FONTS_REASON;
      requestId: number;
      op: 'read';
      face: string;
      revision: string;
    };

export type ShellFontsSink = (request: ShellFontsRequest) => void;

export interface HostFontProvider {
  getSnapshot(signal?: AbortSignal): Promise<HostFontSnapshot>;
  readFace(face: string, revision: string, signal?: AbortSignal): Promise<HostFontData>;
  subscribe(listener: () => void): () => void;
}

export interface ShellFontBridge {
  provider: HostFontProvider;
  relay: {
    add(sink: ShellFontsSink): () => void;
  };
  reply(params: unknown): { accepted: boolean };
  pendingCount(): number;
  dispose(): void;
}

export interface HostFontSyncResult {
  revision: string;
  registeredCount: number;
  families: string[];
}

export interface HostFontSyncOptions {
  /** Also register loaded faces via browser FontFace / document.fonts when available. */
  registerBrowserFontFace?: boolean;
  /** Optional filter selecting which catalog faces to load. */
  filter?: (face: HostFontFaceMeta) => boolean;
  signal?: AbortSignal;
}

export interface HostFontDescriptor {
  face: string;
  family: string;
  bold?: boolean;
  italic?: boolean;
  faceIndex?: number;
  revision?: string;
}

export interface HostFontReadReply {
  requestId: string;
  ok: boolean;
  face?: string;
  family?: string;
  faceIndex?: number;
  revision?: string;
  buffer?: ArrayBuffer;
  error?: string;
}

export interface HostFontTargetSession {
  registerFontBytes(fontBytes: Uint8Array | ArrayBuffer, faceIndex?: number): number;
}

interface PendingWaiter {
  resolve: (reply: Record<string, unknown>) => void;
  reject: (error: Error) => void;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function isFaceMeta(value: unknown): value is HostFontFaceMeta {
  return (
    isRecord(value) &&
    typeof value.id === 'string' &&
    value.id.length > 0 &&
    typeof value.family === 'string' &&
    value.family.length > 0
  );
}

function isSnapshotShape(value: Record<string, unknown>): value is Record<string, unknown> & HostFontSnapshot {
  return (
    typeof value.revision === 'string' &&
    value.revision.length > 0 &&
    Array.isArray(value.faces) &&
    value.faces.every(isFaceMeta)
  );
}

export function createShellFontBridge(timeoutMs?: number): ShellFontBridge {
  const effectiveTimeoutMs = timeoutMs ?? FONT_REQUEST_TIMEOUT_MS;
  const sinks = new Set<ShellFontsSink>();
  const waiting = new Map<number, PendingWaiter>();
  let lastId = 0;

  function ask(
    buildRequest: (requestId: number) => ShellFontsRequest,
    signal?: AbortSignal,
  ): Promise<Record<string, unknown>> {
    if (signal?.aborted) {
      return Promise.reject(new Error('Host font request aborted'));
    }
    if (sinks.size === 0) {
      return Promise.reject(new Error('No shell font sink is attached'));
    }
    const requestId = ++lastId;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(
        () => settleError(new Error('Host font request timed out')),
        effectiveTimeoutMs,
      );
      const onAbort = (): void => {
        settleError(new Error('Host font request aborted'));
      };
      const cleanup = (): void => {
        clearTimeout(timer);
        if (signal) {
          signal.removeEventListener('abort', onAbort);
        }
        waiting.delete(requestId);
      };
      const settleError = (err: Error): void => {
        cleanup();
        reject(err);
      };
      if (signal) {
        signal.addEventListener('abort', onAbort, { once: true });
      }
      waiting.set(requestId, {
        resolve: (reply) => {
          cleanup();
          resolve(reply);
        },
        reject: settleError,
      });
      const message = buildRequest(requestId);
      for (const sink of sinks) {
        sink(message);
      }
    });
  }

  const provider: HostFontProvider = {
    async getSnapshot(signal?: AbortSignal): Promise<HostFontSnapshot> {
      const reply = await ask(
        (requestId) => ({
          schemaVersion: 1,
          reason: SHELL_FONTS_REASON,
          requestId,
          op: 'list',
        }),
        signal,
      );
      if (!isRecord(reply.list) || !isSnapshotShape(reply.list)) {
        throw new Error('Shell sent an invalid host font list');
      }
      return reply.list;
    },

    async readFace(face: string, revision: string, signal?: AbortSignal): Promise<HostFontData> {
      if (!face || !revision) {
        throw new Error('readFace requires non-empty face id and revision');
      }
      const reply = await ask(
        (requestId) => ({
          schemaVersion: 1,
          reason: SHELL_FONTS_REASON,
          requestId,
          op: 'read',
          face,
          revision,
        }),
        signal,
      );
      const data = reply.data;
      if (
        !isRecord(data) ||
        !(data.bytes instanceof ArrayBuffer) ||
        data.bytes.byteLength === 0 ||
        !Number.isSafeInteger(data.faceIndex) ||
        (data.faceIndex as number) < 0
      ) {
        throw new Error('Shell sent invalid host font data');
      }
      return { bytes: data.bytes, faceIndex: data.faceIndex as number };
    },

    subscribe(): () => void {
      return () => {};
    },
  };

  return {
    provider,
    relay: {
      add(sink: ShellFontsSink): () => void {
        sinks.add(sink);
        return () => {
          sinks.delete(sink);
        };
      },
    },
    reply(params: unknown): { accepted: boolean } {
      if (!isRecord(params)) {
        throw new Error('hostFontsReply params must be an object');
      }
      for (const key of Object.keys(params)) {
        if (!REPLY_KEYS.includes(key)) {
          throw new Error(`hostFontsReply params contains unknown field: ${key}`);
        }
      }
      const requestId = params.requestId;
      if (!Number.isSafeInteger(requestId)) {
        throw new Error('hostFontsReply requestId must be a safe integer');
      }
      const waiter = waiting.get(requestId as number);
      if (!waiter) {
        return { accepted: false };
      }
      if (typeof params.error === 'string') {
        waiter.reject(new Error(`Shell refused host font request: ${params.error}`));
      } else {
        waiter.resolve(params);
      }
      return { accepted: true };
    },
    pendingCount(): number {
      return waiting.size;
    },
    dispose(): void {
      for (const waiter of [...waiting.values()]) {
        waiter.reject(new Error('ShellFontBridge disposed'));
      }
      waiting.clear();
      sinks.clear();
    },
  };
}

/**
 * Fetches the shell's host-fonts-v1 catalog and registers every selected font face
 * into the WASM session/engine (`registerFontBytes`) and optionally browser `FontFace`.
 */
export async function syncHostFontsToWasm(
  target: HostFontTargetSession,
  provider: HostFontProvider,
  options?: HostFontSyncOptions,
): Promise<HostFontSyncResult> {
  const snapshot = await provider.getSnapshot(options?.signal);
  const families: string[] = [];
  let registeredCount = 0;

  for (const face of snapshot.faces) {
    if (options?.filter && !options.filter(face)) {
      continue;
    }
    const fontData = await provider.readFace(face.id, snapshot.revision, options?.signal);
    const bytesCopy = new Uint8Array(fontData.bytes);
    const count = target.registerFontBytes(bytesCopy, fontData.faceIndex);
    if (count > 0) {
      registeredCount += 1;
      families.push(face.family);
    }

    if (
      options?.registerBrowserFontFace &&
      typeof FontFace !== 'undefined' &&
      typeof document !== 'undefined' &&
      document.fonts
    ) {
      try {
        const browserFace = new FontFace(face.family, bytesCopy, {
          weight: face.weight ? String(face.weight) : '400',
          style: face.style ?? 'normal',
        });
        const loaded = await browserFace.load();
        document.fonts.add(loaded);
      } catch {
        // Browser FontFace registration is best-effort; WASM rasterization already has the bytes.
      }
    }
  }

  return {
    revision: snapshot.revision,
    registeredCount,
    families,
  };
}

export class HostFontsBridge {
  private readonly _port: MessagePort;
  private readonly _pending = new Map<string, { resolve: (v: any) => void; reject: (e: Error) => void }>();
  private readonly _loaded = new Set<string>();
  private _seq = 0;

  constructor(port: MessagePort) {
    this._port = port;
    this._onMessage = this._onMessage.bind(this);
    this._port.addEventListener?.('message', this._onMessage);
    this._port.start?.();
  }

  private _onMessage(ev: MessageEvent) {
    const data = ev.data;
    if (!data || typeof data !== 'object' || data.reason !== 'shell_fonts_response') {
      return;
    }
    const pending = this._pending.get(String(data.requestId));
    if (!pending) return;
    this._pending.delete(String(data.requestId));
    if (data.ok) {
      pending.resolve(data);
    } else {
      pending.reject(new Error(String(data.error ?? 'host-fonts-v1 request failed')));
    }
  }

  private _request<T>(payload: Record<string, unknown>, timeoutMs = 5000): Promise<T> {
    const requestId = `hf-${++this._seq}`;
    return new Promise<T>((resolve, reject) => {
      const timer = setTimeout(() => {
        this._pending.delete(requestId);
        reject(new Error(`host-fonts-v1 timeout (${timeoutMs} ms) for ${String(payload.op)}`));
      }, timeoutMs);
      this._pending.set(requestId, {
        resolve: (val) => {
          clearTimeout(timer);
          resolve(val);
        },
        reject: (err) => {
          clearTimeout(timer);
          reject(err);
        },
      });
      this._port.postMessage({ schemaVersion: 1, reason: SHELL_FONTS_REASON, requestId, ...payload });
    });
  }

  async listFonts(timeoutMs = 5000): Promise<HostFontDescriptor[]> {
    const res = await this._request<{ fonts?: HostFontDescriptor[] }>({ op: 'list' }, timeoutMs);
    return Array.isArray(res.fonts) ? res.fonts : [];
  }

  async readFont(face: string, revision = '1', timeoutMs = 5000): Promise<HostFontReadReply> {
    return this._request<HostFontReadReply>({ op: 'read', face, revision }, timeoutMs);
  }

  async syncHostFontsToSession(
    session: HostFontTargetSession,
    preferredFaces?: readonly string[]
  ): Promise<{ registered: number; faces: string[] }> {
    const catalog = await this.listFonts();
    const targets = preferredFaces && preferredFaces.length > 0
      ? catalog.filter((d) => preferredFaces.includes(d.face) || preferredFaces.includes(d.family))
      : catalog;

    const faces: string[] = [];
    let registered = 0;
    for (const desc of targets) {
      const cacheKey = `${desc.face}@${desc.revision ?? '1'}`;
      if (this._loaded.has(cacheKey)) continue;
      const reply = await this.readFont(desc.face, desc.revision ?? '1');
      if (reply.buffer instanceof ArrayBuffer && reply.buffer.byteLength > 0) {
        const count = session.registerFontBytes(reply.buffer, reply.faceIndex ?? desc.faceIndex ?? 0);
        if (count > 0) {
          this._loaded.add(cacheKey);
          faces.push(desc.face);
          registered = count;
          if (typeof FontFace === 'function' && typeof document !== 'undefined' && document.fonts) {
            try {
              const ff = new FontFace(desc.family, reply.buffer.slice(0));
              await ff.load();
              document.fonts.add(ff);
            } catch {
              // Browser FontFace is optional; WASM TrueType engine already has the exact font bytes.
            }
          }
        }
      }
    }
    return { registered, faces };
  }

  dispose() {
    this._port.removeEventListener?.('message', this._onMessage);
    for (const [, p] of this._pending) {
      p.reject(new Error('HostFontsBridge disposed'));
    }
    this._pending.clear();
  }
}
