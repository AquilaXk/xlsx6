# @aquilaxk/xlsx6-wasm

Node.js 24 or newer (or any modern browser with WebAssembly). Ships a zero-dependency pure-ESM SDK, TypeScript declarations, deterministic `wasm32-unknown-unknown` binary (`0` imports, `22` exports), framework adapters, and host office shell embed bridge for [xlsx6](https://github.com/AquilaXk/xlsx6).

## Install

```bash
npm install @aquilaxk/xlsx6-wasm
```

## Quick start

```ts
import fs from 'node:fs';
import { loadXlsx6Wasm } from '@aquilaxk/xlsx6-wasm';

const engine = await loadXlsx6Wasm();
const session = engine.createBlankSession();

// Register TrueType font bytes for deterministic RGBA8 and PDF 1.7 rendering
session.registerFontBytes(fs.readFileSync('/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf'));

// Load an .xlsx/.xlsm/.ods/.xls/.csv workbook (up to 64 MiB Fail-Closed)
const loaded = session.loadFile(fs.readFileSync('report.xlsx'), 'xlsx');
if (!loaded.ok) {
  throw new Error('Failed to load workbook');
}

// Edit a cell, recalculate across 508 formulas, render RGBA8, and export
session.dispatchAction({ type: 'SetUserInput', sheet: 0, addr: 'B2', raw_input: '=SUM(B3:B12)' });
session.recalculate();

const page = session.renderPageRgba(0, 0, 96, { copy: true });
const pdf = session.exportPdf();
fs.writeFileSync('report.pdf', pdf.binary);

session.destroy();
```

## Sub-path exports

- `@aquilaxk/xlsx6-wasm`: `loadXlsx6Wasm`, `Xlsx6WasmEngine`, `Xlsx6Session`, embed protocol, host font bridge, and WebGPU renderer.
- `@aquilaxk/xlsx6-wasm/embed/protocol`: `createXlsx6EmbedBridge`, `isUsableParentOrigin`, `XLSX6_CONNECT_TYPE`.
- `@aquilaxk/xlsx6-wasm/embed/host-fonts`: `createShellFontBridge`, `syncHostFontsToWasm`, `HostFontsBridge` (`host-fonts-v1`).
- `@aquilaxk/xlsx6-wasm/adapters/react`: `createXlsx6ReactAdapter`, `paintRgbaToCanvas` (zero-copy `ImageData`).
- `@aquilaxk/xlsx6-wasm/adapters/vue`: `createXlsx6VueAdapter` (single `onMounted` lifecycle, clean unmount destroy).
- `@aquilaxk/xlsx6-wasm/adapters/web-component`: `Xlsx6StudioElement` (`<xlsx6-studio>`).
- `@aquilaxk/xlsx6-wasm/adapters/webgpu`: `createPageRenderer`, `WebGpuPageRenderer` (256-byte row alignment with Canvas2D fallback).
- `@aquilaxk/xlsx6-wasm/wasm`: standalone `xlsx6_wasm.wasm` binary.
- `@aquilaxk/xlsx6-wasm/provenance`: Fail-Closed SHA-256 `PROVENANCE.json` manifest.

## Host embed RPC & font bridge

Attach a session to a host office shell over a `MessagePort` handshake (`xlsx6-connect`) with strict parent-origin validation (`isUsableParentOrigin`) and `host-fonts-v1` font streaming (`enableHostFonts` / `hostFontsReply`):

```ts
import {
  createXlsx6EmbedBridge,
  isUsableParentOrigin,
  loadXlsx6Wasm,
} from '@aquilaxk/xlsx6-wasm';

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
npm run verify:provenance      # Verify SHA-256 manifest, 0 host path leaks, 0 imports, 22 exports
npm test                       # WASM multi-session, 19/19 embed RPCs, adapters, 100% 0-LSB native==WASM parity
npm run pack:check             # Dry-run npm tarball contents
node ./dev-server.mjs --check  # CSP + COOP/COEP dev-server self-check
```

## License

Dual-licensed under `MIT OR Apache-2.0`. See [LICENSE](LICENSE).
