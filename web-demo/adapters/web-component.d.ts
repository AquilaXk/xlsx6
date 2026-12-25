import type { Xlsx6Session } from '../dist/index.js';

export declare class Xlsx6StudioElement extends HTMLElement {
  static readonly observedAttributes: readonly string[];
  readonly session: Xlsx6Session | null;
  connectedCallback(): Promise<void>;
  disconnectedCallback(): void;
  renderCurrentPage(): void;
}

export declare function registerXlsx6StudioElement(tagName?: string): boolean;
