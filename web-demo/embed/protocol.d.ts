import type { HostFontSyncResult, ShellFontBridge, ShellFontsRequest } from './host-fonts.js';

export declare const XLSX6_EMBED_PROTOCOL_VERSION: 1;
export declare const XLSX6_CONNECT_TYPE: 'xlsx6-connect';
export declare const XLSX6_MAX_EMBED_FILE_BYTES: 67108864;
export declare const XLSX6_EMBED_CAPABILITIES: readonly [
  'transferable-array-buffer',
  'host-fonts-v1',
  'document-change-events-v1',
  'zero-copy-rgba8',
  'print-pages-v1',
  'copilot-v1',
];

export declare function isUsableParentOrigin(origin: unknown): boolean;

export interface Xlsx6ConnectMessage {
  type: 'xlsx6-connect';
  version: 1;
  sessionId: string;
  capabilities?: readonly string[];
}

export interface Xlsx6RpcRequest {
  type: 'xlsx6-request';
  requestId: string;
  method: string;
  params?: Record<string, unknown>;
}

export interface Xlsx6RpcResponse {
  type: 'xlsx6-response';
  requestId: string;
  ok: boolean;
  result?: unknown;
  error?: { code: string; message: string };
}

export interface Xlsx6EmbedEvent {
  type: 'xlsx6-event';
  event: 'ready' | 'document-change-events-v1' | 'shell_shortcut' | 'shell_command' | 'shell_fonts';
  payload: Record<string, unknown> | ShellFontsRequest;
}

export interface Xlsx6ChromeState {
  showToolbar: boolean;
  showFormulaBar: boolean;
  showStatusBar: boolean;
  showSheetTabs: boolean;
  readOnly: boolean;
}

export interface Xlsx6ShellContext {
  locale?: string;
  theme?: 'light' | 'dark' | 'system';
  fileName?: string;
  readOnly?: boolean;
  platform?: string;
}

export interface Xlsx6ShellShortcutPayload {
  reason: 'shell_shortcut';
  sessionId: string;
  key: string;
  shortcut: string;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
}

export interface Xlsx6ShellCommandPayload {
  reason: 'shell_command';
  sessionId: string;
  command: string;
  args?: Record<string, unknown>;
}

export interface Xlsx6EmbedHooks {
  onChromeChange?: (chrome: Xlsx6ChromeState) => void;
  onShellContextChange?: (context: Xlsx6ShellContext) => void;
  onDragOverChange?: (active: boolean) => void;
  onDocumentMutated?: (docState: Record<string, unknown>) => void;
  onShellShortcut?: (shortcut: Xlsx6ShellShortcutPayload) => void;
  onShellCommand?: (command: Xlsx6ShellCommandPayload) => void;
  onHostFontsSynced?: (result: HostFontSyncResult) => void;
  fontTimeoutMs?: number;
}

export interface Xlsx6EmbedBridgeHandle {
  readonly fontBridge: ShellFontBridge;
  sendShellShortcut(shortcut: string, meta?: Record<string, unknown>): void;
  sendShellCommand(command: string, args?: Record<string, unknown>): void;
  emitDocumentChange(reason: string): void;
  dispose(): void;
}

export declare function createXlsx6EmbedBridge(
  port: MessagePort,
  session: any,
  sessionId: string,
  hooks?: Xlsx6EmbedHooks
): Xlsx6EmbedBridgeHandle;
