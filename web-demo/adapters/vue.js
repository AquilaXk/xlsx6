/**
 * Vue 3 adapter for `@xlsx6/studio` (compatible with Vue 3 without hard-bundling Vue).
 */

import { loadXlsx6Wasm } from '../dist/index.js';
import { paintRgbaToCanvas } from './react.js';

export function createXlsx6VueAdapter(Vue) {
  const { h, onBeforeUnmount, onMounted, ref } = Vue;

  function useXlsx6Session(options = {}) {
    const session = ref(null);
    const state = ref(null);
    const error = ref(null);

    onMounted(async () => {
      try {
        const engine = await loadXlsx6Wasm(options.wasmSource);
        const s = options.blank ? engine.createBlankSession() : engine.createSession();
        const reply = options.initialBytes
          ? s.loadFile(options.initialBytes, options.format ?? 'xlsx')
          : s.init();
        session.value = s;
        state.value = reply.state;
      } catch (err) {
        error.value = err instanceof Error ? err : new Error(String(err));
      }
    });

    onBeforeUnmount(() => {
      session.value?.destroy();
      session.value = null;
    });

    return { session, state, error };
  }

  const Xlsx6StudioVue = {
    name: 'Xlsx6Studio',
    props: {
      wasmSource: { required: false },
      sheetIdx: { type: Number, default: 0 },
      pageIdx: { type: Number, default: 0 },
      dpi: { type: Number, default: 96 },
      blank: { type: Boolean, default: false },
    },
    setup(props, { emit }) {
      const canvasEl = ref(null);
      const { session, state, error } = useXlsx6Session(props);

      onMounted(async () => {
        const engine = await loadXlsx6Wasm(props.wasmSource);
        const s = props.blank ? engine.createBlankSession() : engine.createSession();
        s.init();
        session.value = s;
        const rendered = s.renderPageRgba(props.sheetIdx, props.pageIdx, props.dpi);
        paintRgbaToCanvas(canvasEl.value, rendered.rgba, rendered.width, rendered.height);
        emit('ready', { session: s, state: state.value });
      });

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
