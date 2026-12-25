/**
 * @aquilaxk/xlsx6-wasm — Pure-ESM zero-dependency WebAssembly SDK for the xlsx6 `cdylib` engine.
 *
 * Uses dynamic linear-memory staging buffers (up to 64 MiB Fail-Closed), multi-session handles,
 * zero-copy RGBA8 TrueType framebuffer views, and host-fonts-v1 font byte registration.
 */

export const XLSX6_ABI_VERSION = 2;
export const XLSX6_MAX_FILE_BYTES = 64 * 1024 * 1024;
export const XLSX6_MAX_FONT_BYTES = 32 * 1024 * 1024;

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder('utf-8');

/**
 * Loads raw WASM bytes from a URL, filesystem path (Node.js), BufferSource, or WebAssembly.Module.
 * @param {string | URL | ArrayBuffer | Uint8Array | WebAssembly.Module} [source]
 * @returns {Promise<WebAssembly.Instance>}
 */
async function instantiateWasm(source) {
  if (source instanceof WebAssembly.Module) {
    return WebAssembly.instantiate(source, {});
  }
  if (source instanceof ArrayBuffer || ArrayBuffer.isView(source)) {
    const bytes = source instanceof ArrayBuffer ? new Uint8Array(source) : new Uint8Array(source.buffer, source.byteOffset, source.byteLength);
    const { instance } = await WebAssembly.instantiate(bytes, {});
    return instance;
  }

  const targetUrl = source
    ? (source instanceof URL ? source : new URL(String(source), import.meta.url))
    : new URL('../xlsx6_wasm.wasm', import.meta.url);

  if (targetUrl.protocol === 'file:' && typeof process !== 'undefined' && process.versions?.node) {
    const { readFile } = await import('node:fs/promises');
    const bytes = await readFile(targetUrl);
    const { instance } = await WebAssembly.instantiate(bytes, {});
    return instance;
  }

  if (typeof fetch === 'function') {
    const response = await fetch(targetUrl);
    if (!response.ok) {
      throw new Error(`Failed to fetch xlsx6 WASM from ${targetUrl}: HTTP ${response.status}`);
    }
    const bytes = await response.arrayBuffer();
    const { instance } = await WebAssembly.instantiate(bytes, {});
    return instance;
  }

  throw new Error(`Unsupported WASM source: ${String(targetUrl)}`);
}

/**
 * Multi-session WebAssembly runtime hosting isolated xlsx6 spreadsheet sessions.
 */
export class Xlsx6WasmEngine {
  /**
   * @param {WebAssembly.Instance} instance
   */
  constructor(instance) {
    const exp = instance.exports;
    if (!(exp.memory instanceof WebAssembly.Memory)) {
      throw new Error('xlsx6 WASM module missing exported memory');
    }
    const required = [
      'xlsx6_abi_version',
      'xlsx6_max_file_bytes',
      'xlsx6_stage_json_alloc',
      'xlsx6_stage_bin_alloc',
      'xlsx6_stage_font_alloc',
      'xlsx6_session_create',
      'xlsx6_session_create_sample',
      'xlsx6_session_create_blank',
      'xlsx6_session_destroy',
      'xlsx6_register_font_bytes',
      'xlsx6_font_count',
      'xlsx6_session_dispatch',
      'xlsx6_render_page_rgba',
      'xlsx6_resp_ok',
      'xlsx6_resp_json_ptr',
      'xlsx6_resp_json_len',
      'xlsx6_resp_bin_ptr',
      'xlsx6_resp_bin_len',
      'xlsx6_resp_rgba_ptr',
      'xlsx6_resp_rgba_len',
      'xlsx6_resp_rgba_width',
      'xlsx6_resp_rgba_height',
    ];
    for (const sym of required) {
      if (typeof exp[sym] !== 'function') {
        throw new Error(`xlsx6 WASM module missing required cdylib export '${sym}'`);
      }
    }
    const abi = exp.xlsx6_abi_version();
    if (abi !== XLSX6_ABI_VERSION) {
      throw new Error(`xlsx6 WASM ABI mismatch: expected ${XLSX6_ABI_VERSION}, got ${abi}`);
    }
    this._exports = exp;
    this.abiVersion = abi;
    this.maxFileBytes = exp.xlsx6_max_file_bytes();
  }

  /**
   * @param {string | URL | ArrayBuffer | Uint8Array | WebAssembly.Module} [source]
   * @returns {Promise<Xlsx6WasmEngine>}
   */
  static async load(source) {
    const instance = await instantiateWasm(source);
    return new Xlsx6WasmEngine(instance);
  }

  /** @returns {WebAssembly.Memory} */
  get memory() {
    return this._exports.memory;
  }

  /**
   * Registers a TrueType/OpenType `.ttf`/`.ttc` font buffer into the shared global WASM registry
   * (used by all sessions) or a specific session when `sessionId > 0`.
   * @param {Uint8Array | ArrayBuffer} fontBytes
   * @param {number} [faceIndex=0]
   * @param {number} [sessionId=0]
   * @returns {number} total registered font count (>0 on success, 0 on parse failure)
   */
  registerFontBytes(fontBytes, faceIndex = 0, sessionId = 0) {
    const bytes = fontBytes instanceof Uint8Array ? fontBytes : new Uint8Array(fontBytes);
    if (bytes.byteLength === 0 || bytes.byteLength > XLSX6_MAX_FONT_BYTES) {
      throw new RangeError(`Font buffer size ${bytes.byteLength} exceeds 32 MiB limit or is empty`);
    }
    const ptr = this._exports.xlsx6_stage_font_alloc(bytes.byteLength);
    if (ptr === 0) {
      throw new RangeError(`WASM rejected font staging allocation of ${bytes.byteLength} bytes`);
    }
    new Uint8Array(this.memory.buffer, ptr, bytes.byteLength).set(bytes);
    return this._exports.xlsx6_register_font_bytes(sessionId >>> 0, bytes.byteLength >>> 0, faceIndex >>> 0) >>> 0;
  }

  /**
   * Creates a new workbook session preloaded with the default KPI dashboard preset.
   * @returns {Xlsx6Session}
   */
  createSession() {
    const id = this._exports.xlsx6_session_create() >>> 0;
    if (id === 0) {
      throw new Error('Failed to create xlsx6 WASM session');
    }
    return new Xlsx6Session(this, id);
  }

  /**
   * Creates a new rich multi-sheet sample workbook session (formulas, styles, borders, chart,
   * conditional formatting).
   * @returns {Xlsx6Session}
   */
  createSample() {
    const id = this._exports.xlsx6_session_create_sample() >>> 0;
    if (id === 0) {
      throw new Error('Failed to create sample xlsx6 WASM session');
    }
    return new Xlsx6Session(this, id);
  }

  /**
   * Creates a new blank workbook session (`Sheet1`).
   * @returns {Xlsx6Session}
   */
  createBlankSession() {
    const id = this._exports.xlsx6_session_create_blank() >>> 0;
    if (id === 0) {
      throw new Error('Failed to create blank xlsx6 WASM session');
    }
    return new Xlsx6Session(this, id);
  }
}

/**
 * Isolated spreadsheet session handle backed by dynamic WASM linear memory.
 */
export class Xlsx6Session {
  /**
   * @param {Xlsx6WasmEngine} engine
   * @param {number} id
   */
  constructor(engine, id) {
    this._engine = engine;
    this._id = id;
    this._destroyed = false;
  }

  get id() {
    return this._id;
  }

  get destroyed() {
    return this._destroyed;
  }

  _assertAlive() {
    if (this._destroyed) {
      throw new Error(`xlsx6 session #${this._id} has been destroyed`);
    }
  }

  /**
   * Releases session state and all dynamic output buffers inside WASM.
   */
  destroy() {
    if (!this._destroyed) {
      this._engine._exports.xlsx6_session_destroy(this._id >>> 0);
      this._destroyed = true;
    }
  }

  /**
   * Registers a TrueType font into this session's `FontRegistry`.
   * @param {Uint8Array | ArrayBuffer} fontBytes
   * @param {number} [faceIndex=0]
   * @returns {number}
   */
  registerFontBytes(fontBytes, faceIndex = 0) {
    this._assertAlive();
    return this._engine.registerFontBytes(fontBytes, faceIndex, this._id);
  }

  /** @returns {number} */
  fontCount() {
    this._assertAlive();
    return this._engine._exports.xlsx6_font_count(this._id >>> 0) >>> 0;
  }

  /**
   * Executes a JSON + optional binary RPC command against this session.
   * Zero-copy reads: `rgbaView` points directly into `WebAssembly.Memory` (valid until next WASM call).
   * @param {Record<string, unknown>} cmdObj
   * @param {Uint8Array | ArrayBuffer | null} [binInput=null]
   * @param {{ copyRgba?: boolean }} [options]
   */
  dispatch(cmdObj, binInput = null, options = {}) {
    this._assertAlive();
    const exp = this._engine._exports;
    const jsonBytes = textEncoder.encode(JSON.stringify(cmdObj));
    if (jsonBytes.byteLength > this._engine.maxFileBytes) {
      throw new RangeError(`JSON payload ${jsonBytes.byteLength} exceeds max ${this._engine.maxFileBytes}`);
    }
    const jsonPtr = exp.xlsx6_stage_json_alloc(jsonBytes.byteLength >>> 0) >>> 0;
    if (jsonBytes.byteLength > 0 && jsonPtr === 0) {
      throw new RangeError(`Failed to allocate JSON staging buffer (${jsonBytes.byteLength} bytes)`);
    }
    if (jsonBytes.byteLength > 0) {
      new Uint8Array(this._engine.memory.buffer, jsonPtr, jsonBytes.byteLength).set(jsonBytes);
    }

    let binLen = 0;
    if (binInput != null) {
      const binBytes = binInput instanceof Uint8Array ? binInput : new Uint8Array(binInput);
      binLen = binBytes.byteLength;
      if (binLen > this._engine.maxFileBytes) {
        throw new RangeError(`Binary payload ${binLen} exceeds 64 MiB Fail-Closed limit (${this._engine.maxFileBytes})`);
      }
      if (binLen > 0) {
        const binPtr = exp.xlsx6_stage_bin_alloc(binLen >>> 0) >>> 0;
        if (binPtr === 0) {
          throw new RangeError(`Failed to allocate binary staging buffer (${binLen} bytes)`);
        }
        new Uint8Array(this._engine.memory.buffer, binPtr, binLen).set(binBytes);
      }
    }

    exp.xlsx6_session_dispatch(this._id >>> 0, jsonBytes.byteLength >>> 0, binLen >>> 0);
    return this._readReply(Boolean(options.copyRgba));
  }

  /**
   * Renders a print page directly using the TrueType `xlsx6-render` pipeline and returns a
   * zero-copy `Uint8ClampedArray` RGBA8 view into WASM linear memory (plus optional owned copy).
   * @param {number} sheetIdx
   * @param {number} pageIdx
   * @param {number} [dpi=96]
   * @param {{ copy?: boolean }} [options]
   */
  renderPageRgba(sheetIdx = 0, pageIdx = 0, dpi = 96, options = {}) {
    this._assertAlive();
    const exp = this._engine._exports;
    const dpiX100 = Math.max(100, Math.round(dpi * 100));
    const ok = exp.xlsx6_render_page_rgba(this._id >>> 0, sheetIdx >>> 0, pageIdx >>> 0, dpiX100 >>> 0) === 1;
    const width = exp.xlsx6_resp_rgba_width(this._id >>> 0) >>> 0;
    const height = exp.xlsx6_resp_rgba_height(this._id >>> 0) >>> 0;
    const ptr = exp.xlsx6_resp_rgba_ptr(this._id >>> 0) >>> 0;
    const len = exp.xlsx6_resp_rgba_len(this._id >>> 0) >>> 0;
    if (!ok || len === 0) {
      const errJson = this._readJson();
      throw new Error(errJson?.error || `renderPageRgba failed for sheet=${sheetIdx}, page=${pageIdx}`);
    }
    const view = new Uint8ClampedArray(this._engine.memory.buffer, ptr, len);
    const rgba = options.copy ? new Uint8ClampedArray(view) : view;
    return { width, height, byteOffset: ptr, byteLength: len, rgba };
  }

  _readJson() {
    const exp = this._engine._exports;
    const ptr = exp.xlsx6_resp_json_ptr(this._id >>> 0) >>> 0;
    const len = exp.xlsx6_resp_json_len(this._id >>> 0) >>> 0;
    if (len === 0) return {};
    const slice = new Uint8Array(this._engine.memory.buffer, ptr, len);
    return JSON.parse(textDecoder.decode(slice));
  }

  _readReply(copyRgba) {
    const exp = this._engine._exports;
    const ok = exp.xlsx6_resp_ok(this._id >>> 0) === 1;
    const state = this._readJson();
    const binPtr = exp.xlsx6_resp_bin_ptr(this._id >>> 0) >>> 0;
    const binLen = exp.xlsx6_resp_bin_len(this._id >>> 0) >>> 0;
    const binary = binLen > 0
      ? new Uint8Array(this._engine.memory.buffer.slice(binPtr, binPtr + binLen))
      : new Uint8Array(0);

    const rgbaPtr = exp.xlsx6_resp_rgba_ptr(this._id >>> 0) >>> 0;
    const rgbaLen = exp.xlsx6_resp_rgba_len(this._id >>> 0) >>> 0;
    const rgbaWidth = exp.xlsx6_resp_rgba_width(this._id >>> 0) >>> 0;
    const rgbaHeight = exp.xlsx6_resp_rgba_height(this._id >>> 0) >>> 0;
    const rgbaView = rgbaLen > 0
      ? new Uint8ClampedArray(this._engine.memory.buffer, rgbaPtr, rgbaLen)
      : new Uint8ClampedArray(0);
    const rgba = copyRgba ? new Uint8ClampedArray(rgbaView) : rgbaView;

    return { ok, state, binary, rgba, rgbaWidth, rgbaHeight, rgbaByteOffset: rgbaPtr };
  }

  // Ergonomic host office shell / Studio high-level helpers
  init(clockMs = Date.now()) {
    return this.dispatch({ cmd: 'init', clock_ms: clockMs });
  }

  createBlankDocument() {
    return this.dispatch({ cmd: 'create_blank' });
  }

  createSampleDocument() {
    return this.dispatch({ cmd: 'create_sample' });
  }

  loadFile(bytes, format = 'xlsx') {
    return this.dispatch({ cmd: 'import_file', format }, bytes);
  }

  verifyBytes(bytes, format = 'xlsx') {
    return this.dispatch({ cmd: 'verify_bytes', format }, bytes);
  }

  exportFile(format = 'xlsx') {
    return this.dispatch({ cmd: 'export_file', format });
  }

  exportXlsx() {
    return this.exportFile('xlsx');
  }

  exportOds() {
    return this.exportFile('ods');
  }

  exportXls() {
    return this.exportFile('xls');
  }

  exportCsv(encoding = 'utf8') {
    return this.exportFile(encoding === 'cp949' ? 'csv_cp949' : 'csv_utf8');
  }

  exportPdf() {
    return this.exportFile('pdf');
  }

  getDocumentState() {
    return this.dispatch({ cmd: 'get_document_state' });
  }

  notifySaved() {
    return this.dispatch({ cmd: 'notify_saved' });
  }

  getPrintPages(dpi = 96, options = {}) {
    return this.dispatch({
      cmd: 'get_print_pages',
      dpi,
      gridlines: options.gridlines ?? null,
      no_hf: options.noHf ?? true,
    });
  }

  getCaretRect() {
    return this.dispatch({ cmd: 'get_caret_rect' });
  }

  readParagraphRange(options = {}) {
    return this.dispatch({
      cmd: 'read_paragraph_range',
      sheet: options.sheetIdx ?? options.sheet,
      start: options.start ?? 0,
      count: options.count ?? 50,
    });
  }

  applyCopilotEdits(edits) {
    const editList = Array.isArray(edits) ? edits : edits?.edits;
    return this.dispatch({
      cmd: 'apply_copilot_edits',
      edits: Array.isArray(editList) ? editList : [],
    });
  }

  explainPlan() {
    return this.dispatch({ cmd: 'explain_plan' });
  }

  recalculate() {
    return this.dispatch({ cmd: 'recalculate' });
  }

  setLocale(locale) {
    return this.dispatch({ cmd: 'set_locale', locale });
  }

  select(addr, endAddr = null) {
    return this.dispatch(endAddr ? { cmd: 'select', addr, end_addr: endAddr } : { cmd: 'select', addr });
  }

  dispatchAction(action) {
    return this.dispatch({ cmd: 'dispatch_action', action });
  }

  dispatchBatch(actions) {
    return this.dispatch({ cmd: 'dispatch_batch', actions });
  }

  undo() {
    return this.dispatch({ cmd: 'undo' });
  }

  redo() {
    return this.dispatch({ cmd: 'redo' });
  }
}

export async function loadXlsx6Wasm(source) {
  return Xlsx6WasmEngine.load(source);
}

export * from '../embed/protocol.js';
export * from '../embed/host-fonts.js';
export * from '../adapters/webgpu.js';
