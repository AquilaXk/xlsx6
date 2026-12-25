import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const wasmPath = process.env.XLSX6_WASM_PATH
  ? path.resolve(process.env.XLSX6_WASM_PATH)
  : path.join(__dirname, 'xlsx6_wasm_bridge.wasm');

function hasMagic(bytes, magic) {
  if (bytes.length < magic.length) return false;
  for (let i = 0; i < magic.length; i++) {
    if (bytes[i] !== magic[i]) return false;
  }
  return true;
}

async function main() {
  assert.ok(fs.existsSync(wasmPath), `WASM binary not found at ${wasmPath}`);
  const wasmBytes = fs.readFileSync(wasmPath);
  const t0 = performance.now();
  const { instance } = await WebAssembly.instantiate(wasmBytes, {});
  const exports = instance.exports;
  assert.equal(typeof exports.main, 'function', 'WASM must export main');
  assert.ok(exports.memory instanceof WebAssembly.Memory, 'WASM must export memory');
  assert.ok(
    exports.__indirect_function_table instanceof WebAssembly.Table,
    'WASM must export __indirect_function_table'
  );
  exports.main(0, 0);

  const u32 = new Uint32Array(exports.memory.buffer);
  let hdrIdx = -1;
  for (let i = 0; i < u32.length - 24; i++) {
    if (u32[i] === 0x584C5358 && u32[i + 1] === 0x365F5742 && u32[i + 2] === i * 4) {
      hdrIdx = i;
      break;
    }
  }
  assert.ok(hdrIdx >= 0, 'WasmMailboxHeader signature not found');
  const dispatch = exports.__indirect_function_table.get(u32[hdrIdx + 3]);
  assert.equal(typeof dispatch, 'function', 'Mailbox dispatch function not found');

  function callWasm(cmdObj, binBytes) {
    const hdr = new Uint32Array(exports.memory.buffer, hdrIdx * 4, 24);
    const encoded = Buffer.from(JSON.stringify(cmdObj), 'utf8');
    assert.ok(encoded.length <= hdr[5], 'Request JSON exceeds mailbox buffer');
    new Uint8Array(exports.memory.buffer, hdr[4], encoded.length).set(encoded);
    hdr[14] = encoded.length;
    if (binBytes && binBytes.length > 0) {
      assert.ok(binBytes.length <= hdr[7], 'Request binary exceeds mailbox buffer');
      new Uint8Array(exports.memory.buffer, hdr[6], binBytes.length).set(binBytes);
      hdr[15] = binBytes.length;
    } else {
      hdr[15] = 0;
    }
    const seq = dispatch(0);
    const h2 = new Uint32Array(exports.memory.buffer, hdrIdx * 4, 24);
    const ok = h2[16] === 1;
    const jsonStr = Buffer.from(exports.memory.buffer, h2[8], h2[17]).toString('utf8');
    const bLen = h2[21];
    const bin = new Uint8Array(exports.memory.buffer.slice(h2[12], h2[12] + bLen));
    return { seq, ok, state: JSON.parse(jsonStr), bin };
  }

  // 1. Init & scene payload sanity
  const initRes = callWasm({ cmd: 'init', clock_ms: 1766577600000 });
  assert.equal(initRes.ok, true, 'init must succeed');
  assert.ok(
    initRes.state.engine_stats.fn_catalog_count >= 500,
    `expected >= 500 catalog functions, got ${initRes.state.engine_stats.fn_catalog_count}`
  );
  assert.ok(initRes.state.scene.cells.length > 0, 'scene must contain cells');
  assert.ok(initRes.state.scene.cols.length > 0, 'scene must contain column headers');
  assert.ok(initRes.state.scene.rows.length > 0, 'scene must contain row headers');
  assert.equal(initRes.state.active_cell, 'D2');
  assert.equal(initRes.state.cell_info.display_text, '3,100');
  assert.equal(initRes.state.cell_info.canonical_a1, '=SUM(B2:C2)');
  console.log(
    `  [1/7 Init] OK: fn_catalog=${initRes.state.engine_stats.fn_catalog_count}, ` +
      `actions=${initRes.state.engine_stats.action_variants}, cells=${initRes.state.scene.cells.length}`
  );

  // 2. Formula recalculation via JSON EditorAction dispatch
  const editRes = callWasm({
    cmd: 'dispatch_action',
    action: { type: 'SetUserInput', sheet: 0, addr: 'B2', raw_input: '2420' },
  });
  assert.equal(editRes.ok, true, 'SetUserInput B2=2420 must succeed');
  const d2After = callWasm({ cmd: 'select', addr: 'D2' });
  assert.equal(d2After.state.cell_info.display_text, '4,100', 'D2 must recalculate to 4,100');
  const d7After = callWasm({ cmd: 'select', addr: 'D7' });
  assert.equal(d7After.state.cell_info.display_text, '12,810', 'D7 total must recalculate to 12,810');
  console.log('  [2/7 Recalc] OK: B2=2420 -> D2=4,100, D7=12,810');

  // 3. Undo / Redo invertibility
  callWasm({ cmd: 'select', addr: 'D2' });
  const undoRes = callWasm({ cmd: 'undo' });
  assert.equal(undoRes.ok, true);
  assert.equal(undoRes.state.cell_info.display_text, '3,100', 'undo must restore D2=3,100');
  assert.equal(undoRes.state.can_redo, true, 'can_redo must be true after undo');
  const redoRes = callWasm({ cmd: 'redo' });
  assert.equal(redoRes.ok, true);
  assert.equal(redoRes.state.cell_info.display_text, '4,100', 'redo must restore D2=4,100');
  assert.equal(redoRes.state.can_undo, true, 'can_undo must be true after redo');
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
    assert.equal(
      locales[loc],
      expectedFormula,
      `locale ${loc} formula mismatch: expected ${expectedFormula}, got ${locales[loc]}`
    );
  }
  const setDe = callWasm({ cmd: 'set_locale', locale: 'de-DE' });
  assert.equal(setDe.ok, true);
  assert.equal(setDe.state.locale, 'de-DE');
  const deInput = callWasm({
    cmd: 'dispatch_action',
    action: {
      type: 'SetCellFormulaLocalized',
      sheet: 0,
      addr: 'D2',
      localized_formula: '=SUMME(B2:C2)',
    },
  });
  assert.equal(deInput.ok, true);
  assert.equal(deInput.state.cell_info.display_text, '4.100', 'de-DE thousands separator must format 4100 as 4.100');
  assert.equal(deInput.state.cell_info.canonical_a1, '=SUM(B2:C2)');
  const setEn = callWasm({ cmd: 'set_locale', locale: 'en-US' });
  assert.equal(setEn.state.cell_info.display_text, '4,100', 'en-US thousands separator must restore 4,100');
  console.log('  [4/7 6-Locale AST] OK: en-US, ko-KR, ja-JP, de-DE(SUMME), fr-FR(SOMME), es-ES(SUMA)');

  // 5. AutoFilter toggle & SUBTOTAL(109, ...) recalculation
  const afOn = callWasm({ cmd: 'load_preset', preset: 'autofilter_ops' });
  assert.equal(afOn.ok, true);
  assert.equal(afOn.state.filter_active, true, 'autofilter_ops should start filtered');
  assert.equal(afOn.state.scene.rows.length, 8, 'filtered grid should hide 2 rows (8 visible)');
  assert.equal(afOn.state.cell_info.display_text, '25,970', 'filtered SUBTOTAL(109) must be 25,970');
  const afOff = callWasm({ cmd: 'toggle_filter' });
  assert.equal(afOff.ok, true);
  assert.equal(afOff.state.filter_active, false, 'toggle_filter must clear active filter');
  assert.equal(afOff.state.scene.rows.length, 10, 'unfiltered grid must show all 10 rows');
  assert.equal(afOff.state.cell_info.display_text, '27,260', 'unfiltered SUBTOTAL(109) must be 27,260');
  console.log('  [5/7 AutoFilter] OK: active(8 rows, SUBTOTAL=25,970) -> cleared(10 rows, SUBTOTAL=27,260)');

  // 6. Finance / ETS / Dynamic Array Spill preset
  const etsRes = callWasm({ cmd: 'load_preset', preset: 'finance_ets' });
  assert.equal(etsRes.ok, true);
  assert.equal(etsRes.state.active_cell, 'B8');
  assert.equal(etsRes.state.cell_info.display_text, '230.14');
  assert.ok(etsRes.state.scene.cells.length >= 40, 'finance_ets must populate calculated cells');
  console.log(`  [6/7 Finance/ETS] OK: B8=${etsRes.state.cell_info.display_text}, cells=${etsRes.state.scene.cells.length}`);

  // 7. Multi-format XLSX / ODS / XLS / CSV(UTF-8, CP949) / PDF export & import roundtrip
  const codecSummary = [];
  for (const fmt of ['xlsx', 'ods', 'xls', 'csv_utf8', 'csv_cp949', 'pdf']) {
    const exp = callWasm({ cmd: 'export_file', format: fmt });
    assert.equal(exp.ok, true, `export ${fmt} must succeed`);
    assert.ok(exp.bin.length >= 16, `export ${fmt} returned too few bytes (${exp.bin.length})`);

    if (fmt === 'xlsx' || fmt === 'ods') {
      assert.ok(hasMagic(exp.bin, [0x50, 0x4b, 0x03, 0x04]), `${fmt} must have ZIP PK header`);
    } else if (fmt === 'xls') {
      assert.ok(
        hasMagic(exp.bin, [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]),
        'xls must have OLE2 CFB header'
      );
    } else if (fmt === 'pdf') {
      const pdfHead = Buffer.from(exp.bin.slice(0, 5)).toString('ascii');
      const pdfTail = Buffer.from(exp.bin.slice(-32)).toString('ascii');
      assert.equal(pdfHead, '%PDF-', 'pdf must start with %PDF-');
      assert.ok(pdfTail.includes('%%EOF'), 'pdf must end with %%EOF');
    }

    if (fmt !== 'pdf') {
      const imp = callWasm({ cmd: 'import_file', format: fmt }, exp.bin);
      assert.equal(imp.ok, true, `import roundtrip for ${fmt} must succeed`);
      assert.ok(imp.state.scene.cells.length > 0, `re-imported ${fmt} must have non-empty cells`);
    }
    codecSummary.push(`${fmt}=${exp.bin.length}B`);
  }
  console.log(`  [7/7 Codecs] OK: ${codecSummary.join(', ')}`);

  const ms = (performance.now() - t0).toFixed(1);
  console.log(
    `WASM32 RUNTIME VERIFICATION PASS: 7/7 functional gates verified on ${path.basename(wasmPath)} in ${ms} ms.`
  );
}

main().catch((err) => {
  console.error('WASM32 RUNTIME VERIFICATION FAILED:', err);
  process.exit(1);
});
