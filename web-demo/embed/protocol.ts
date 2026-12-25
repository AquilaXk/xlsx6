/**
 * ConsorsOffice Sandbox iframe + MessagePort Embed Protocol for xlsx6 (`xlsx6-connect` v1).
 *
 * Implements the full ConsorsOffice consumer contract:
 * - Handshake: `xlsx6-connect` (version: 1, sessionId, capabilities + MessagePort)
 * - RPC methods: `ready`, `loadFile` (<= 64 MiB transferable), `createBlankDocument`,
 *   `exportXlsx`, `exportOds`, `exportCsv`, `exportPdf`, `verifyBytes`, `getDocumentState`,
 *   `notifySaved`, `getPrintPages`, `renderPage`, `chrome.set`, `automation.execute`,
 *   `setShellContext`, `setDragOver`, `getCaretRect`
 * - Host events: `document-change-events-v1`, `shell_shortcut`, `shell_command`
 */

export const XLSX6_EMBED_PROTOCOL_VERSION = 1 as const;
export const XLSX6_CONNECT_TYPE = 'xlsx6-connect' as const;
export const XLSX6_MAX_EMBED_FILE_BYTES = 64 * 1024 * 1024;

export const XLSX6_EMBED_CAPABILITIES = [
  'transferable-array-buffer',
  'host-fonts-v1',
  'document-change-events-v1',
  'zero-copy-rgba8',
  'print-pages-v1',
] as const;

export type Xlsx6EmbedCapability = (typeof XLSX6_EMBED_CAPABILITIES)[number];

export interface Xlsx6ConnectMessage {
  type: typeof XLSX6_CONNECT_TYPE;
  version: typeof XLSX6_EMBED_PROTOCOL_VERSION;
  sessionId: string;
  capabilities?: readonly string[];
}

export interface Xlsx6RpcRequest {
  type: 'xlsx6-request';
  requestId: string;
  method: string;
  params?: Record<string, unknown>;
}

export interface Xlsx6RpcResponse {
  type: 'xlsx6-response';
  requestId: string;
  ok: boolean;
  result?: unknown;
  error?: { code: string; message: string };
}

export interface Xlsx6EmbedEvent {
  type: 'xlsx6-event';
  event: 'ready' | 'document-change-events-v1' | 'shell_shortcut' | 'shell_command';
  payload: Record<string, unknown>;
}

export interface Xlsx6ChromeState {
  showToolbar: boolean;
  showFormulaBar: boolean;
  showStatusBar: boolean;
  showSheetTabs: boolean;
  readOnly: boolean;
}

export interface Xlsx6ShellContext {
  locale?: string;
  theme?: 'light' | 'dark' | 'system';
  fileName?: string;
  readOnly?: boolean;
  platform?: string;
}

export interface Xlsx6EmbedSessionLike {
  createBlankDocument(): { ok: boolean; state: Record<string, any> };
  loadFile(bytes: Uint8Array | ArrayBuffer, format?: string): { ok: boolean; state: Record<string, any> };
  exportXlsx(): { ok: boolean; state: Record<string, any>; binary: Uint8Array };
  exportOds(): { ok: boolean; state: Record<string, any>; binary: Uint8Array };
  exportCsv(encoding?: 'utf8' | 'cp949'): { ok: boolean; state: Record<string, any>; binary: Uint8Array };
  exportPdf(): { ok: boolean; state: Record<string, any>; binary: Uint8Array };
  verifyBytes(bytes: Uint8Array | ArrayBuffer, format?: string): { ok: boolean; state: Record<string, any> };
  getDocumentState(): { ok: boolean; state: Record<string, any> };
  notifySaved(): { ok: boolean; state: Record<string, any> };
  getPrintPages(dpi?: number, options?: { gridlines?: boolean | null; noHf?: boolean }): { ok: boolean; state: Record<string, any> };
  renderPageRgba(sheetIdx?: number, pageIdx?: number, dpi?: number, options?: { copy?: boolean }): {
    width: number;
    height: number;
    rgba: Uint8ClampedArray;
  };
  getCaretRect(): { ok: boolean; state: Record<string, any> };
  setLocale(locale: any): { ok: boolean; state: Record<string, any> };
  dispatchAction(action: Record<string, unknown>): { ok: boolean; state: Record<string, any> };
  dispatchBatch(actions: Record<string, unknown>[]): { ok: boolean; state: Record<string, any> };
  recalculate(): { ok: boolean; state: Record<string, any> };
  explainPlan(): { ok: boolean; state: Record<string, any> };
  undo(): { ok: boolean; state: Record<string, any> };
  redo(): { ok: boolean; state: Record<string, any> };
}

export interface Xlsx6EmbedHooks {
  onChromeChange?: (chrome: Xlsx6ChromeState) => void;
  onShellContextChange?: (context: Xlsx6ShellContext) => void;
  onDragOverChange?: (active: boolean) => void;
  onDocumentMutated?: (docState: Record<string, unknown>) => void;
}

export function createXlsx6EmbedBridge(
  port: MessagePort,
  session: Xlsx6EmbedSessionLike,
  sessionId: string,
  hooks: Xlsx6EmbedHooks = {}
) {
  const chrome: Xlsx6ChromeState = {
    showToolbar: true,
    showFormulaBar: true,
    showStatusBar: true,
    showSheetTabs: true,
    readOnly: false,
  };
  let shellContext: Xlsx6ShellContext = { locale: 'en-US', theme: 'light', readOnly: false };
  let dragOver = false;

  const postEvent = (event: Xlsx6EmbedEvent['event'], payload: Record<string, unknown>) => {
    port.postMessage({ type: 'xlsx6-event', event, payload } satisfies Xlsx6EmbedEvent);
  };

  const emitDocumentChange = (reason: string) => {
    const doc = session.getDocumentState().state;
    const payload = {
      reason,
      sessionId,
      dirty: Boolean(doc.dirty),
      revision: Number(doc.revision ?? 0),
      sheetCount: Number(doc.sheet_count ?? 1),
      activeSheet: Number(doc.active_sheet ?? 0),
      activeCell: String(doc.active_cell ?? 'A1'),
    };
    hooks.onDocumentMutated?.(payload);
    postEvent('document-change-events-v1', payload);
  };

  const handleRequest = (req: Xlsx6RpcRequest) => {
    const { requestId, method, params = {} } = req;
    const replyOk = (result: unknown, transfer: Transferable[] = []) => {
      const msg: Xlsx6RpcResponse = { type: 'xlsx6-response', requestId, ok: true, result };
      port.postMessage(msg, transfer);
    };
    const replyErr = (code: string, message: string) => {
      const msg: Xlsx6RpcResponse = {
        type: 'xlsx6-response',
        requestId,
        ok: false,
        error: { code, message },
      };
      port.postMessage(msg);
    };

    try {
      switch (method) {
        case 'ready': {
          replyOk({
            protocolVersion: XLSX6_EMBED_PROTOCOL_VERSION,
            sessionId,
            capabilities: [...XLSX6_EMBED_CAPABILITIES],
            maxFileBytes: XLSX6_MAX_EMBED_FILE_BYTES,
          });
          return;
        }
        case 'loadFile': {
          const buf = params.buffer ?? params.bytes;
          if (!(buf instanceof ArrayBuffer) && !ArrayBuffer.isView(buf)) {
            replyErr('INVALID_ARGUMENT', 'loadFile requires an ArrayBuffer or Uint8Array');
            return;
          }
          const bytes = buf instanceof ArrayBuffer
            ? new Uint8Array(buf)
            : new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
          if (bytes.byteLength === 0 || bytes.byteLength > XLSX6_MAX_EMBED_FILE_BYTES) {
            replyErr('FILE_TOO_LARGE', `File size ${bytes.byteLength} violates 1..=${XLSX6_MAX_EMBED_FILE_BYTES} bytes limit`);
            return;
          }
          const fmt = typeof params.format === 'string' ? params.format : 'xlsx';
          const res = session.loadFile(bytes, fmt);
          if (!res.ok) {
            replyErr('LOAD_FAILED', String(res.state?.error ?? 'Failed to load spreadsheet'));
            return;
          }
          emitDocumentChange('loadFile');
          replyOk({ loaded: true, format: fmt, state: session.getDocumentState().state });
          return;
        }
        case 'createBlankDocument': {
          const res = session.createBlankDocument();
          if (!res.ok) {
            replyErr('CREATE_FAILED', String(res.state?.error ?? 'Failed to create blank workbook'));
            return;
          }
          emitDocumentChange('createBlankDocument');
          replyOk({ created: true, state: session.getDocumentState().state });
          return;
        }
        case 'exportXlsx':
        case 'exportOds':
        case 'exportCsv':
        case 'exportPdf': {
          const res = method === 'exportXlsx'
            ? session.exportXlsx()
            : method === 'exportOds'
              ? session.exportOds()
              : method === 'exportPdf'
                ? session.exportPdf()
                : session.exportCsv(params.encoding === 'cp949' ? 'cp949' : 'utf8');
          if (!res.ok) {
            replyErr('EXPORT_FAILED', String(res.state?.error ?? `${method} failed`));
            return;
          }
          const owned = new Uint8Array(res.binary.byteLength);
          owned.set(res.binary);
          replyOk(
            {
              buffer: owned.buffer,
              byteLength: owned.byteLength,
              filename: res.state?.filename ?? `workbook.${method.replace('export', '').toLowerCase()}`,
              mime: res.state?.mime ?? 'application/octet-stream',
            },
            [owned.buffer]
          );
          return;
        }
        case 'verifyBytes': {
          const buf = params.buffer ?? params.bytes;
          if (!(buf instanceof ArrayBuffer) && !ArrayBuffer.isView(buf)) {
            replyErr('INVALID_ARGUMENT', 'verifyBytes requires an ArrayBuffer or Uint8Array');
            return;
          }
          const bytes = buf instanceof ArrayBuffer
            ? new Uint8Array(buf)
            : new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
          if (bytes.byteLength > XLSX6_MAX_EMBED_FILE_BYTES) {
            replyErr('FILE_TOO_LARGE', `File exceeds 64 MiB limit (${bytes.byteLength})`);
            return;
          }
          const fmt = typeof params.format === 'string' ? params.format : 'xlsx';
          const res = session.verifyBytes(bytes, fmt);
          replyOk(res.state);
          return;
        }
        case 'getDocumentState': {
          replyOk(session.getDocumentState().state);
          return;
        }
        case 'notifySaved': {
          const res = session.notifySaved();
          emitDocumentChange('notifySaved');
          replyOk(res.state);
          return;
        }
        case 'getPrintPages': {
          const dpi = typeof params.dpi === 'number' ? params.dpi : 96;
          const res = session.getPrintPages(dpi, {
            gridlines: typeof params.gridlines === 'boolean' ? params.gridlines : null,
            noHf: params.noHf !== false,
          });
          replyOk(res.state);
          return;
        }
        case 'renderPage': {
          const sheetIdx = Number(params.sheetIdx ?? 0);
          const pageIdx = Number(params.pageIdx ?? 0);
          const dpi = Number(params.dpi ?? 96);
          const rendered = session.renderPageRgba(sheetIdx, pageIdx, dpi, { copy: true });
          const copyBuf = rendered.rgba.buffer.slice(
            rendered.rgba.byteOffset,
            rendered.rgba.byteOffset + rendered.rgba.byteLength
          );
          replyOk(
            { width: rendered.width, height: rendered.height, buffer: copyBuf },
            [copyBuf]
          );
          return;
        }
        case 'chrome.set': {
          for (const key of ['showToolbar', 'showFormulaBar', 'showStatusBar', 'showSheetTabs', 'readOnly'] as const) {
            if (typeof params[key] === 'boolean') {
              chrome[key] = params[key] as boolean;
            }
          }
          hooks.onChromeChange?.({ ...chrome });
          replyOk({ chrome: { ...chrome } });
          return;
        }
        case 'automation.execute': {
          const op = String(params.op ?? 'action');
          if (op === 'action' && params.action && typeof params.action === 'object') {
            const res = session.dispatchAction(params.action as Record<string, unknown>);
            if (!res.ok) {
              replyErr('AUTOMATION_FAILED', String(res.state?.error ?? 'Action failed'));
              return;
            }
            emitDocumentChange('automation.action');
            replyOk(res.state);
            return;
          }
          if (op === 'batch' && Array.isArray(params.actions)) {
            const res = session.dispatchBatch(params.actions as Record<string, unknown>[]);
            if (!res.ok) {
              replyErr('AUTOMATION_FAILED', String(res.state?.error ?? 'Batch failed'));
              return;
            }
            emitDocumentChange('automation.batch');
            replyOk(res.state);
            return;
          }
          if (op === 'undo') {
            const res = session.undo();
            emitDocumentChange('automation.undo');
            replyOk(res.state);
            return;
          }
          if (op === 'redo') {
            const res = session.redo();
            emitDocumentChange('automation.redo');
            replyOk(res.state);
            return;
          }
          if (op === 'recalculate') {
            replyOk(session.recalculate().state);
            return;
          }
          if (op === 'explainPlan') {
            replyOk(session.explainPlan().state);
            return;
          }
          replyErr('UNSUPPORTED_AUTOMATION_OP', `Unsupported automation op '${op}'`);
          return;
        }
        case 'setShellContext': {
          shellContext = { ...shellContext, ...(params as Xlsx6ShellContext) };
          if (typeof shellContext.locale === 'string') {
            session.setLocale(shellContext.locale);
          }
          hooks.onShellContextChange?.({ ...shellContext });
          replyOk({ shellContext: { ...shellContext } });
          return;
        }
        case 'setDragOver': {
          dragOver = Boolean(params.active);
          hooks.onDragOverChange?.(dragOver);
          replyOk({ dragOver });
          return;
        }
        case 'getCaretRect': {
          replyOk(session.getCaretRect().state);
          return;
        }
        default:
          replyErr('UNKNOWN_METHOD', `Unknown ConsorsOffice RPC method '${method}'`);
      }
    } catch (err) {
      replyErr('INTERNAL_ERROR', err instanceof Error ? err.message : String(err));
    }
  };

  const onMessage = (ev: MessageEvent) => {
    const data = ev.data;
    if (data && typeof data === 'object' && data.type === 'xlsx6-request' && typeof data.requestId === 'string') {
      handleRequest(data as Xlsx6RpcRequest);
    }
  };

  port.addEventListener?.('message', onMessage);
  port.start?.();

  postEvent('ready', {
    protocolVersion: XLSX6_EMBED_PROTOCOL_VERSION,
    sessionId,
    capabilities: [...XLSX6_EMBED_CAPABILITIES],
  });

  return {
    sendShellShortcut(shortcut: string, meta: Record<string, unknown> = {}) {
      postEvent('shell_shortcut', { shortcut, sessionId, ...meta });
    },
    sendShellCommand(command: string, args: Record<string, unknown> = {}) {
      postEvent('shell_command', { command, args, sessionId });
    },
    emitDocumentChange,
    dispose() {
      port.removeEventListener?.('message', onMessage);
      port.close?.();
    },
  };
}
