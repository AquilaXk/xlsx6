# xlsx6-web-demo (Local WebAssembly Studio & Embed Bridge)

Private local WebAssembly SDK, CSP-hardened Studio UI, framework adapters, and host office shell `MessagePort` embed bridge for [xlsx6](https://github.com/AquilaXk/xlsx6). Requires Node.js 24+ (or any modern browser with WebAssembly).

This directory is `"private": true` and is not published to the npm registry. It ships as part of the repository and GitHub Release WASM bundles alongside the deterministic `wasm32-unknown-unknown` binary (`0` imports, `23` exports, `PROVENANCE.json`).

## Local Studio & Quick start

Start the local CSP + COOP/COEP Studio server from the repository root:

```bash
npm run dev            # http://127.0.0.1:4176
```

Import the local pure-ESM SDK directly in Node.js or a bundler:

```ts
import fs from 'node:fs';
import { loadXlsx6Wasm } from './dist/index.js';

const engine = await loadXlsx6Wasm();
const session = engine.createSample();

// Register TrueType font bytes for deterministic RGBA8 and PDF 1.7 rendering
session.registerFontBytes(fs.readFileSync('../assets/fonts/Carlito-Regular.ttf'));

// Edit a cell, recalculate across 508 formulas, render RGBA8, and export
session.dispatchAction({ type: 'SetUserInput', sheet: 0, addr: 'B2', raw_input: '2420' });
session.recalculate();

const page = session.renderPageRgba(0, 0, 96, { copy: true });
const pdf = session.exportPdf();
fs.writeFileSync('report.pdf', pdf.binary);

session.destroy();
```

## Module entry points

- `./dist/index.js`: `loadXlsx6Wasm`, `Xlsx6WasmEngine`, `Xlsx6Session`, embed protocol, host font bridge, and WebGPU renderer.
- `./embed/protocol.js`: `createXlsx6EmbedBridge`, `isUsableParentOrigin`, `XLSX6_CONNECT_TYPE`.
- `./embed/host-fonts.js`: `createShellFontBridge`, `syncHostFontsToWasm`, `HostFontsBridge` (`host-fonts-v1`).
- `./adapters/react.js`: `createXlsx6ReactAdapter`, `paintRgbaToCanvas` (zero-copy `ImageData`).
- `./adapters/vue.js`: `createXlsx6VueAdapter` (single `onMounted` lifecycle, clean unmount destroy).
- `./adapters/web-component.js`: `Xlsx6StudioElement` (`<xlsx6-studio>`).
- `./adapters/webgpu.js`: `createPageRenderer`, `WebGpuPageRenderer` (256-byte row alignment with Canvas2D fallback).
- `./xlsx6_wasm.wasm`: standalone deterministic `wasm32-unknown-unknown` binary.
- `./PROVENANCE.json`: Fail-Closed SHA-256 provenance manifest.

## Host embed RPC & font bridge

Attach a session to a host office shell over a `MessagePort` handshake (`xlsx6-connect`) with strict parent-origin validation (`isUsableParentOrigin`) and `host-fonts-v1` font streaming (`enableHostFonts` / `hostFontsReply`):

```ts
import {
  createXlsx6EmbedBridge,
  isUsableParentOrigin,
  loadXlsx6Wasm,
} from './dist/index.js';

const engine = await loadXlsx6Wasm();
const session = engine.createSession();

window.addEventListener('message', (event) => {
  if (!isUsableParentOrigin(event.origin)) return;
  if (event.data?.type !== 'xlsx6-connect' || !event.ports[0]) return;

  const bridge = createXlsx6EmbedBridge(event.ports[0], session, event.data.sessionId, {
    onHostFontsSynced: (res) => console.log('Synced host fonts:', res.families),
  });
  window.addEventListener('beforeunload', () => bridge.dispose(), { once: true });
});
```

Supported host embed RPCs (`19/19`): `ready`, `loadFile`, `createBlankDocument`, `exportXlsx`, `exportOds`, `exportCsv`, `exportPdf`, `verifyBytes`, `getDocumentState`, `notifySaved`, `getPrintPages`, `renderPage`, `readParagraphRange`, `applyCopilotEdits`, `chrome.set`, `automation.execute`, `setShellContext`, `setDragOver`, `getCaretRect`, `enableHostFonts`, `hostFontsReply`, plus inbound and outbound `shell_shortcut` and `shell_command`.

## Verification

```bash
npm run verify:provenance      # Verify SHA-256 manifest, 0 host path leaks, 0 imports, 23 exports
npm test                       # WASM multi-session, 19/19 embed RPCs, adapters, 100% 0-LSB native==WASM parity
node ./dev-server.mjs --check  # CSP + COOP/COEP dev-server self-check
```

## License

Dual-licensed under `MIT OR Apache-2.0`. See [LICENSE](LICENSE).
