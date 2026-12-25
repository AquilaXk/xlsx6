import type { Xlsx6ImportFormat, Xlsx6Session } from '../dist/index.js';

export interface Xlsx6VueFontInput {
  bytes: Uint8Array | ArrayBuffer;
  faceIndex?: number;
}

export interface Xlsx6VueSessionOptions {
  wasmSource?: string | URL | ArrayBuffer | Uint8Array | WebAssembly.Module;
  blank?: boolean;
  initialBytes?: Uint8Array | ArrayBuffer;
  format?: Xlsx6ImportFormat;
  fonts?: Xlsx6VueFontInput[];
  onReady?: (session: Xlsx6Session, state: Record<string, any> | null) => void;
  onError?: (error: Error) => void;
}

export declare function createXlsx6VueAdapter(Vue: any): {
  Xlsx6StudioVue: Record<string, any>;
  useXlsx6Session: (options?: Xlsx6VueSessionOptions) => {
    session: { value: Xlsx6Session | null };
    state: { value: Record<string, any> | null };
    error: { value: Error | null };
  };
};
