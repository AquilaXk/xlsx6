import {
  XLSX6_CONNECT_TYPE,
  XLSX6_EMBED_PROTOCOL_VERSION,
  createPageRenderer,
  createXlsx6EmbedBridge,
  isUsableParentOrigin,
  loadXlsx6Wasm,
  syncHostFontsToWasm,
} from './dist/index.js';
import { paintRgbaToCanvas } from './adapters/react.js';

const shellEl = document.getElementById('studio-shell');
const topbarEl = document.getElementById('topbar');
const formulaBarEl = document.getElementById('formula-bar');
const statusBarEl = document.getElementById('statusbar');
const statusBadgeEl = document.getElementById('wasm-status-badge');
const cellRefEl = document.getElementById('active-cell-ref');
const formulaInputEl = document.getElementById('formula-input');
const presetSelectEl = document.getElementById('preset-select');
const localeSelectEl = document.getElementById('locale-select');
const fileInputEl = document.getElementById('file-input');
const canvasEl = document.getElementById('xlsx6-canvas');
const inspectorListEl = document.getElementById('inspector-list');
const statusTextEl = document.getElementById('status-text');

let session = null;
let embedBridge = null;
let pageRenderer = null;
let currentState = null;

function setStatus(text, ok = true) {
  statusBadgeEl.textContent = text;
  statusBadgeEl.className = ok ? 'badge badge-ok' : 'badge badge-err';
}

function renderToCanvas() {
  if (!session || !canvasEl) return;
  try {
    const page = session.renderPageRgba(currentState?.sheet_idx ?? 0, 0, 96);
    if (pageRenderer) {
      pageRenderer.renderRgba(page.rgba, page.width, page.height);
    } else {
      paintRgbaToCanvas(canvasEl, page.rgba, page.width, page.height);
    }
  } catch (err) {
    statusTextEl.textContent = `Render notice: ${err instanceof Error ? err.message : String(err)}`;
  }
}

function syncUiFromReply(reply) {
  currentState = reply.state;
  const info = currentState?.cell_info ?? {};
  cellRefEl.textContent = currentState?.active_cell ?? 'A1';
  formulaInputEl.value = info.raw_input ?? '';
  if (currentState?.locale) {
    localeSelectEl.value = currentState.locale;
  }
  inspectorListEl.replaceChildren();
  const rows = [
    ['Display', info.display_text ?? ''],
    ['Canonical A1', info.canonical_a1 ?? '-'],
    ['R1C1', info.r1c1 ?? '-'],
    ['Functions', String(currentState?.engine_stats?.fn_catalog_count ?? 0)],
    ['Undo / Redo', `${currentState?.undo_depth ?? 0} / ${currentState?.redo_depth ?? 0}`],
    ['Fonts Loaded', String(session?.fontCount() ?? 0)],
    ['Renderer', pageRenderer?.backend ?? 'canvas2d'],
  ];
  for (const [k, v] of rows) {
    const li = document.createElement('li');
    li.textContent = `${k}: ${v}`;
    inspectorListEl.appendChild(li);
  }
  renderToCanvas();
}

function applyChrome(chrome) {
  topbarEl.classList.toggle('hidden', !chrome.showToolbar);
  formulaBarEl.classList.toggle('hidden', !chrome.showFormulaBar);
  statusBarEl.classList.toggle('hidden', !chrome.showStatusBar);
  formulaInputEl.disabled = Boolean(chrome.readOnly);
}

async function boot() {
  const t0 = performance.now();
  try {
    const [engine, renderer] = await Promise.all([
      loadXlsx6Wasm('./xlsx6_wasm.wasm'),
      createPageRenderer(canvasEl, { preferWebGpu: true }),
    ]);
    pageRenderer = renderer;
    session = engine.createSession();
    const reply = session.init(Date.now());
    const bootMs = (performance.now() - t0).toFixed(1);
    setStatus(`WASM32 Ready (${bootMs} ms · ABI v${engine.abiVersion} · ${renderer.backend})`, true);
    syncUiFromReply(reply);

    // Listen for host office shell sandboxed iframe handshake (`xlsx6-connect` + MessagePort)
    window.addEventListener('message', async (ev) => {
      if (!isUsableParentOrigin(ev.origin)) return;
      const msg = ev.data;
      if (
        !msg ||
        typeof msg !== 'object' ||
        msg.type !== XLSX6_CONNECT_TYPE ||
        msg.version !== XLSX6_EMBED_PROTOCOL_VERSION
      ) {
        return;
      }
      const port = ev.ports?.[0];
      if (!port) return;
      embedBridge?.dispose();

      embedBridge = createXlsx6EmbedBridge(port, session, String(msg.sessionId ?? 'host-shell'), {
        onChromeChange: applyChrome,
        onDragOverChange: (active) => shellEl.classList.toggle('drag-over', active),
        onDocumentMutated: () => {
          syncUiFromReply(session.dispatch({ cmd: 'state' }));
        },
        onHostFontsSynced: () => {
          syncUiFromReply(session.dispatch({ cmd: 'state' }));
        },
      });

      if (
        msg.autoSyncHostFonts === true &&
        Array.isArray(msg.capabilities) &&
        msg.capabilities.includes('host-fonts-v1')
      ) {
        try {
          await syncHostFontsToWasm(session, embedBridge.fontBridge.provider, {
            registerBrowserFontFace: true,
          });
          syncUiFromReply(session.dispatch({ cmd: 'state' }));
        } catch {
          // Optional eager host font sync; shell may also call enableHostFonts / hostFontsReply RPCs.
        }
      }
    });
  } catch (err) {
    setStatus('WASM Boot Failed', false);
    statusTextEl.textContent = err instanceof Error ? err.message : String(err);
  }
}

document.getElementById('btn-apply-formula')?.addEventListener('click', () => {
  if (!session) return;
  const reply = session.dispatchAction({
    type: 'SetUserInput',
    sheet: currentState?.sheet_idx ?? 0,
    addr: currentState?.active_cell ?? 'A1',
    raw_input: formulaInputEl.value,
  });
  syncUiFromReply(reply);
  embedBridge?.emitDocumentChange('ui.formula');
});

document.getElementById('btn-undo')?.addEventListener('click', () => {
  if (!session) return;
  syncUiFromReply(session.undo());
  embedBridge?.emitDocumentChange('ui.undo');
});

document.getElementById('btn-redo')?.addEventListener('click', () => {
  if (!session) return;
  syncUiFromReply(session.redo());
  embedBridge?.emitDocumentChange('ui.redo');
});

presetSelectEl?.addEventListener('change', () => {
  if (!session) return;
  syncUiFromReply(session.dispatch({ cmd: 'load_preset', preset: presetSelectEl.value }));
});

localeSelectEl?.addEventListener('change', () => {
  if (!session) return;
  syncUiFromReply(session.setLocale(localeSelectEl.value));
});

fileInputEl?.addEventListener('change', async () => {
  if (!session || !fileInputEl.files?.[0]) return;
  const file = fileInputEl.files[0];
  const ext = file.name.split('.').pop()?.toLowerCase() ?? 'xlsx';
  const format = ext === 'ods' ? 'ods' : ext === 'xls' ? 'xls' : ext === 'csv' ? 'csv_utf8' : 'xlsx';
  const buf = await file.arrayBuffer();
  syncUiFromReply(session.loadFile(buf, format));
});

document.getElementById('btn-export-xlsx')?.addEventListener('click', () => {
  if (!session) return;
  const exp = session.exportXlsx();
  if (!exp.ok) return;
  const blob = new Blob([exp.binary], { type: exp.state?.mime ?? 'application/octet-stream' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = exp.state?.filename ?? 'xlsx6_workbook.xlsx';
  a.click();
  URL.revokeObjectURL(url);
});

window.addEventListener('keydown', (ev) => {
  if ((ev.metaKey || ev.ctrlKey) && ['s', 'o', 'p'].includes(ev.key.toLowerCase())) {
    if (embedBridge) {
      ev.preventDefault();
      embedBridge.sendShellShortcut(`Mod+${ev.key.toUpperCase()}`);
    }
  }
});

window.addEventListener('beforeunload', () => {
  embedBridge?.dispose();
  pageRenderer?.dispose();
  session?.destroy();
});

boot();
