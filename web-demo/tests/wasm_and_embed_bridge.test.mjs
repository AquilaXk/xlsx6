import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath, pathToFileURL } from 'node:url';
import zlib from 'node:zlib';

import {
  XLSX6_ABI_VERSION,
  XLSX6_MAX_FILE_BYTES,
  XLSX6_WEBGPU_WGSL,
  HostFontsBridge,
  WebGpuPageRenderer,
  Xlsx6Session,
  Xlsx6WasmEngine,
  alignBytesPerRow,
  createPageRenderer,
  createShellFontBridge,
  createXlsx6EmbedBridge,
  isUsableParentOrigin,
  loadXlsx6Wasm,
  syncHostFontsToWasm,
} from '../dist/index.js';
import { createXlsx6ReactAdapter, paintRgbaToCanvas } from '../adapters/react.js';
import { createXlsx6VueAdapter } from '../adapters/vue.js';
import { Xlsx6StudioElement } from '../adapters/web-component.js';

const WEB_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const REPO_ROOT = path.resolve(WEB_DIR, '..');
const WASM_PATH = process.env.XLSX6_WASM_PATH
  ? path.resolve(process.env.XLSX6_WASM_PATH)
  : path.join(WEB_DIR, 'xlsx6_wasm.wasm');

function findSystemTrueTypeFont() {
  const candidates = [
    path.join(REPO_ROOT, 'assets/fonts/Carlito-Regular.ttf'),
    '/usr/share/fonts/truetype/crosextra/Carlito-Regular.ttf',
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

class MockImageData {
  constructor(data, width, height) {
    if (typeof SharedArrayBuffer === 'function' && data.buffer instanceof SharedArrayBuffer) {
      throw new TypeError('ImageData cannot directly wrap a SharedArrayBuffer');
    }
    this.data = data;
    this.width = width;
    this.height = height;
  }
}

function createMock2dCanvas() {
  const puts = [];
  const ctx = {
    putImageData(imgData, dx, dy) {
      puts.push({ imgData, dx, dy });
    },
  };
  const canvas = {
    width: 0,
    height: 0,
    puts,
    getContext(kind) {
      return kind === '2d' ? ctx : null;
    },
  };
  return canvas;
}

async function withMockImageData(fn) {
  const prev = globalThis.ImageData;
  globalThis.ImageData = MockImageData;
  try {
    return await fn();
  } finally {
    if (prev === undefined) {
      delete globalThis.ImageData;
    } else {
      globalThis.ImageData = prev;
    }
  }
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
  const sSample = engine.createSample();
  assert.notEqual(s1.id, s2.id, 'Multi-session handles must be distinct');
  assert.notEqual(sSample.id, s1.id, 'Sample session handle must be distinct');
  const sampleExport = sSample.exportXlsx();
  assert.equal(sampleExport.ok, true);
  assert.ok(sampleExport.binary.byteLength > 1024, 'createSample() must export a non-trivial XLSX');
  const sampleReload = sSample.createSampleDocument();
  assert.equal(sampleReload.ok, true);
  sSample.destroy();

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

test('Host office shell MessagePort 19/19 RPC + host-fonts-v1 (enableHostFonts/hostFontsReply) + inbound shell RPCs', async () => {
  const engine = await loadXlsx6Wasm(fs.readFileSync(WASM_PATH));
  const session = engine.createSession();
  session.init(1766577600000);

  const fontPath = findSystemTrueTypeFont();
  assert.ok(fontPath !== null, 'No system TrueType font found for host-fonts-v1 round-trip test');
  const fontBytes = fs.readFileSync(fontPath);

  const channel = new MessageChannel();
  const events = [];
  const shellFontRequests = [];
  let chromeObserved = null;
  let shellCtxObserved = null;
  let dragObserved = null;
  let shortcutObserved = null;
  let commandObserved = null;
  let fontsSyncedObserved = null;

  const bridge = createXlsx6EmbedBridge(channel.port2, session, 'sess-test-1', {
    onChromeChange: (c) => { chromeObserved = c; },
    onShellContextChange: (ctx) => { shellCtxObserved = ctx; },
    onDragOverChange: (d) => { dragObserved = d; },
    onShellShortcut: (s) => { shortcutObserved = s; },
    onShellCommand: (cmd) => { commandObserved = cmd; },
    onHostFontsSynced: (res) => { fontsSyncedObserved = res; },
  });

  const pendingRpc = new Map();
  let rpcSeq = 0;
  const callRpc = (method, params = {}, transfer = []) =>
    new Promise((resolve) => {
      const requestId = `req-${++rpcSeq}`;
      pendingRpc.set(requestId, { resolve });
      channel.port1.postMessage({ type: 'xlsx6-request', requestId, method, params }, transfer);
    });

  // Wire host side of MessagePort: RPC responses, host-fonts-v1 shell_fonts -> hostFontsReply, legacy HostFontsBridge
  channel.port1.addEventListener('message', (ev) => {
    const data = ev.data;
    if (data?.type === 'xlsx6-event') {
      events.push(data);
      if (data.event === 'shell_fonts' && data.payload?.reason === 'shell_fonts') {
        const req = data.payload;
        shellFontRequests.push(req);
        if (req.op === 'list') {
          void callRpc('hostFontsReply', {
            requestId: req.requestId,
            list: {
              revision: 'rev-1',
              faces: [{ id: 'face-liberation', family: 'Liberation Sans', faceIndex: 0 }],
            },
          });
        } else if (req.op === 'read') {
          const copy = fontBytes.buffer.slice(fontBytes.byteOffset, fontBytes.byteOffset + fontBytes.byteLength);
          void callRpc(
            'hostFontsReply',
            {
              requestId: req.requestId,
              data: { bytes: copy, faceIndex: 0 },
            },
            [copy]
          );
        }
      }
    } else if (data?.type === 'xlsx6-response') {
      const p = pendingRpc.get(data.requestId);
      if (p) {
        pendingRpc.delete(data.requestId);
        p.resolve(data);
      }
    } else if (data?.reason === 'shell_fonts') {
      // Backwards-compat HostFontsBridge responder
      if (data.op === 'list') {
        channel.port1.postMessage({
          reason: 'shell_fonts_response',
          requestId: data.requestId,
          ok: true,
          fonts: [{ face: 'LiberationSans-Regular', family: 'Liberation Sans', faceIndex: 0, revision: '1' }],
        });
      } else if (data.op === 'read') {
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

  // 1. ready
  const readyRes = await callRpc('ready');
  assert.equal(readyRes.ok, true);
  assert.equal(readyRes.result.protocolVersion, 1);
  assert.equal(readyRes.result.maxFileBytes, XLSX6_MAX_FILE_BYTES);

  // 2. Host office shell host-fonts-v1 RPC round-trip (enableHostFonts -> shell_fonts schemaVersion:1 -> hostFontsReply)
  const enableFontsRes = await callRpc('enableHostFonts', { registerBrowserFontFace: false });
  assert.equal(enableFontsRes.ok, true, `enableHostFonts failed: ${JSON.stringify(enableFontsRes.error)}`);
  assert.equal(enableFontsRes.result.revision, 'rev-1');
  assert.equal(enableFontsRes.result.registeredCount, 1);
  assert.deepEqual(enableFontsRes.result.families, ['Liberation Sans']);
  assert.ok(session.fontCount() >= 1, 'enableHostFonts must register font bytes into WASM session');
  assert.equal(fontsSyncedObserved?.registeredCount, 1);

  assert.equal(shellFontRequests.length, 2);
  assert.equal(shellFontRequests[0].schemaVersion, 1);
  assert.equal(shellFontRequests[0].reason, 'shell_fonts');
  assert.equal(shellFontRequests[0].op, 'list');
  assert.equal(shellFontRequests[1].schemaVersion, 1);
  assert.equal(shellFontRequests[1].reason, 'shell_fonts');
  assert.equal(shellFontRequests[1].op, 'read');
  assert.equal(shellFontRequests[1].face, 'face-liberation');
  assert.equal(shellFontRequests[1].revision, 'rev-1');

  // hostFontsReply validation: unknown requestId returns accepted:false; unknown field fails closed
  const staleReply = await callRpc('hostFontsReply', { requestId: 99999, list: { revision: 'r', faces: [] } });
  assert.equal(staleReply.ok, true);
  assert.deepEqual(staleReply.result, { accepted: false });
  const badFieldReply = await callRpc('hostFontsReply', { requestId: 1, unexpectedField: true });
  assert.equal(badFieldReply.ok, false);

  // Backwards-compatible HostFontsBridge still works
  const legacyFontsBridge = new HostFontsBridge(channel.port2);
  const legacySynced = await legacyFontsBridge.syncHostFontsToSession(session);
  assert.ok(legacySynced.registered >= 1);
  assert.deepEqual(legacySynced.faces, ['LiberationSans-Regular']);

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

  // 5. Inbound shell_shortcut & shell_command RPCs
  const shortcutRes = await callRpc('shell_shortcut', { key: 's', ctrlKey: true });
  assert.equal(shortcutRes.ok, true);
  assert.equal(shortcutRes.result.handled, true);
  assert.equal(shortcutRes.result.key, 's');
  assert.equal(shortcutObserved?.key, 's');
  assert.equal(shortcutObserved?.ctrlKey, true);

  const cmdRes = await callRpc('shell_command', { command: 'workbook.recalc', args: { force: true } });
  assert.equal(cmdRes.ok, true);
  assert.equal(cmdRes.result.handled, true);
  assert.equal(cmdRes.result.command, 'workbook.recalc');
  assert.equal(commandObserved?.command, 'workbook.recalc');
  assert.deepEqual(commandObserved?.args, { force: true });

  // 6. exportXlsx, exportOds, exportCsv, exportPdf
  for (const method of ['exportXlsx', 'exportOds', 'exportCsv', 'exportPdf']) {
    const exp = await callRpc(method);
    assert.equal(exp.ok, true, `${method} failed`);
    assert.ok(exp.result.buffer instanceof ArrayBuffer);
    assert.ok(exp.result.byteLength >= 32);
  }

  // 7. createBlankDocument + outbound shell_shortcut + shell_command
  const blankRes = await callRpc('createBlankDocument');
  assert.equal(blankRes.ok, true);
  bridge.sendShellShortcut('Mod+S');
  bridge.sendShellCommand('file.save');
  await new Promise((r) => setTimeout(r, 20));

  assert.ok(events.some((e) => e.event === 'ready'));
  assert.ok(events.some((e) => e.event === 'document-change-events-v1'));
  assert.ok(events.some((e) => e.event === 'shell_shortcut'));
  assert.ok(events.some((e) => e.event === 'shell_command'));
  assert.ok(events.some((e) => e.event === 'shell_fonts'));

  legacyFontsBridge.dispose();
  bridge.dispose();
  channel.port1.close();
  session.destroy();
});

test('readParagraphRange + applyCopilotEdits RPCs end-to-end against real WASM session', async () => {
  const engine = await loadXlsx6Wasm(fs.readFileSync(WASM_PATH));
  const session = engine.createSession();

  const channel = new MessageChannel();
  const events = [];
  const bridge = createXlsx6EmbedBridge(channel.port2, session, 'sess-copilot');
  const pending = new Map();
  let seq = 0;
  channel.port1.addEventListener('message', (ev) => {
    const d = ev.data;
    if (d?.type === 'xlsx6-event') events.push(d);
    if (d?.type === 'xlsx6-response') {
      const p = pending.get(d.requestId);
      if (p) {
        pending.delete(d.requestId);
        p.resolve(d);
      }
    }
  });
  channel.port1.start();

  const callRpc = (method, params = {}) =>
    new Promise((resolve) => {
      const requestId = `c-${++seq}`;
      pending.set(requestId, { resolve });
      channel.port1.postMessage({ type: 'xlsx6-request', requestId, method, params });
    });

  const rangeRes = await callRpc('readParagraphRange', { sheetIdx: 0, start: 0, count: 10 });
  assert.equal(rangeRes.ok, true, `readParagraphRange failed: ${JSON.stringify(rangeRes)}`);
  assert.ok(Array.isArray(rangeRes.result.paragraphs) && rangeRes.result.paragraphs.length > 0);

  const editRes = await callRpc('applyCopilotEdits', {
    edits: [
      { addr: 'A12', raw_input: 'CopilotBonus' },
      { addr: 'B12', raw_input: '=250*4' },
    ],
  });
  assert.equal(editRes.ok, true, `applyCopilotEdits failed: ${JSON.stringify(editRes)}`);
  assert.equal(editRes.result.applied, 2);
  assert.ok(editRes.result.revision >= 1);

  const verifyRange = await callRpc('readParagraphRange', { sheetIdx: 0, start: 0, count: 200 });
  assert.equal(verifyRange.ok, true);
  assert.ok(verifyRange.result.paragraphs.some((p) => p.addr === 'A12' && p.text === 'CopilotBonus'));
  assert.ok(verifyRange.result.paragraphs.some((p) => p.addr === 'B12' && (p.text === '1000' || p.text === '1,000')));

  // Invalid edits fails closed
  const badEditRes = await callRpc('applyCopilotEdits', { edits: 'not-an-array' });
  assert.equal(badEditRes.ok, false);
  assert.equal(badEditRes.error.code, 'INVALID_ARGUMENT');

  await new Promise((r) => setTimeout(r, 15));
  const changeEv = events.find(
    (e) => e.event === 'document-change-events-v1' && e.payload?.reason === 'applyCopilotEdits'
  );
  assert.ok(changeEv, 'applyCopilotEdits must emit document-change-events-v1');
  assert.ok(changeEv.payload.revision >= 1);

  bridge.dispose();
  channel.port1.close();
  session.destroy();
});

test('isUsableParentOrigin validates http/https/tauri and rejects null/empty/javascript/file', () => {
  assert.equal(isUsableParentOrigin('http://localhost:4176'), true);
  assert.equal(isUsableParentOrigin('https://app.host-shell.example'), true);
  assert.equal(isUsableParentOrigin('tauri://localhost'), true);
  assert.equal(isUsableParentOrigin('https://sub.domain.test:8443'), true);

  assert.equal(isUsableParentOrigin(''), false);
  assert.equal(isUsableParentOrigin('null'), false);
  assert.equal(isUsableParentOrigin(null), false);
  assert.equal(isUsableParentOrigin(undefined), false);
  assert.equal(isUsableParentOrigin('javascript:alert(1)'), false);
  assert.equal(isUsableParentOrigin('file:///etc/passwd'), false);
  assert.equal(isUsableParentOrigin('data:text/html,<h1>x</h1>'), false);
  assert.equal(isUsableParentOrigin('about:blank'), false);
  assert.equal(isUsableParentOrigin('not-a-url'), false);
});

test('Vue 3 adapter creates exactly 1 WASM session (no double onMounted leak) and destroys on unmount', async () => {
  await withMockImageData(async () => {
    const mountedHooks = [];
    const unmountHooks = [];
    const watchers = [];
    const mockCanvas = createMock2dCanvas();

    const mockVue = {
      ref(initial) {
        return { value: initial };
      },
      onMounted(fn) {
        mountedHooks.push(fn);
      },
      onBeforeUnmount(fn) {
        unmountHooks.push(fn);
      },
      watch(source, cb) {
        watchers.push({ source, cb });
      },
      h(tag, props, children) {
        if (tag === 'canvas' && props?.ref) {
          props.ref.value = mockCanvas;
        }
        return { tag, props, children };
      },
    };

    const origCreateSession = Xlsx6WasmEngine.prototype.createSession;
    let sessionsCreated = 0;
    Xlsx6WasmEngine.prototype.createSession = function spiedCreateSession() {
      sessionsCreated += 1;
      return origCreateSession.call(this);
    };

    try {
      const { Xlsx6StudioVue } = createXlsx6VueAdapter(mockVue);
      const emitted = [];
      const props = {
        wasmSource: fs.readFileSync(WASM_PATH),
        sheetIdx: 0,
        pageIdx: 0,
        dpi: 96,
        blank: false,
      };
      const renderFn = Xlsx6StudioVue.setup(props, {
        emit(event, payload) {
          emitted.push({ event, payload });
        },
      });
      // Render template so canvas ref binds
      renderFn();

      assert.equal(mountedHooks.length, 1, 'Xlsx6StudioVue must register strictly ONE onMounted hook');
      assert.equal(unmountHooks.length, 1, 'Xlsx6StudioVue must register strictly ONE onBeforeUnmount hook');

      await mountedHooks[0]();
      assert.equal(sessionsCreated, 1, 'Exactly ONE WASM session must be created (no double-session leak)');

      const readyEv = emitted.find((e) => e.event === 'ready');
      assert.ok(readyEv, 'Vue adapter must emit ready event');
      const createdSession = readyEv.payload.session;
      assert.equal(createdSession.destroyed, false);
      assert.equal(mockCanvas.puts.length, 1, 'Vue adapter must paint rendered page onto canvas');

      // Updating props triggers watch re-render on the SAME session
      props.dpi = 120;
      watchers[0].cb();
      assert.equal(mockCanvas.puts.length, 2, 'Watch callback must re-render on dpi change');
      assert.equal(sessionsCreated, 1, 'Re-render must not create a new session');

      // Unmount destroys the single session cleanly
      unmountHooks[0]();
      assert.equal(createdSession.destroyed, true, 'onBeforeUnmount must destroy the single WASM session');
    } finally {
      Xlsx6WasmEngine.prototype.createSession = origCreateSession;
    }
  });
});

test('WebComponent attributeChangedCallback re-renders on sheet/page/dpi and reloads on wasm-url', async () => {
  await withMockImageData(async () => {
    const attrs = new Map([
      ['wasm-url', pathToFileURL(WASM_PATH).href],
      ['sheet', '0'],
      ['page', '0'],
      ['dpi', '96'],
    ]);
    const mockCanvas = createMock2dCanvas();
    const el = new Xlsx6StudioElement();
    el._canvas = mockCanvas;
    el.getAttribute = (name) => attrs.get(name) ?? null;

    await el.connectedCallback();
    assert.ok(el.session, 'connectedCallback must initialize session');
    const firstSession = el.session;
    assert.equal(mockCanvas.puts.length, 1);

    const renderCalls = [];
    const origRender = el.renderCurrentPage.bind(el);
    el.renderCurrentPage = () => {
      renderCalls.push({
        sheet: attrs.get('sheet'),
        page: attrs.get('page'),
        dpi: attrs.get('dpi'),
      });
      origRender();
    };

    // Unchanged value is a no-op
    el.attributeChangedCallback('dpi', '96', '96');
    assert.equal(renderCalls.length, 0);

    // Updating dpi / sheet / page re-renders
    attrs.set('dpi', '120');
    el.attributeChangedCallback('dpi', '96', '120');
    assert.equal(renderCalls.length, 1);
    assert.equal(renderCalls[0].dpi, '120');
    assert.equal(mockCanvas.puts.length, 2);

    attrs.set('sheet', '0');
    el.attributeChangedCallback('sheet', '1', '0');
    assert.equal(renderCalls.length, 2);

    attrs.set('page', '0');
    el.attributeChangedCallback('page', '1', '0');
    assert.equal(renderCalls.length, 3);

    // Updating wasm-url destroys previous session and creates a fresh one
    await el.attributeChangedCallback('wasm-url', 'old.wasm', pathToFileURL(WASM_PATH).href);
    assert.equal(firstSession.destroyed, true, 'Updating wasm-url must destroy previous session');
    assert.ok(el.session && el.session !== firstSession && !el.session.destroyed);

    el.disconnectedCallback();
    assert.equal(el.session, null);
  });
});

test('paintRgbaToCanvas zero-copy ImageData view + WebGPU renderer and Canvas2D fallback', async () => {
  await withMockImageData(async () => {
    // 1. Zero-copy view for regular ArrayBuffer
    const canvas = createMock2dCanvas();
    const backing = new ArrayBuffer(64);
    const rgba = new Uint8ClampedArray(backing, 16, 16); // 2x2 RGBA8 subview
    rgba.fill(200);
    assert.equal(paintRgbaToCanvas(canvas, rgba, 2, 2), true);
    assert.equal(canvas.puts.length, 1);
    assert.equal(canvas.puts[0].imgData.data.buffer, backing, 'paintRgbaToCanvas must be zero-copy for ArrayBuffer');
    assert.equal(canvas.puts[0].imgData.data.byteOffset, 16);

    // 2. Safe copy ONLY when backed by SharedArrayBuffer
    const sab = new SharedArrayBuffer(16);
    const sharedRgba = new Uint8ClampedArray(sab);
    sharedRgba.fill(42);
    assert.equal(paintRgbaToCanvas(canvas, sharedRgba, 2, 2), true);
    assert.equal(canvas.puts.length, 2);
    assert.notEqual(canvas.puts[1].imgData.data.buffer, sab, 'SharedArrayBuffer must be copied for ImageData');
    assert.equal(canvas.puts[1].imgData.data[0], 42);

    // 3. createPageRenderer automatic fallback to Canvas2D when navigator.gpu is absent
    const fallbackCanvas = createMock2dCanvas();
    const fallbackRenderer = await createPageRenderer(fallbackCanvas, { preferWebGpu: true });
    assert.equal(fallbackRenderer.backend, 'canvas2d');
    assert.equal(fallbackRenderer.renderRgba(rgba, 2, 2), true);
    assert.equal(fallbackCanvas.puts.length, 1);
    assert.equal(fallbackCanvas.puts[0].imgData.data.buffer, backing);
    fallbackRenderer.dispose();

    // 4. WebGPU renderer pipeline + 256-byte row alignment + dispose
    assert.ok(XLSX6_WEBGPU_WGSL.includes('@vertex') && XLSX6_WEBGPU_WGSL.includes('@fragment'));
    assert.equal(alignBytesPerRow(10), 256);
    assert.equal(alignBytesPerRow(64), 256);
    assert.equal(alignBytesPerRow(65), 512);

    const writeCalls = [];
    const drawCalls = [];
    let shaderCode = null;
    let textureDestroyed = 0;
    let contextUnconfigured = 0;

    const mockDevice = {
      createShaderModule({ code }) {
        shaderCode = code;
        return { code };
      },
      createSampler(opts) {
        return { opts };
      },
      createRenderPipeline(desc) {
        return { desc, getBindGroupLayout: () => ({ layout: 0 }) };
      },
      createTexture(desc) {
        return {
          desc,
          createView: () => ({ view: true }),
          destroy: () => { textureDestroyed += 1; },
        };
      },
      createBindGroup(desc) {
        return { desc };
      },
      createCommandEncoder() {
        return {
          beginRenderPass() {
            return {
              setPipeline() {},
              setBindGroup() {},
              draw(vCount) { drawCalls.push(vCount); },
              end() {},
            };
          },
          finish() { return { cmdBuf: true }; },
        };
      },
      queue: {
        writeTexture(dest, data, layout, size) {
          writeCalls.push({ dest, data, layout, size });
        },
        submit() {},
      },
    };
    const mockGpuContext = {
      configure() {},
      getCurrentTexture: () => ({ createView: () => ({ swapView: true }) }),
      unconfigure: () => { contextUnconfigured += 1; },
    };
    const mockGpuCanvas = {
      width: 0,
      height: 0,
      getContext(kind) {
        return kind === 'webgpu' ? mockGpuContext : null;
      },
    };

    const prevNavDescriptor = Object.getOwnPropertyDescriptor(globalThis, 'navigator');
    Object.defineProperty(globalThis, 'navigator', {
      configurable: true,
      value: {
        gpu: {
          getPreferredCanvasFormat: () => 'bgra8unorm',
          requestAdapter: async () => ({ requestDevice: async () => mockDevice }),
        },
      },
    });
    try {
      const gpuRenderer = await createPageRenderer(mockGpuCanvas, { preferWebGpu: true });
      assert.ok(gpuRenderer instanceof WebGpuPageRenderer);
      assert.equal(gpuRenderer.backend, 'webgpu');
      assert.equal(shaderCode, XLSX6_WEBGPU_WGSL);

      // Non-256-aligned width (10px -> 40B/row -> padded to 256B/row)
      const unaligned = new Uint8ClampedArray(10 * 4 * 4);
      unaligned[0] = 255;
      assert.equal(gpuRenderer.renderRgba(unaligned, 10, 4), true);
      assert.equal(writeCalls.length, 1);
      assert.equal(writeCalls[0].layout.bytesPerRow, 256);
      assert.equal(writeCalls[0].data.byteLength, 256 * 4);
      assert.equal(drawCalls[0], 6);

      // 256-aligned width (64px -> 256B/row -> zero-copy direct upload)
      const aligned = new Uint8ClampedArray(64 * 2 * 4);
      assert.equal(gpuRenderer.renderRgba(aligned, 64, 2), true);
      assert.equal(writeCalls.length, 2);
      assert.equal(writeCalls[1].layout.bytesPerRow, 256);
      assert.equal(writeCalls[1].data.buffer, aligned.buffer, '256-aligned width must upload zero-copy');
      assert.equal(textureDestroyed, 1, 'Resize must destroy previous GPU texture');

      gpuRenderer.dispose();
      assert.equal(textureDestroyed, 2);
      assert.equal(contextUnconfigured, 1);
    } finally {
      if (prevNavDescriptor) {
        Object.defineProperty(globalThis, 'navigator', prevNavDescriptor);
      } else {
        delete globalThis.navigator;
      }
    }
  });
});

test('100.000% 0-LSB Native CLI PNG == Browser WASM RGBA8 parity', async () => {
  const targetDir = process.env.CARGO_TARGET_DIR || path.join(REPO_ROOT, 'target');
  const cliPath = path.join(targetDir, 'release/xlsx6');
  const fontPath = findSystemTrueTypeFont();
  assert.ok(fs.existsSync(cliPath), `Native CLI not built at ${cliPath} (Fail-Closed: no skip allowed)`);
  assert.ok(fontPath !== null, 'No system TrueType font available for identical native/WASM font parity check');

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
  const pkg = JSON.parse(fs.readFileSync(path.join(WEB_DIR, 'package.json'), 'utf8'));
  const prov = JSON.parse(fs.readFileSync(path.join(WEB_DIR, 'PROVENANCE.json'), 'utf8'));
  assert.equal(pkg.name, 'xlsx6-web-demo');
  assert.equal(prov.package, 'xlsx6-web-demo');
  assert.equal(pkg.private, true);
  assert.equal(pkg.engines?.node, '>=24.0.0');
  assert.equal(pkg.publishConfig, undefined);
  assert.equal(typeof createXlsx6ReactAdapter, 'function');
  assert.equal(typeof createXlsx6VueAdapter, 'function');
  assert.equal(typeof Xlsx6StudioElement, 'function');
  assert.equal(typeof createShellFontBridge, 'function');
  assert.equal(typeof syncHostFontsToWasm, 'function');
  assert.equal(typeof WebGpuPageRenderer, 'function');
  assert.equal(typeof createPageRenderer, 'function');
});
