export declare const WEBGPU_ROW_ALIGNMENT: 256;
export declare const XLSX6_WEBGPU_WGSL: string;

export declare function alignBytesPerRow(width: number): number;

export interface Xlsx6PageRenderer {
  readonly backend: 'webgpu' | 'canvas2d';
  renderRgba(rgba: Uint8ClampedArray | Uint8Array, width: number, height: number): boolean;
  dispose(): void;
}

export interface CreatePageRendererOptions {
  preferWebGpu?: boolean;
}

export declare class WebGpuPageRenderer implements Xlsx6PageRenderer {
  readonly backend: 'webgpu';
  constructor(canvas: HTMLCanvasElement, device: any, context: any, format: string);
  static create(canvas: HTMLCanvasElement | null): Promise<WebGpuPageRenderer | null>;
  renderRgba(rgba: Uint8ClampedArray | Uint8Array, width: number, height: number): boolean;
  dispose(): void;
}

export declare function createPageRenderer(
  canvas: HTMLCanvasElement | null,
  options?: CreatePageRendererOptions
): Promise<Xlsx6PageRenderer>;
