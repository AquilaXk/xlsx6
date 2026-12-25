import type { Xlsx6Session } from '../dist/index.js';

export declare class Xlsx6StudioElement extends HTMLElement {
  static readonly observedAttributes: readonly ['wasm-url', 'dpi', 'sheet', 'page'];
  readonly session: Xlsx6Session | null;
  connectedCallback(): Promise<void>;
  disconnectedCallback(): void;
  attributeChangedCallback(name: string, oldValue: string | null, newValue: string | null): void | Promise<void>;
  renderCurrentPage(): void;
}

export declare function registerXlsx6StudioElement(tagName?: string): boolean;
