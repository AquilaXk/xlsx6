import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { loadXlsx6Wasm } from './dist/index.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const wasmPath = process.env.XLSX6_WASM_PATH
  ? path.resolve(process.env.XLSX6_WASM_PATH)
  : path.join(__dirname, 'xlsx6_wasm.wasm');

function hasMagic(bytes, magic) {
  if (bytes.length < magic.length) return false;
  for (let i = 0; i < magic.length; i++) {
    if (bytes[i] !== magic[i]) return false;
  }
  return true;
}

async function main() {
  assert.ok(fs.existsSync(wasmPath), `WASM binary not found at ${wasmPath}`);
  const t0 = performance.now();
  const engine = await loadXlsx6Wasm(fs.readFileSync(wasmPath));
  const session = engine.createSession();

  // 1. Init & scene payload sanity
  const initRes = session.init(1766577600000);
  assert.equal(initRes.ok, true, 'init must succeed');
  assert.ok(
    initRes.state.engine_stats.fn_catalog_count >= 508,
    `expected >= 508 catalog functions, got ${initRes.state.engine_stats.fn_catalog_count}`
  );
  assert.ok(initRes.state.scene.cells.length > 0, 'scene must contain cells');
  assert.equal(initRes.state.active_cell, 'D2');
  assert.equal(initRes.state.cell_info.display_text, '3,100');
  assert.equal(initRes.state.cell_info.canonical_a1, '=SUM(B2:C2)');
  console.log(
    `  [1/7 Init] OK: fn_catalog=${initRes.state.engine_stats.fn_catalog_count}, ` +
      `actions=${initRes.state.engine_stats.action_variants}, cells=${initRes.state.scene.cells.length}`
  );

  // 2. Formula recalculation via JSON EditorAction dispatch
  const editRes = session.dispatchAction({
    type: 'SetUserInput',
    sheet: 0,
    addr: 'B2',
    raw_input: '2420',
  });
  assert.equal(editRes.ok, true, 'SetUserInput B2=2420 must succeed');
  const d2After = session.select('D2');
  assert.equal(d2After.state.cell_info.display_text, '4,100', 'D2 must recalculate to 4,100');
  const d7After = session.select('D7');
  assert.equal(d7After.state.cell_info.display_text, '12,810', 'D7 total must recalculate to 12,810');
  console.log('  [2/7 Recalc] OK: B2=2420 -> D2=4,100, D7=12,810');

  // 3. Undo / Redo invertibility
  session.select('D2');
  const undoRes = session.undo();
  assert.equal(undoRes.ok, true);
  assert.equal(undoRes.state.cell_info.display_text, '3,100', 'undo must restore D2=3,100');
  const redoRes = session.redo();
  assert.equal(redoRes.ok, true);
  assert.equal(redoRes.state.cell_info.display_text, '4,100', 'redo must restore D2=4,100');
  console.log('  [3/7 Undo/Redo] OK: 4,100 -> undo(3,100) -> redo(4,100)');

  // 4. 6-locale formula translation & localized input parsing
  const locales = redoRes.state.cell_info.locales;
  const expectedLocales = {
    'en-US': '=SUM(B2:C2)',
    'ko-KR': '=SUM(B2:C2)',
    'ja-JP': '=SUM(B2:C2)',
    'de-DE': '=SUMME(B2:C2)',
    'fr-FR': '=SOMME(B2:C2)',
    'es-ES': '=SUMA(B2:C2)',
  };
  for (const [loc, expectedFormula] of Object.entries(expectedLocales)) {
    assert.equal(locales[loc], expectedFormula, `locale ${loc} formula mismatch`);
  }
  const setDe = session.setLocale('de-DE');
  assert.equal(setDe.ok, true);
  const deInput = session.dispatchAction({
    type: 'SetCellFormulaLocalized',
    sheet: 0,
    addr: 'D2',
    localized_formula: '=SUMME(B2:C2)',
  });
  assert.equal(deInput.ok, true);
  assert.equal(deInput.state.cell_info.display_text, '4.100');
  const setEn = session.setLocale('en-US');
  assert.equal(setEn.state.cell_info.display_text, '4,100');
  console.log('  [4/7 6-Locale AST] OK: en-US, ko-KR, ja-JP, de-DE(SUMME), fr-FR(SOMME), es-ES(SUMA)');

  // 5. AutoFilter toggle & SUBTOTAL(109, ...) recalculation
  const afOn = session.dispatch({ cmd: 'load_preset', preset: 'autofilter_ops' });
  assert.equal(afOn.ok, true);
  assert.equal(afOn.state.filter_active, true);
  assert.equal(afOn.state.scene.rows.length, 8);
  assert.equal(afOn.state.cell_info.display_text, '25,970');
  const afOff = session.dispatch({ cmd: 'toggle_filter' });
  assert.equal(afOff.ok, true);
  assert.equal(afOff.state.filter_active, false);
  assert.equal(afOff.state.scene.rows.length, 10);
  assert.equal(afOff.state.cell_info.display_text, '27,260');
  console.log('  [5/7 AutoFilter] OK: active(8 rows, SUBTOTAL=25,970) -> cleared(10 rows, SUBTOTAL=27,260)');

  // 6. Finance / ETS / Dynamic Array Spill preset + zero-copy RGBA8 render
  const etsRes = session.dispatch({ cmd: 'load_preset', preset: 'finance_ets' });
  assert.equal(etsRes.ok, true);
  assert.equal(etsRes.state.active_cell, 'B8');
  assert.equal(etsRes.state.cell_info.display_text, '230.14');
  const page = session.renderPageRgba(0, 0, 96);
  assert.ok(page.width >= 100 && page.height >= 100);
  assert.equal(page.rgba.byteLength, page.width * page.height * 4);
  console.log(`  [6/7 Finance/ETS + RGBA8] OK: B8=${etsRes.state.cell_info.display_text}, page=${page.width}x${page.height}`);

  // 7. Multi-format XLSX / ODS / XLS / CSV(UTF-8, CP949) / PDF export & import roundtrip
  const codecSummary = [];
  for (const fmt of ['xlsx', 'ods', 'xls', 'csv_utf8', 'csv_cp949', 'pdf']) {
    const exp = session.exportFile(fmt);
    assert.equal(exp.ok, true, `export ${fmt} must succeed`);
    assert.ok(exp.binary.length >= 16);

    if (fmt === 'xlsx' || fmt === 'ods') {
      assert.ok(hasMagic(exp.binary, [0x50, 0x4b, 0x03, 0x04]));
    } else if (fmt === 'xls') {
      assert.ok(hasMagic(exp.binary, [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]));
    } else if (fmt === 'pdf') {
      assert.equal(Buffer.from(exp.binary.slice(0, 5)).toString('ascii'), '%PDF-');
      assert.ok(Buffer.from(exp.binary.slice(-32)).toString('ascii').includes('%%EOF'));
    }

    if (fmt !== 'pdf') {
      const imp = session.loadFile(exp.binary, fmt);
      assert.equal(imp.ok, true, `import roundtrip for ${fmt} must succeed`);
    }
    codecSummary.push(`${fmt}=${exp.binary.length}B`);
  }
  console.log(`  [7/7 Codecs] OK: ${codecSummary.join(', ')}`);

  session.destroy();
  const ms = (performance.now() - t0).toFixed(1);
  console.log(
    `WASM32 RUNTIME VERIFICATION PASS: 7/7 functional gates verified on ${path.basename(wasmPath)} in ${ms} ms.`
  );
}

main().catch((err) => {
  console.error('WASM32 RUNTIME VERIFICATION FAILED:', err);
  process.exit(1);
});
