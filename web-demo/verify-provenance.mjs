#!/usr/bin/env node
/**
 * Fail-Closed verifier for `web-demo/PROVENANCE.json` (host office shell contract).
 */

import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const WEB_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(WEB_DIR, '..');
const PROVENANCE_PATH = path.join(WEB_DIR, 'PROVENANCE.json');

function fail(msg) {
  console.error(`PROVENANCE VERIFY FAIL: ${msg}`);
  process.exit(1);
}

if (!fs.existsSync(PROVENANCE_PATH)) {
  fail(`missing ${PROVENANCE_PATH}`);
}

const prov = JSON.parse(fs.readFileSync(PROVENANCE_PATH, 'utf8'));
const pkg = JSON.parse(fs.readFileSync(path.join(WEB_DIR, 'package.json'), 'utf8'));
if (prov.schemaVersion !== 1) fail(`unsupported schemaVersion: ${prov.schemaVersion}`);
if (!prov.package || !prov.version) fail('missing package/version metadata');
if (prov.package !== pkg.name || prov.version !== pkg.version) {
  fail(`package metadata mismatch: PROVENANCE.json=${prov.package}@${prov.version}, package.json=${pkg.name}@${pkg.version}`);
}
if (!prov.artifacts || typeof prov.artifacts !== 'object') fail('missing artifacts map');

const required = ['xlsx6_wasm.wasm', 'dist/index.js', 'dist/index.d.ts', 'embed/protocol.ts', 'embed/host-fonts.ts'];
for (const req of required) {
  if (!prov.artifacts[req]) fail(`required artifact '${req}' missing from PROVENANCE.json`);
}

let verified = 0;
for (const [rel, meta] of Object.entries(prov.artifacts)) {
  const full = path.join(WEB_DIR, rel);
  if (!fs.existsSync(full)) fail(`artifact missing on disk: ${rel}`);
  const data = fs.readFileSync(full);
  if (data.byteLength !== meta.bytes) {
    fail(`size mismatch for ${rel}: expected ${meta.bytes}, actual ${data.byteLength}`);
  }
  const actualSha = crypto.createHash('sha256').update(data).digest('hex');
  if (actualSha !== meta.sha256) {
    fail(`sha256 mismatch for ${rel}: expected ${meta.sha256}, actual ${actualSha}`);
  }
  verified += 1;
}

// Verify WASM binary has 0 host path leaks (deterministic --remap-path-prefix)
const wasmBytes = fs.readFileSync(path.join(WEB_DIR, 'xlsx6_wasm.wasm'));
const wasmLatin1 = wasmBytes.toString('latin1');
for (const leakedPrefix of ['/Users/', '/home/', 'C:\\Users\\', REPO_ROOT]) {
  if (leakedPrefix && wasmLatin1.includes(leakedPrefix)) {
    fail(`xlsx6_wasm.wasm leaked host path prefix '${leakedPrefix}' (rebuild with --remap-path-prefix)`);
  }
}

// Verify WASM binary has 0 external imports and expected cdylib exports
const mod = new WebAssembly.Module(wasmBytes);
const imports = WebAssembly.Module.imports(mod);
if (imports.length !== 0) {
  fail(`xlsx6_wasm.wasm must have 0 imports, got ${imports.length}`);
}
const exportNames = new Set(WebAssembly.Module.exports(mod).map((e) => e.name));
for (const sym of [
  'memory',
  'xlsx6_abi_version',
  'xlsx6_stage_json_alloc',
  'xlsx6_stage_bin_alloc',
  'xlsx6_stage_font_alloc',
  'xlsx6_session_create',
  'xlsx6_session_create_sample',
  'xlsx6_register_font_bytes',
  'xlsx6_session_dispatch',
  'xlsx6_render_page_rgba',
]) {
  if (!exportNames.has(sym)) {
    fail(`xlsx6_wasm.wasm missing required export '${sym}'`);
  }
}

console.log(
  `PROVENANCE VERIFY PASS: ${verified} artifacts SHA-256 verified, ` +
    `wasm=${wasmBytes.byteLength}B, host_paths=0, imports=0, exports=${exportNames.size}, commit=${prov.commit}.`
);
