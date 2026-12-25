export declare const XLSX6_ABI_VERSION: 2;
export declare const XLSX6_MAX_FILE_BYTES: 67108864;
export declare const XLSX6_MAX_FONT_BYTES: 33554432;

export type Xlsx6LocaleCode = 'en-US' | 'ko-KR' | 'ja-JP' | 'de-DE' | 'fr-FR' | 'es-ES';
export type Xlsx6ExportFormat = 'xlsx' | 'ods' | 'xls' | 'csv_utf8' | 'csv_cp949' | 'pdf';
export type Xlsx6ImportFormat = 'xlsx' | 'ods' | 'xls' | 'csv' | 'csv_utf8' | 'csv_cp949';

export interface Xlsx6Reply {
  ok: boolean;
  state: Record<string, any>;
  binary: Uint8Array;
  rgba: Uint8ClampedArray;
  rgbaWidth: number;
  rgbaHeight: number;
  rgbaByteOffset: number;
}

export interface Xlsx6RenderedPage {
  width: number;
  height: number;
  byteOffset: number;
  byteLength: number;
  rgba: Uint8ClampedArray;
}

export interface Xlsx6PrintPageOptions {
  gridlines?: boolean | null;
  noHf?: boolean;
}

export interface Xlsx6ParagraphRangeOptions {
  sheetIdx?: number;
  sheet?: number;
  start?: number;
  count?: number;
}

export declare class Xlsx6WasmEngine {
  readonly abiVersion: number;
  readonly maxFileBytes: number;
  readonly memory: WebAssembly.Memory;

  constructor(instance: WebAssembly.Instance);
  static load(source?: string | URL | ArrayBuffer | Uint8Array | WebAssembly.Module): Promise<Xlsx6WasmEngine>;
  registerFontBytes(fontBytes: Uint8Array | ArrayBuffer, faceIndex?: number, sessionId?: number): number;
  createSession(): Xlsx6Session;
  createSample(): Xlsx6Session;
  createBlankSession(): Xlsx6Session;
}

export declare class Xlsx6Session {
  readonly id: number;
  readonly destroyed: boolean;

  constructor(engine: Xlsx6WasmEngine, id: number);
  destroy(): void;
  registerFontBytes(fontBytes: Uint8Array | ArrayBuffer, faceIndex?: number): number;
  fontCount(): number;
  dispatch(cmdObj: Record<string, unknown>, binInput?: Uint8Array | ArrayBuffer | null, options?: { copyRgba?: boolean }): Xlsx6Reply;
  renderPageRgba(sheetIdx?: number, pageIdx?: number, dpi?: number, options?: { copy?: boolean }): Xlsx6RenderedPage;
  init(clockMs?: number): Xlsx6Reply;
  createBlankDocument(): Xlsx6Reply;
  createSampleDocument(): Xlsx6Reply;
  loadFile(bytes: Uint8Array | ArrayBuffer, format?: Xlsx6ImportFormat): Xlsx6Reply;
  verifyBytes(bytes: Uint8Array | ArrayBuffer, format?: Xlsx6ImportFormat): Xlsx6Reply;
  exportFile(format?: Xlsx6ExportFormat): Xlsx6Reply;
  exportXlsx(): Xlsx6Reply;
  exportOds(): Xlsx6Reply;
  exportXls(): Xlsx6Reply;
  exportCsv(encoding?: 'utf8' | 'cp949'): Xlsx6Reply;
  exportPdf(): Xlsx6Reply;
  getDocumentState(): Xlsx6Reply;
  notifySaved(): Xlsx6Reply;
  getPrintPages(dpi?: number, options?: Xlsx6PrintPageOptions): Xlsx6Reply;
  getCaretRect(): Xlsx6Reply;
  readParagraphRange(options?: Xlsx6ParagraphRangeOptions): Xlsx6Reply;
  applyCopilotEdits(edits: Record<string, unknown>[] | { edits: Record<string, unknown>[] }): Xlsx6Reply;
  explainPlan(): Xlsx6Reply;
  recalculate(): Xlsx6Reply;
  setLocale(locale: Xlsx6LocaleCode): Xlsx6Reply;
  select(addr: string, endAddr?: string | null): Xlsx6Reply;
  dispatchAction(action: Record<string, unknown>): Xlsx6Reply;
  dispatchBatch(actions: Record<string, unknown>[]): Xlsx6Reply;
  undo(): Xlsx6Reply;
  redo(): Xlsx6Reply;
}

export declare function loadXlsx6Wasm(
  source?: string | URL | ArrayBuffer | Uint8Array | WebAssembly.Module
): Promise<Xlsx6WasmEngine>;

export * from '../embed/protocol.js';
export * from '../embed/host-fonts.js';
export * from '../adapters/webgpu.js';
