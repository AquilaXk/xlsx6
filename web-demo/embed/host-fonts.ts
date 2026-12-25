/**
 * ConsorsOffice `host-fonts-v1` (PD-128) bridge over MessagePort.
 *
 * Sandboxed iframes (`Origin: null`) cannot read local OS fonts. This bridge requests
 * validated TrueType/OpenType font faces from the ConsorsOffice shell over `MessagePort`:
 *   - `{ reason: 'shell_fonts', requestId, op: 'list' }`
 *   - `{ reason: 'shell_fonts', requestId, op: 'read', face, revision }`
 * and injects received transferable `ArrayBuffer` bytes into `Xlsx6Session.registerFontBytes`
 * (and optional browser `FontFaceSet` when running inside a browser DOM).
 */

export const HOST_FONTS_PROTOCOL = 'host-fonts-v1' as const;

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
      this._port.postMessage({ reason: 'shell_fonts', requestId, ...payload });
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
