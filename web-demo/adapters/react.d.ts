import type { Xlsx6Session, Xlsx6ImportFormat } from '../dist/index.js';

export interface Xlsx6ReactFontInput {
  bytes: Uint8Array | ArrayBuffer;
  faceIndex?: number;
}

export interface Xlsx6StudioProps {
  wasmSource?: string | URL | ArrayBuffer | Uint8Array | WebAssembly.Module;
  blank?: boolean;
  initialBytes?: Uint8Array | ArrayBuffer;
  format?: Xlsx6ImportFormat;
  fonts?: Xlsx6ReactFontInput[];
  sheetIdx?: number;
  pageIdx?: number;
  dpi?: number;
  className?: string;
  onReady?: (session: Xlsx6Session, state: Record<string, any> | null) => void;
  onError?: (error: Error) => void;
}

export declare function paintRgbaToCanvas(
  canvas: HTMLCanvasElement | null,
  rgba: Uint8ClampedArray | Uint8Array,
  width: number,
  height: number
): boolean;

export declare function createXlsx6ReactAdapter(React: any): {
  Xlsx6Studio: (props: Xlsx6StudioProps) => any;
  useXlsx6Session: (options?: Xlsx6StudioProps) => {
    session: Xlsx6Session | null;
    state: Record<string, any> | null;
    error: Error | null;
  };
  paintRgbaToCanvas: typeof paintRgbaToCanvas;
};
