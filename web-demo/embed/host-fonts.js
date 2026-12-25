/**
 * ConsorsOffice `host-fonts-v1` (PD-128) bridge over MessagePort.
 */

export const HOST_FONTS_PROTOCOL = 'host-fonts-v1';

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
      this._port.postMessage({ reason: 'shell_fonts', requestId, ...payload });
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
