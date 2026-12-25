/**
 * Vue 3 adapter for `@aquilaxk/xlsx6-wasm` (compatible with Vue 3 without hard-bundling Vue).
 */

import { loadXlsx6Wasm } from '../dist/index.js';
import { paintRgbaToCanvas } from './react.js';

export function createXlsx6VueAdapter(Vue) {
  const { h, onBeforeUnmount, onMounted, ref, watch } = Vue;

  function useXlsx6Session(options = {}) {
    const session = ref(null);
    const state = ref(null);
    const error = ref(null);
    let alive = true;

    onMounted(async () => {
      let activeSession = null;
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
        session.value = activeSession;
        state.value = reply.state;
        options.onReady?.(activeSession, reply.state);
      } catch (err) {
        activeSession?.destroy();
        if (!alive) return;
        const normalized = err instanceof Error ? err : new Error(String(err));
        error.value = normalized;
        options.onError?.(normalized);
      }
    });

    onBeforeUnmount(() => {
      alive = false;
      session.value?.destroy();
      session.value = null;
    });

    return { session, state, error };
  }

  const Xlsx6StudioVue = {
    name: 'Xlsx6Studio',
    props: {
      wasmSource: { required: false },
      initialBytes: { required: false },
      format: { type: String, default: 'xlsx' },
      fonts: { type: Array, required: false },
      sheetIdx: { type: Number, default: 0 },
      pageIdx: { type: Number, default: 0 },
      dpi: { type: Number, default: 96 },
      blank: { type: Boolean, default: false },
    },
    setup(props, { emit }) {
      const canvasEl = ref(null);

      const renderCurrentPage = (activeSession) => {
        if (!activeSession || !canvasEl.value) return;
        const rendered = activeSession.renderPageRgba(
          props.sheetIdx ?? 0,
          props.pageIdx ?? 0,
          props.dpi ?? 96
        );
        paintRgbaToCanvas(canvasEl.value, rendered.rgba, rendered.width, rendered.height);
      };

      const { session, state, error } = useXlsx6Session({
        wasmSource: props.wasmSource,
        initialBytes: props.initialBytes,
        format: props.format,
        fonts: props.fonts,
        blank: props.blank,
        onReady(activeSession, initialState) {
          renderCurrentPage(activeSession);
          emit?.('ready', { session: activeSession, state: initialState });
        },
        onError(err) {
          emit?.('error', err);
        },
      });

      if (typeof watch === 'function') {
        watch(
          () => [props.sheetIdx, props.pageIdx, props.dpi],
          () => {
            if (session.value) {
              renderCurrentPage(session.value);
            }
          }
        );
      }

      return () =>
        h(
          'div',
          { class: 'xlsx6-vue-studio' },
          error.value
            ? [h('div', { role: 'alert' }, error.value.message)]
            : [h('canvas', { ref: canvasEl, class: 'xlsx6-canvas' })]
        );
    },
  };

  return { Xlsx6StudioVue, useXlsx6Session };
}
