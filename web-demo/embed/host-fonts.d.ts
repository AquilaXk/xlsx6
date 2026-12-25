export declare const HOST_FONTS_PROTOCOL: 'host-fonts-v1';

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
