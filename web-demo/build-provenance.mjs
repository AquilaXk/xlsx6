#!/usr/bin/env node
/**
 * Builds `xlsx6-wasm` (`wasm32-unknown-unknown --release --locked`) when `--build-wasm` is passed,
 * copies the fresh `xlsx6_wasm.wasm` binary into `web-demo/`, and generates Fail-Closed
 * `web-demo/PROVENANCE.json` (host office shell schemaVersion 1).
 */

import crypto from 'node:crypto';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const WEB_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(WEB_DIR, '..');
const CARGO_TARGET_DIR = process.env.CARGO_TARGET_DIR || path.join(REPO_ROOT, 'target');
const WASM_TARGET_PATH = path.join(CARGO_TARGET_DIR, 'wasm32-unknown-unknown/release/xlsx6_wasm.wasm');
const WASM_DEST_PATH = path.join(WEB_DIR, 'xlsx6_wasm.wasm');
const PROVENANCE_PATH = path.join(WEB_DIR, 'PROVENANCE.json');

const BUILD_COMMAND =
  'CARGO_BUILD_JOBS=2 cargo build -p xlsx6-wasm --target wasm32-unknown-unknown --release --locked';

function sha256File(filePath) {
  const data = fs.readFileSync(filePath);
  return {
    bytes: data.byteLength,
    sha256: crypto.createHash('sha256').update(data).digest('hex'),
  };
}

function runCmd(cmd, args, cwd = REPO_ROOT) {
  return execFileSync(cmd, args, { cwd, encoding: 'utf8' }).trim();
}

const doBuildWasm = process.argv.includes('--build-wasm') || !fs.existsSync(WASM_DEST_PATH);
if (doBuildWasm) {
  const rustflags = `--remap-path-prefix=${REPO_ROOT}=/xlsx6`;
  execFileSync(
    'cargo',
    ['build', '-p', 'xlsx6-wasm', '--target', 'wasm32-unknown-unknown', '--release', '--locked'],
    {
      cwd: REPO_ROOT,
      stdio: 'inherit',
      env: { ...process.env, CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS ?? '2', RUSTFLAGS: rustflags },
    }
  );
  if (!fs.existsSync(WASM_TARGET_PATH)) {
    throw new Error(`Expected fresh cdylib at ${WASM_TARGET_PATH}`);
  }
  fs.copyFileSync(WASM_TARGET_PATH, WASM_DEST_PATH);
}

// Sync LICENSE into web-demo for self-contained local WASM release bundles
const rootLicense = path.join(REPO_ROOT, 'LICENSE');
if (fs.existsSync(rootLicense)) {
  fs.copyFileSync(rootLicense, path.join(WEB_DIR, 'LICENSE'));
}

const pkg = JSON.parse(fs.readFileSync(path.join(WEB_DIR, 'package.json'), 'utf8'));
let commit = 'unknown';
try {
  commit = runCmd('git', ['rev-parse', 'HEAD']);
} catch {
  // outside git checkout
}
let rustToolchain = 'unknown';
try {
  rustToolchain = runCmd('rustc', ['--version']);
} catch {
  // ignore
}

const trackedFiles = [
  'xlsx6_wasm.wasm',
  'package.json',
  'dist/index.js',
  'dist/index.d.ts',
  'embed/protocol.ts',
  'embed/protocol.js',
  'embed/protocol.d.ts',
  'embed/host-fonts.ts',
  'embed/host-fonts.js',
  'embed/host-fonts.d.ts',
  'adapters/react.js',
  'adapters/react.d.ts',
  'adapters/vue.js',
  'adapters/vue.d.ts',
  'adapters/web-component.js',
  'adapters/web-component.d.ts',
  'adapters/webgpu.js',
  'adapters/webgpu.d.ts',
  'index.html',
  'studio.js',
  'styles/studio.css',
];

const artifacts = {};
for (const rel of trackedFiles) {
  const full = path.join(WEB_DIR, rel);
  if (!fs.existsSync(full)) {
    throw new Error(`Missing required package artifact: ${rel}`);
  }
  artifacts[rel] = sha256File(full);
}

const provenance = {
  schemaVersion: 1,
  package: pkg.name,
  version: pkg.version,
  license: pkg.license,
  commit,
  rustToolchain,
  wasmTarget: 'wasm32-unknown-unknown',
  abiVersion: 2,
  maxFileBytes: 67108864,
  buildCommand: BUILD_COMMAND,
  rustflags: '--remap-path-prefix=<repo>=/xlsx6',
  artifacts,
};

fs.writeFileSync(PROVENANCE_PATH, JSON.stringify(provenance, null, 2) + '\n', 'utf8');
console.log(
  `Wrote ${PROVENANCE_PATH} (${Object.keys(artifacts).length} artifacts, wasm=${artifacts['xlsx6_wasm.wasm'].bytes} bytes, sha256=${artifacts['xlsx6_wasm.wasm'].sha256.slice(0, 12)}...)`
);
