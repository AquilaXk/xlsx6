export declare const HOST_FONTS_PROTOCOL: 'host-fonts-v1';
export declare const SHELL_FONTS_REASON: 'shell_fonts';
export declare const FONT_REQUEST_TIMEOUT_MS: 20000;

export interface HostFontFaceMeta {
  id: string;
  family: string;
  weight?: number;
  style?: 'normal' | 'italic' | 'oblique';
  faceIndex?: number;
}

export interface HostFontSnapshot {
  revision: string;
  faces: readonly HostFontFaceMeta[];
}

export interface HostFontData {
  bytes: ArrayBuffer;
  faceIndex: number;
}

export type ShellFontsRequest =
  | {
      schemaVersion: 1;
      reason: 'shell_fonts';
      requestId: number;
      op: 'list';
    }
  | {
      schemaVersion: 1;
      reason: 'shell_fonts';
      requestId: number;
      op: 'read';
      face: string;
      revision: string;
    };

export type ShellFontsSink = (request: ShellFontsRequest) => void;

export interface HostFontProvider {
  getSnapshot(signal?: AbortSignal): Promise<HostFontSnapshot>;
  readFace(face: string, revision: string, signal?: AbortSignal): Promise<HostFontData>;
  subscribe(listener: () => void): () => void;
}

export interface ShellFontBridge {
  provider: HostFontProvider;
  relay: {
    add(sink: ShellFontsSink): () => void;
  };
  reply(params: unknown): { accepted: boolean };
  pendingCount(): number;
  dispose(): void;
}

export interface HostFontSyncResult {
  revision: string;
  registeredCount: number;
  families: string[];
}

export interface HostFontSyncOptions {
  registerBrowserFontFace?: boolean;
  filter?: (face: HostFontFaceMeta) => boolean;
  signal?: AbortSignal;
}

export interface HostFontDescriptor {
  face: string;
  family: string;
  bold?: boolean;
  italic?: boolean;
  faceIndex?: number;
  revision?: string;
}

export interface HostFontReadReply {
  requestId: string;
  ok: boolean;
  face?: string;
  family?: string;
  faceIndex?: number;
  revision?: string;
  buffer?: ArrayBuffer;
  error?: string;
}

export interface HostFontTargetSession {
  registerFontBytes(fontBytes: Uint8Array | ArrayBuffer, faceIndex?: number): number;
}

export declare function createShellFontBridge(timeoutMs?: number): ShellFontBridge;

export declare function syncHostFontsToWasm(
  target: HostFontTargetSession,
  provider: HostFontProvider,
  options?: HostFontSyncOptions
): Promise<HostFontSyncResult>;

export declare class HostFontsBridge {
  constructor(port: MessagePort);
  listFonts(timeoutMs?: number): Promise<HostFontDescriptor[]>;
  readFont(face: string, revision?: string, timeoutMs?: number): Promise<HostFontReadReply>;
  syncHostFontsToSession(
    session: HostFontTargetSession,
    preferredFaces?: readonly string[]
  ): Promise<{ registered: number; faces: string[] }>;
  dispose(): void;
}
