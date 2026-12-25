/**
 * Host Office Shell Sandbox iframe + MessagePort Embed Protocol for xlsx6 (`xlsx6-connect` v1).
 */

import { createShellFontBridge, syncHostFontsToWasm } from './host-fonts.js';

export const XLSX6_EMBED_PROTOCOL_VERSION = 1;
export const XLSX6_CONNECT_TYPE = 'xlsx6-connect';
export const XLSX6_MAX_EMBED_FILE_BYTES = 64 * 1024 * 1024;

export const XLSX6_EMBED_CAPABILITIES = [
  'transferable-array-buffer',
  'host-fonts-v1',
  'document-change-events-v1',
  'zero-copy-rgba8',
  'print-pages-v1',
  'copilot-v1',
];

const USABLE_PARENT_PROTOCOLS = new Set(['http:', 'https:', 'tauri:']);

export function isUsableParentOrigin(origin) {
  if (typeof origin !== 'string' || !origin || origin === 'null') {
    return false;
  }
  try {
    return USABLE_PARENT_PROTOCOLS.has(new URL(origin).protocol);
  } catch {
    return false;
  }
}

export function createXlsx6EmbedBridge(port, session, sessionId, hooks = {}) {
  const chrome = {
    showToolbar: true,
    showFormulaBar: true,
    showStatusBar: true,
    showSheetTabs: true,
    readOnly: false,
  };
  let shellContext = { locale: 'en-US', theme: 'light', readOnly: false };
  let dragOver = false;

  const fontBridge = createShellFontBridge(hooks.fontTimeoutMs);

  const postEvent = (event, payload) => {
    port.postMessage({ type: 'xlsx6-event', event, payload });
  };

  const unsubFonts = fontBridge.relay.add((request) => {
    postEvent('shell_fonts', request);
  });

  const emitDocumentChange = (reason) => {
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

  const handleRequest = async (req) => {
    const { requestId, method, params = {} } = req;
    const replyOk = (result, transfer = []) => {
      port.postMessage({ type: 'xlsx6-response', requestId, ok: true, result }, transfer);
    };
    const replyErr = (code, message) => {
      port.postMessage({
        type: 'xlsx6-response',
        requestId,
        ok: false,
        error: { code, message },
      });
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
          for (const key of ['showToolbar', 'showFormulaBar', 'showStatusBar', 'showSheetTabs', 'readOnly']) {
            if (typeof params[key] === 'boolean') {
              chrome[key] = params[key];
            }
          }
          hooks.onChromeChange?.({ ...chrome });
          replyOk({ chrome: { ...chrome } });
          return;
        }
        case 'automation.execute': {
          const op = String(params.op ?? 'action');
          if (op === 'action' && params.action && typeof params.action === 'object') {
            const res = session.dispatchAction(params.action);
            if (!res.ok) {
              replyErr('AUTOMATION_FAILED', String(res.state?.error ?? 'Action failed'));
              return;
            }
            emitDocumentChange('automation.action');
            replyOk(res.state);
            return;
          }
          if (op === 'batch' && Array.isArray(params.actions)) {
            const res = session.dispatchBatch(params.actions);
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
          shellContext = { ...shellContext, ...params };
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
        case 'readParagraphRange': {
          const res = session.readParagraphRange(params);
          if (!res.ok) {
            replyErr('READ_RANGE_FAILED', String(res.state?.error ?? 'readParagraphRange failed'));
            return;
          }
          replyOk(res.state);
          return;
        }
        case 'applyCopilotEdits': {
          const edits = Array.isArray(params) ? params : params.edits;
          if (!Array.isArray(edits)) {
            replyErr('INVALID_ARGUMENT', 'applyCopilotEdits requires { edits: [...] }');
            return;
          }
          const res = session.applyCopilotEdits(edits);
          if (!res.ok) {
            replyErr('COPILOT_EDIT_FAILED', String(res.state?.error ?? 'applyCopilotEdits failed'));
            return;
          }
          emitDocumentChange('applyCopilotEdits');
          replyOk(res.state);
          return;
        }
        case 'enableHostFonts': {
          const syncResult = await syncHostFontsToWasm(session, fontBridge.provider, {
            registerBrowserFontFace: params.registerBrowserFontFace === true,
          });
          hooks.onHostFontsSynced?.(syncResult);
          replyOk(syncResult);
          return;
        }
        case 'hostFontsReply': {
          replyOk(fontBridge.reply(params));
          return;
        }
        case 'shell_shortcut': {
          const key = typeof params.key === 'string'
            ? params.key
            : typeof params.shortcut === 'string'
              ? params.shortcut
              : null;
          if (!key) {
            replyErr('INVALID_ARGUMENT', 'shell_shortcut requires { key: string } or { shortcut: string }');
            return;
          }
          const payload = {
            reason: 'shell_shortcut',
            sessionId,
            key,
            shortcut: typeof params.shortcut === 'string' ? params.shortcut : key,
            ctrlKey: Boolean(params.ctrlKey),
            metaKey: Boolean(params.metaKey),
            shiftKey: Boolean(params.shiftKey),
            altKey: Boolean(params.altKey),
          };
          hooks.onShellShortcut?.(payload);
          postEvent('shell_shortcut', payload);
          replyOk({ handled: true, key: payload.key, shortcut: payload.shortcut });
          return;
        }
        case 'shell_command': {
          if (typeof params.command !== 'string' || params.command.length === 0) {
            replyErr('INVALID_ARGUMENT', 'shell_command requires { command: string }');
            return;
          }
          const args = params.args && typeof params.args === 'object' && !Array.isArray(params.args)
            ? params.args
            : undefined;
          const payload = {
            reason: 'shell_command',
            sessionId,
            command: params.command,
            args,
          };
          hooks.onShellCommand?.(payload);
          postEvent('shell_command', payload);
          replyOk({ handled: true, command: payload.command });
          return;
        }
        default:
          replyErr('UNKNOWN_METHOD', `Unknown host shell RPC method '${method}'`);
      }
    } catch (err) {
      replyErr('INTERNAL_ERROR', err instanceof Error ? err.message : String(err));
    }
  };

  const onMessage = (ev) => {
    const data = ev.data;
    if (data && typeof data === 'object' && data.type === 'xlsx6-request' && typeof data.requestId === 'string') {
      void handleRequest(data);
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
    fontBridge,
    sendShellShortcut(shortcut, meta = {}) {
      postEvent('shell_shortcut', { shortcut, sessionId, ...meta });
    },
    sendShellCommand(command, args = {}) {
      postEvent('shell_command', { command, args, sessionId });
    },
    emitDocumentChange,
    dispose() {
      unsubFonts();
      fontBridge.dispose();
      port.removeEventListener?.('message', onMessage);
      port.close?.();
    },
  };
}
