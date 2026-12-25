/**
 * Standards-based Web Component (`<xlsx6-studio>`) backed by `@xlsx6/studio` WASM engine.
 * SSR/Node-safe: uses `globalThis.HTMLElement` when present.
 */

import { loadXlsx6Wasm } from '../dist/index.js';
import { paintRgbaToCanvas } from './react.js';

const BaseElement = typeof globalThis.HTMLElement === 'function' ? globalThis.HTMLElement : class {};

export class Xlsx6StudioElement extends BaseElement {
  static get observedAttributes() {
    return ['wasm-url', 'dpi', 'sheet', 'page'];
  }

  constructor() {
    super();
    this._session = null;
    this._canvas = null;
  }

  get session() {
    return this._session;
  }

  async connectedCallback() {
    if (typeof this.attachShadow === 'function' && !this.shadowRoot) {
      const root = this.attachShadow({ mode: 'open' });
      const canvas = document.createElement('canvas');
      canvas.part = 'canvas';
      root.appendChild(canvas);
      this._canvas = canvas;
    }
    const wasmUrl = typeof this.getAttribute === 'function' ? this.getAttribute('wasm-url') : null;
    const engine = await loadXlsx6Wasm(wasmUrl || undefined);
    this._session = engine.createSession();
    this._session.init();
    this.renderCurrentPage();
    if (typeof this.dispatchEvent === 'function' && typeof CustomEvent === 'function') {
      this.dispatchEvent(new CustomEvent('xlsx6-ready', { detail: { session: this._session } }));
    }
  }

  disconnectedCallback() {
    this._session?.destroy();
    this._session = null;
  }

  renderCurrentPage() {
    if (!this._session || !this._canvas) return;
    const sheetIdx = Number(this.getAttribute?.('sheet') ?? 0);
    const pageIdx = Number(this.getAttribute?.('page') ?? 0);
    const dpi = Number(this.getAttribute?.('dpi') ?? 96);
    const rendered = this._session.renderPageRgba(sheetIdx, pageIdx, dpi);
    paintRgbaToCanvas(this._canvas, rendered.rgba, rendered.width, rendered.height);
  }
}

export function registerXlsx6StudioElement(tagName = 'xlsx6-studio') {
  if (typeof globalThis.customElements !== 'undefined' && !globalThis.customElements.get(tagName)) {
    globalThis.customElements.define(tagName, Xlsx6StudioElement);
    return true;
  }
  return false;
}
