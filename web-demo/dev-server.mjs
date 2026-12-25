#!/usr/bin/env node
/**
 * Zero-dependency CSP-hardened development HTTP server for `@aquilaxk/xlsx6-wasm` (`npm run dev`).
 * Supports `--check` self-verification mode on an ephemeral localhost port.
 */

import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.dirname(fileURLToPath(import.meta.url));
const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.wasm': 'application/wasm',
  '.ts': 'text/plain; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
};

const CSP = [
  "default-src 'self'",
  "script-src 'self' 'wasm-unsafe-eval'",
  "style-src 'self'",
  "img-src 'self' blob: data:",
  "connect-src 'self'",
  "object-src 'none'",
  "base-uri 'none'",
].join('; ');

const CHECK_ROUTES = [
  '/',
  '/studio.js',
  '/styles/studio.css',
  '/dist/index.js',
  '/xlsx6_wasm.wasm',
  '/PROVENANCE.json',
];

const isCheckMode = process.argv.includes('--check');
const portArgIdx = process.argv.indexOf('--port');
const requestedPort = isCheckMode
  ? 0
  : portArgIdx >= 0 && process.argv[portArgIdx + 1]
    ? Number(process.argv[portArgIdx + 1])
    : Number(process.env.PORT ?? 4176);

const server = http.createServer((req, res) => {
  const addr = server.address();
  const activePort = typeof addr === 'object' && addr ? addr.port : requestedPort;
  const reqUrl = new URL(req.url ?? '/', `http://127.0.0.1:${activePort}`);
  const relPath = decodeURIComponent(reqUrl.pathname === '/' ? '/index.html' : reqUrl.pathname);
  const resolved = path.resolve(ROOT, '.' + relPath);
  if (!resolved.startsWith(ROOT)) {
    res.writeHead(403, { 'Content-Type': 'text/plain; charset=utf-8' });
    res.end('Forbidden');
    return;
  }
  if (!fs.existsSync(resolved) || !fs.statSync(resolved).isFile()) {
    res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
    res.end('Not found');
    return;
  }
  const ext = path.extname(resolved).toLowerCase();
  res.writeHead(200, {
    'Content-Type': MIME[ext] ?? 'application/octet-stream',
    'Content-Security-Policy': CSP,
    'Cross-Origin-Opener-Policy': 'same-origin',
    'Cross-Origin-Embedder-Policy': 'require-corp',
    'Cache-Control': 'no-cache',
  });
  fs.createReadStream(resolved).pipe(res);
});

async function runSelfCheck(boundPort) {
  const baseUrl = `http://127.0.0.1:${boundPort}`;
  for (const route of CHECK_ROUTES) {
    const res = await fetch(`${baseUrl}${route}`);
    if (res.status !== 200) {
      throw new Error(`Expected HTTP 200 for ${route}, got ${res.status}`);
    }
    const csp = res.headers.get('content-security-policy');
    if (!csp || !csp.includes("default-src 'self'")) {
      throw new Error(`Missing or invalid Content-Security-Policy on ${route}: ${String(csp)}`);
    }
    const coop = res.headers.get('cross-origin-opener-policy');
    if (coop !== 'same-origin') {
      throw new Error(`Expected Cross-Origin-Opener-Policy: same-origin on ${route}, got ${String(coop)}`);
    }
    const coep = res.headers.get('cross-origin-embedder-policy');
    if (coep !== 'require-corp') {
      throw new Error(`Expected Cross-Origin-Embedder-Policy: require-corp on ${route}, got ${String(coep)}`);
    }
    if (route.endsWith('.wasm')) {
      const contentType = res.headers.get('content-type');
      if (contentType !== 'application/wasm') {
        throw new Error(`Expected Content-Type: application/wasm on ${route}, got ${String(contentType)}`);
      }
    }
    const body = await res.arrayBuffer();
    if (body.byteLength === 0) {
      throw new Error(`Empty response body for ${route}`);
    }
  }
  console.log(
    `DEV-SERVER CHECK PASS: ${CHECK_ROUTES.length} routes verified on ${baseUrl} (HTTP 200, CSP, COOP/COEP, application/wasm).`
  );
}

server.listen(requestedPort, '127.0.0.1', async () => {
  const addr = server.address();
  const boundPort = typeof addr === 'object' && addr ? addr.port : requestedPort;
  if (!isCheckMode) {
    console.log(`@aquilaxk/xlsx6-wasm dev server listening on http://127.0.0.1:${boundPort}`);
    return;
  }
  try {
    await runSelfCheck(boundPort);
    server.close(() => process.exit(0));
  } catch (err) {
    console.error(`DEV-SERVER CHECK FAIL: ${err instanceof Error ? err.message : String(err)}`);
    server.close(() => process.exit(1));
  }
});
