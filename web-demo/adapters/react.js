/**
 * React adapter for `@aquilaxk/xlsx6-wasm` (compatible with React 18/19 without hard-bundling React).
 *
 * Pass your application's `React` module into `createXlsx6ReactAdapter(React)` to obtain a
 * real `<Xlsx6Studio>` component + `useXlsx6Session` hook that paints WASM zero-copy RGBA8
 * framebuffers directly onto an `<canvas>` element.
 */

import { loadXlsx6Wasm } from '../dist/index.js';

export function paintRgbaToCanvas(canvas, rgba, width, height) {
  if (!canvas || width <= 0 || height <= 0 || rgba.byteLength !== width * height * 4) {
    return false;
  }
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext('2d');
  if (!ctx) return false;
  const clamped = rgba instanceof Uint8ClampedArray
    ? rgba
    : new Uint8ClampedArray(rgba.buffer, rgba.byteOffset, rgba.byteLength);
  const isShared = typeof SharedArrayBuffer === 'function' && clamped.buffer instanceof SharedArrayBuffer;
  const pixelData = isShared ? new Uint8ClampedArray(clamped) : clamped;
  const imgData = new ImageData(pixelData, width, height);
  ctx.putImageData(imgData, 0, 0);
  return true;
}

export function createXlsx6ReactAdapter(React) {
  const { createElement, useEffect, useRef, useState } = React;

  function useXlsx6Session(options = {}) {
    const [session, setSession] = useState(null);
    const [state, setState] = useState(null);
    const [error, setError] = useState(null);

    useEffect(() => {
      let alive = true;
      let activeSession = null;
      (async () => {
        try {
          const engine = await loadXlsx6Wasm(options.wasmSource);
          if (!alive) return;
          activeSession = options.blank ? engine.createBlankSession() : engine.createSession();
          if (Array.isArray(options.fonts)) {
            for (const f of options.fonts) {
              activeSession.registerFontBytes(f.bytes, f.faceIndex ?? 0);
            }
          }
          const reply = options.initialBytes
            ? activeSession.loadFile(options.initialBytes, options.format ?? 'xlsx')
            : activeSession.init();
          if (!alive) {
            activeSession.destroy();
            return;
          }
          setSession(activeSession);
          setState(reply.state);
        } catch (err) {
          if (alive) setError(err instanceof Error ? err : new Error(String(err)));
        }
      })();
      return () => {
        alive = false;
        activeSession?.destroy();
      };
    }, [options.wasmSource, options.blank]);

    return { session, state, error };
  }

  function Xlsx6Studio(props) {
    const canvasRef = useRef(null);
    const { session, state, error } = useXlsx6Session(props);

    useEffect(() => {
      if (!session || !canvasRef.current) return;
      try {
        const rendered = session.renderPageRgba(props.sheetIdx ?? 0, props.pageIdx ?? 0, props.dpi ?? 96);
        paintRgbaToCanvas(canvasRef.current, rendered.rgba, rendered.width, rendered.height);
        props.onReady?.(session, state);
      } catch (err) {
        props.onError?.(err instanceof Error ? err : new Error(String(err)));
      }
    }, [session, state, props.sheetIdx, props.pageIdx, props.dpi]);

    return createElement(
      'div',
      { className: props.className ?? 'xlsx6-react-studio', 'data-xlsx6-ready': session ? 'true' : 'false' },
      error
        ? createElement('div', { role: 'alert' }, error.message)
        : createElement('canvas', { ref: canvasRef, className: 'xlsx6-canvas' })
    );
  }

  return { Xlsx6Studio, useXlsx6Session, paintRgbaToCanvas };
}
