import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import zlib from 'node:zlib';

import {
  XLSX6_ABI_VERSION,
  XLSX6_MAX_FILE_BYTES,
  HostFontsBridge,
  createXlsx6EmbedBridge,
  loadXlsx6Wasm,
} from '../dist/index.js';
import { createXlsx6ReactAdapter } from '../adapters/react.js';
import { createXlsx6VueAdapter } from '../adapters/vue.js';
import { Xlsx6StudioElement } from '../adapters/web-component.js';

const WEB_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const REPO_ROOT = path.resolve(WEB_DIR, '..');
const WASM_PATH = process.env.XLSX6_WASM_PATH
  ? path.resolve(process.env.XLSX6_WASM_PATH)
  : path.join(WEB_DIR, 'xlsx6_wasm.wasm');

function findSystemTrueTypeFont() {
  const candidates = [
    '/Applications/LibreOffice.app/Contents/Resources/fonts/truetype/LiberationSans-Regular.ttf',
    '/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf',
    '/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf',
    '/System/Library/Fonts/Supplemental/Arial.ttf',
    '/Library/Fonts/Arial.ttf',
  ];
  for (const p of candidates) {
    if (fs.existsSync(p)) return p;
  }
  return null;
}

function decodePngToRgba(pngBytes) {
  assert.deepEqual(pngBytes.subarray(0, 8), Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]));
  let pos = 8;
  let width = 0;
  let height = 0;
  let colorType = 0;
  const idatChunks = [];
  while (pos + 8 <= pngBytes.length) {
    const len = pngBytes.readUInt32BE(pos);
    const type = pngBytes.subarray(pos + 4, pos + 8).toString('ascii');
    const data = pngBytes.subarray(pos + 8, pos + 8 + len);
    pos += 12 + len;
    if (type === 'IHDR') {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      colorType = data[9];
    } else if (type === 'IDAT') {
      idatChunks.push(data);
    } else if (type === 'IEND') {
      break;
    }
  }
  assert.equal(colorType, 6, 'Expected RGBA8 PNG from xlsx6 CLI');
  const raw = zlib.inflateSync(Buffer.concat(idatChunks));
  const stride = width * 4;
  const out = new Uint8Array(width * height * 4);
  const prev = new Uint8Array(stride);
  let inOff = 0;
  for (let y = 0; y < height; y++) {
    const ftype = raw[inOff++];
    const row = new Uint8Array(raw.subarray(inOff, inOff + stride));
    inOff += stride;
    if (ftype === 1) {
      for (let i = 4; i < stride; i++) row[i] = (row[i] + row[i - 4]) & 0xff;
    } else if (ftype === 2) {
      for (let i = 0; i < stride; i++) row[i] = (row[i] + prev[i]) & 0xff;
    } else if (ftype === 3) {
      for (let i = 0; i < stride; i++) {
        const left = i >= 4 ? row[i - 4] : 0;
        row[i] = (row[i] + ((left + prev[i]) >> 1)) & 0xff;
      }
    } else if (ftype === 4) {
      for (let i = 0; i < stride; i++) {
        const a = i >= 4 ? row[i - 4] : 0;
        const b = prev[i];
        const c = i >= 4 ? prev[i - 4] : 0;
        const p = a + b - c;
        const pa = Math.abs(p - a);
        const pb = Math.abs(p - b);
        const pc = Math.abs(p - c);
        const pr = pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
        row[i] = (row[i] + pr) & 0xff;
      }
    }
    prev.set(row);
    out.set(row, y * stride);
  }
  return { width, height, rgba: out };
}

test('WASM cdylib init, multi-session isolation, 508 formulas, 6 locales, undo/redo, codecs', async () => {
  const engine = await loadXlsx6Wasm(fs.readFileSync(WASM_PATH));
  assert.equal(engine.abiVersion, XLSX6_ABI_VERSION);
  assert.equal(engine.maxFileBytes, XLSX6_MAX_FILE_BYTES);

  const s1 = engine.createSession();
  const s2 = engine.createBlankSession();
  assert.notEqual(s1.id, s2.id, 'Multi-session handles must be distinct');

  const init1 = s1.init(1766577600000);
  assert.equal(init1.ok, true);
  assert.ok(init1.state.engine_stats.fn_catalog_count >= 508, `Expected >=508 functions, got ${init1.state.engine_stats.fn_catalog_count}`);
  assert.equal(init1.state.cell_info.display_text, '3,100');

  // Mutate s1 and verify s2 remains unaffected
  const edit1 = s1.dispatchAction({ type: 'SetUserInput', sheet: 0, addr: 'B2', raw_input: '2420' });
  assert.equal(edit1.ok, true);
  const d2 = s1.select('D2');
  assert.equal(d2.state.cell_info.display_text, '4,100');
  const s2State = s2.getDocumentState();
  assert.equal(s2State.state.dirty, false);

  // 6 locales
  const locales = d2.state.cell_info.locales;
  assert.equal(locales['en-US'], '=SUM(B2:C2)');
  assert.equal(locales['ko-KR'], '=SUM(B2:C2)');
  assert.equal(locales['ja-JP'], '=SUM(B2:C2)');
  assert.equal(locales['de-DE'], '=SUMME(B2:C2)');
  assert.equal(locales['fr-FR'], '=SOMME(B2:C2)');
  assert.equal(locales['es-ES'], '=SUMA(B2:C2)');

  // Undo/Redo
  const u = s1.undo();
  assert.equal(u.state.cell_info.display_text, '3,100');
  const r = s1.redo();
  assert.equal(r.state.cell_info.display_text, '4,100');

  // Real .xlsx load / recalc / export across XLSX, ODS, XLS, CSV, PDF
  const fixturePath = path.join(REPO_ROOT, 'artifacts/phase4_dx.xlsx');
  const fixtureBytes = fs.readFileSync(fixturePath);
  const loaded = s2.loadFile(fixtureBytes, 'xlsx');
  assert.equal(loaded.ok, true);
  assert.ok(loaded.state.sheet_names.length >= 3);

  for (const fmt of ['xlsx', 'ods', 'xls', 'csv_utf8', 'csv_cp949', 'pdf']) {
    const exp = s2.exportFile(fmt);
    assert.equal(exp.ok, true, `export ${fmt} failed`);
    assert.ok(exp.binary.byteLength >= 32, `export ${fmt} too small`);
  }

  s1.destroy();
  s2.destroy();
});

test('ConsorsOffice MessagePort RPC + host-fonts-v1 + document-change-events-v1', async () => {
  const engine = await loadXlsx6Wasm(fs.readFileSync(WASM_PATH));
  const session = engine.createSession();
  session.init(1766577600000);

  const channel = new MessageChannel();
  const events = [];
  let chromeObserved = null;
  let shellCtxObserved = null;
  let dragObserved = null;

  const bridge = createXlsx6EmbedBridge(channel.port2, session, 'sess-test-1', {
    onChromeChange: (c) => { chromeObserved = c; },
    onShellContextChange: (ctx) => { shellCtxObserved = ctx; },
    onDragOverChange: (d) => { dragObserved = d; },
  });

  const fontPath = findSystemTrueTypeFont();
  const fontBytes = fontPath ? fs.readFileSync(fontPath) : null;

  // Wire host side of MessagePort (both RPC responses and host-fonts-v1 shell responder)
  const pendingRpc = new Map();
  let rpcSeq = 0;
  channel.port1.addEventListener('message', (ev) => {
    const data = ev.data;
    if (data?.type === 'xlsx6-event') {
      events.push(data);
    } else if (data?.type === 'xlsx6-response') {
      const p = pendingRpc.get(data.requestId);
      if (p) {
        pendingRpc.delete(data.requestId);
        p.resolve(data);
      }
    } else if (data?.reason === 'shell_fonts') {
      if (data.op === 'list') {
        channel.port1.postMessage({
          reason: 'shell_fonts_response',
          requestId: data.requestId,
          ok: true,
          fonts: fontBytes
            ? [{ face: 'LiberationSans-Regular', family: 'Liberation Sans', faceIndex: 0, revision: '1' }]
            : [],
        });
      } else if (data.op === 'read' && fontBytes) {
        const copy = fontBytes.buffer.slice(fontBytes.byteOffset, fontBytes.byteOffset + fontBytes.byteLength);
        channel.port1.postMessage(
          {
            reason: 'shell_fonts_response',
            requestId: data.requestId,
            ok: true,
            face: data.face,
            family: 'Liberation Sans',
            faceIndex: 0,
            revision: '1',
            buffer: copy,
          },
          [copy]
        );
      }
    }
  });
  channel.port1.start();

  const callRpc = (method, params = {}, transfer = []) =>
    new Promise((resolve) => {
      const requestId = `req-${++rpcSeq}`;
      pendingRpc.set(requestId, { resolve });
      channel.port1.postMessage({ type: 'xlsx6-request', requestId, method, params }, transfer);
    });

  // 1. ready
  const readyRes = await callRpc('ready');
  assert.equal(readyRes.ok, true);
  assert.equal(readyRes.result.protocolVersion, 1);
  assert.equal(readyRes.result.maxFileBytes, XLSX6_MAX_FILE_BYTES);

  // 2. host-fonts-v1 bridge sync
  const fontsBridge = new HostFontsBridge(channel.port2);
  if (fontBytes) {
    const synced = await fontsBridge.syncHostFontsToSession(session);
    assert.ok(synced.registered >= 1, 'host-fonts-v1 must register font bytes into WASM');
    assert.deepEqual(synced.faces, ['LiberationSans-Regular']);
  }

  // 3. loadFile (transferable ArrayBuffer), verifyBytes, getDocumentState, notifySaved, getPrintPages
  const fixtureBytes = fs.readFileSync(path.join(REPO_ROOT, 'artifacts/phase4_dx.xlsx'));
  const verifyRes = await callRpc('verifyBytes', { bytes: fixtureBytes, format: 'xlsx' });
  assert.equal(verifyRes.ok, true);
  assert.equal(verifyRes.result.valid, true);

  const loadBuf = fixtureBytes.buffer.slice(fixtureBytes.byteOffset, fixtureBytes.byteOffset + fixtureBytes.byteLength);
  const loadRes = await callRpc('loadFile', { buffer: loadBuf, format: 'xlsx' }, [loadBuf]);
  assert.equal(loadRes.ok, true);

  const docState = await callRpc('getDocumentState');
  assert.equal(docState.ok, true);
  assert.ok(docState.result.sheet_count >= 3);

  const savedRes = await callRpc('notifySaved');
  assert.equal(savedRes.ok, true);
  assert.equal(savedRes.result.dirty, false);

  const pagesRes = await callRpc('getPrintPages', { dpi: 96 });
  assert.equal(pagesRes.ok, true);
  assert.equal(pagesRes.result.pages.length, 3);

  // 4. chrome.set, setShellContext, setDragOver, getCaretRect, automation.execute
  const chromeRes = await callRpc('chrome.set', { showToolbar: false, readOnly: true });
  assert.equal(chromeRes.ok, true);
  assert.equal(chromeObserved.showToolbar, false);

  const ctxRes = await callRpc('setShellContext', { locale: 'ko-KR', theme: 'dark' });
  assert.equal(ctxRes.ok, true);
  assert.equal(shellCtxObserved.locale, 'ko-KR');

  const dragRes = await callRpc('setDragOver', { active: true });
  assert.equal(dragRes.ok, true);
  assert.equal(dragObserved, true);

  const caretRes = await callRpc('getCaretRect');
  assert.equal(caretRes.ok, true);
  assert.ok(typeof caretRes.result.x === 'number');

  const autoRes = await callRpc('automation.execute', { op: 'explainPlan' });
  assert.equal(autoRes.ok, true);

  // 5. exportXlsx, exportOds, exportCsv, exportPdf
  for (const method of ['exportXlsx', 'exportOds', 'exportCsv', 'exportPdf']) {
    const exp = await callRpc(method);
    assert.equal(exp.ok, true, `${method} failed`);
    assert.ok(exp.result.buffer instanceof ArrayBuffer);
    assert.ok(exp.result.byteLength >= 32);
  }

  // 6. createBlankDocument + shell_shortcut + shell_command
  const blankRes = await callRpc('createBlankDocument');
  assert.equal(blankRes.ok, true);
  bridge.sendShellShortcut('Mod+S');
  bridge.sendShellCommand('file.save');
  await new Promise((r) => setTimeout(r, 20));

  assert.ok(events.some((e) => e.event === 'ready'));
  assert.ok(events.some((e) => e.event === 'document-change-events-v1'));
  assert.ok(events.some((e) => e.event === 'shell_shortcut'));
  assert.ok(events.some((e) => e.event === 'shell_command'));

  fontsBridge.dispose();
  bridge.dispose();
  channel.port1.close();
  session.destroy();
});

test('100.000% 0-LSB Native CLI PNG == Browser WASM RGBA8 parity', async (t) => {
  const cliPath = path.join(REPO_ROOT, 'target/release/xlsx6');
  const fontPath = findSystemTrueTypeFont();
  if (!fs.existsSync(cliPath)) {
    t.skip(`Native CLI not built at ${cliPath}`);
    return;
  }
  if (!fontPath) {
    t.skip('No system TrueType font available for identical native/WASM font parity check');
    return;
  }

  const fixturePath = path.join(REPO_ROOT, 'artifacts/phase4_dx.xlsx');
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'xlsx6_wasm_parity_'));
  try {
    // Render via native CLI using `--strict-font <fontPath>` so both CLI and WASM use the exact same single TTF face
    execFileSync(
      cliPath,
      ['render', fixturePath, '--out-dir', tmpDir, '--sheet', 'Executive Summary', '--dpi', '96', '--strict-font', fontPath],
      { cwd: REPO_ROOT, stdio: 'pipe' }
    );
    const cliPng = fs.readFileSync(path.join(tmpDir, 'page_001.png'));
    const nativeImg = decodePngToRgba(cliPng);

    const engine = await loadXlsx6Wasm(fs.readFileSync(WASM_PATH));
    const session = engine.createBlankSession();
    const fontCount = session.registerFontBytes(fs.readFileSync(fontPath), 0);
    assert.ok(fontCount >= 1);
    const loaded = session.loadFile(fs.readFileSync(fixturePath), 'xlsx');
    assert.equal(loaded.ok, true);
    session.recalculate();

    const wasmImg = session.renderPageRgba(0, 0, 96, { copy: true });
    assert.equal(wasmImg.width, nativeImg.width, 'Width mismatch between native CLI PNG and WASM RGBA8');
    assert.equal(wasmImg.height, nativeImg.height, 'Height mismatch between native CLI PNG and WASM RGBA8');
    assert.equal(wasmImg.rgba.byteLength, nativeImg.rgba.byteLength);

    let diffBytes = 0;
    for (let i = 0; i < nativeImg.rgba.byteLength; i++) {
      if (wasmImg.rgba[i] !== nativeImg.rgba[i]) {
        diffBytes++;
      }
    }
    assert.equal(
      diffBytes,
      0,
      `Expected 100.000% 0-LSB Native CLI PNG == WASM RGBA8 parity, found ${diffBytes} differing bytes`
    );
    session.destroy();
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});

test('PROVENANCE.json Fail-Closed verification & framework adapter exports', () => {
  execFileSync(process.execPath, [path.join(WEB_DIR, 'verify-provenance.mjs')], {
    cwd: WEB_DIR,
    stdio: 'pipe',
  });
  assert.equal(typeof createXlsx6ReactAdapter, 'function');
  assert.equal(typeof createXlsx6VueAdapter, 'function');
  assert.equal(typeof Xlsx6StudioElement, 'function');
});
