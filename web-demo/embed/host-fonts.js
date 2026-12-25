/**
 * ConsorsOffice `host-fonts-v1` (PD-128) bridge over MessagePort.
 */

export const HOST_FONTS_PROTOCOL = 'host-fonts-v1';
export const SHELL_FONTS_REASON = 'shell_fonts';
export const FONT_REQUEST_TIMEOUT_MS = 20_000;
const REPLY_KEYS = ['requestId', 'list', 'data', 'error'];

function isRecord(value) {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function isFaceMeta(value) {
  return (
    isRecord(value) &&
    typeof value.id === 'string' &&
    value.id.length > 0 &&
    typeof value.family === 'string' &&
    value.family.length > 0
  );
}

function isSnapshotShape(value) {
  return (
    typeof value.revision === 'string' &&
    value.revision.length > 0 &&
    Array.isArray(value.faces) &&
    value.faces.every(isFaceMeta)
  );
}

export function createShellFontBridge(timeoutMs) {
  const effectiveTimeoutMs = timeoutMs ?? FONT_REQUEST_TIMEOUT_MS;
  const sinks = new Set();
  const waiting = new Map();
  let lastId = 0;

  function ask(buildRequest, signal) {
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
        effectiveTimeoutMs
      );
      const onAbort = () => {
        settleError(new Error('Host font request aborted'));
      };
      const cleanup = () => {
        clearTimeout(timer);
        if (signal) {
          signal.removeEventListener('abort', onAbort);
        }
        waiting.delete(requestId);
      };
      const settleError = (err) => {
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

  const provider = {
    async getSnapshot(signal) {
      const reply = await ask(
        (requestId) => ({
          schemaVersion: 1,
          reason: SHELL_FONTS_REASON,
          requestId,
          op: 'list',
        }),
        signal
      );
      if (!isRecord(reply.list) || !isSnapshotShape(reply.list)) {
        throw new Error('Shell sent an invalid host font list');
      }
      return reply.list;
    },

    async readFace(face, revision, signal) {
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
        signal
      );
      const data = reply.data;
      if (
        !isRecord(data) ||
        !(data.bytes instanceof ArrayBuffer) ||
        data.bytes.byteLength === 0 ||
        !Number.isSafeInteger(data.faceIndex) ||
        data.faceIndex < 0
      ) {
        throw new Error('Shell sent invalid host font data');
      }
      return { bytes: data.bytes, faceIndex: data.faceIndex };
    },

    subscribe() {
      return () => {};
    },
  };

  return {
    provider,
    relay: {
      add(sink) {
        sinks.add(sink);
        return () => {
          sinks.delete(sink);
        };
      },
    },
    reply(params) {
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
      const waiter = waiting.get(requestId);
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
    pendingCount() {
      return waiting.size;
    },
    dispose() {
      for (const waiter of [...waiting.values()]) {
        waiter.reject(new Error('ShellFontBridge disposed'));
      }
      waiting.clear();
      sinks.clear();
    },
  };
}

export async function syncHostFontsToWasm(target, provider, options) {
  const snapshot = await provider.getSnapshot(options?.signal);
  const families = [];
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
        // Optional browser FontFace registration; WASM engine already owns the bytes.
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
  constructor(port) {
    this._port = port;
    this._pending = new Map();
    this._loaded = new Set();
    this._seq = 0;
    this._onMessage = this._onMessage.bind(this);
    this._port.addEventListener?.('message', this._onMessage);
    this._port.start?.();
  }

  _onMessage(ev) {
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

  _request(payload, timeoutMs = 5000) {
    const requestId = `hf-${++this._seq}`;
    return new Promise((resolve, reject) => {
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

  async listFonts(timeoutMs = 5000) {
    const res = await this._request({ op: 'list' }, timeoutMs);
    return Array.isArray(res.fonts) ? res.fonts : [];
  }

  async readFont(face, revision = '1', timeoutMs = 5000) {
    return this._request({ op: 'read', face, revision }, timeoutMs);
  }

  async syncHostFontsToSession(session, preferredFaces) {
    const catalog = await this.listFonts();
    const targets = preferredFaces && preferredFaces.length > 0
      ? catalog.filter((d) => preferredFaces.includes(d.face) || preferredFaces.includes(d.family))
      : catalog;

    const faces = [];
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
              // Optional browser FontFace registration; WASM engine already owns the bytes.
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
