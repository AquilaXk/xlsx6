/**
 * WebGPU textured-quad renderer for `@aquilaxk/xlsx6-wasm` RGBA8 page framebuffers
 * with automatic fallback to zero-copy Canvas2D (`paintRgbaToCanvas`).
 */

import { paintRgbaToCanvas } from './react.js';

export const WEBGPU_ROW_ALIGNMENT = 256;

export const XLSX6_WEBGPU_WGSL = /* wgsl */ `
@group(0) @binding(0) var pageSampler: sampler;
@group(0) @binding(1) var pageTexture: texture_2d<f32>;

struct VertexOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOut {
  var positions = array<vec2<f32>, 6>(
    vec2<f32>(-1.0,  1.0),
    vec2<f32>( 1.0,  1.0),
    vec2<f32>(-1.0, -1.0),
    vec2<f32>(-1.0, -1.0),
    vec2<f32>( 1.0,  1.0),
    vec2<f32>( 1.0, -1.0),
  );
  var uvs = array<vec2<f32>, 6>(
    vec2<f32>(0.0, 0.0),
    vec2<f32>(1.0, 0.0),
    vec2<f32>(0.0, 1.0),
    vec2<f32>(0.0, 1.0),
    vec2<f32>(1.0, 0.0),
    vec2<f32>(1.0, 1.0),
  );
  var out: VertexOut;
  out.pos = vec4<f32>(positions[idx], 0.0, 1.0);
  out.uv = uvs[idx];
  return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
  return textureSample(pageTexture, pageSampler, in.uv);
}
`;

export function alignBytesPerRow(width) {
  const unpadded = width * 4;
  return Math.ceil(unpadded / WEBGPU_ROW_ALIGNMENT) * WEBGPU_ROW_ALIGNMENT;
}

/**
 * Hardware-accelerated WebGPU renderer that uploads RGBA8 page bitmaps into an `rgba8unorm`
 * GPU texture (with 256-byte row alignment) and draws a full-screen textured quad.
 */
export class WebGpuPageRenderer {
  constructor(canvas, device, context, format) {
    this._canvas = canvas;
    this._device = device;
    this._context = context;
    this._format = format;
    this._disposed = false;
    this._texture = null;
    this._bindGroup = null;
    this._texWidth = 0;
    this._texHeight = 0;
    this._rowBuffer = null;

    const module = device.createShaderModule({ code: XLSX6_WEBGPU_WGSL });
    this._sampler = device.createSampler({
      magFilter: 'linear',
      minFilter: 'linear',
      addressModeU: 'clamp-to-edge',
      addressModeV: 'clamp-to-edge',
    });
    this._pipeline = device.createRenderPipeline({
      layout: 'auto',
      vertex: {
        module,
        entryPoint: 'vs_main',
      },
      fragment: {
        module,
        entryPoint: 'fs_main',
        targets: [{ format }],
      },
      primitive: {
        topology: 'triangle-list',
      },
    });
  }

  static async create(canvas) {
    const gpu = globalThis.navigator?.gpu;
    if (!canvas || !gpu || typeof gpu.requestAdapter !== 'function') {
      return null;
    }
    const adapter = await gpu.requestAdapter();
    if (!adapter || typeof adapter.requestDevice !== 'function') {
      return null;
    }
    const device = await adapter.requestDevice();
    if (!device) {
      return null;
    }
    const context = canvas.getContext?.('webgpu');
    if (!context || typeof context.configure !== 'function') {
      return null;
    }
    const format = typeof gpu.getPreferredCanvasFormat === 'function'
      ? gpu.getPreferredCanvasFormat()
      : 'bgra8unorm';
    context.configure({
      device,
      format,
      alphaMode: 'opaque',
    });
    return new WebGpuPageRenderer(canvas, device, context, format);
  }

  get backend() {
    return 'webgpu';
  }

  _ensureTexture(width, height) {
    if (this._texture && this._texWidth === width && this._texHeight === height) {
      return;
    }
    this._texture?.destroy?.();
    const textureUsageBinding = globalThis.GPUTextureUsage?.TEXTURE_BINDING ?? 0x04;
    const textureUsageCopyDst = globalThis.GPUTextureUsage?.COPY_DST ?? 0x02;
    this._texture = this._device.createTexture({
      size: [width, height, 1],
      format: 'rgba8unorm',
      usage: textureUsageBinding | textureUsageCopyDst,
    });
    this._texWidth = width;
    this._texHeight = height;
    this._bindGroup = this._device.createBindGroup({
      layout: this._pipeline.getBindGroupLayout(0),
      entries: [
        { binding: 0, resource: this._sampler },
        { binding: 1, resource: this._texture.createView() },
      ],
    });
  }

  renderRgba(rgba, width, height) {
    if (this._disposed || !this._canvas || width <= 0 || height <= 0 || rgba.byteLength !== width * height * 4) {
      return false;
    }
    if (this._canvas.width !== width) this._canvas.width = width;
    if (this._canvas.height !== height) this._canvas.height = height;

    this._ensureTexture(width, height);

    const srcBytes = new Uint8Array(rgba.buffer, rgba.byteOffset, rgba.byteLength);
    const unpaddedBytesPerRow = width * 4;
    const alignedBytesPerRow = alignBytesPerRow(width);

    let uploadBytes = srcBytes;
    if (alignedBytesPerRow !== unpaddedBytesPerRow) {
      const needed = alignedBytesPerRow * height;
      if (!this._rowBuffer || this._rowBuffer.byteLength < needed) {
        this._rowBuffer = new Uint8Array(needed);
      }
      for (let y = 0; y < height; y += 1) {
        const srcStart = y * unpaddedBytesPerRow;
        this._rowBuffer.set(
          srcBytes.subarray(srcStart, srcStart + unpaddedBytesPerRow),
          y * alignedBytesPerRow
        );
      }
      uploadBytes = this._rowBuffer.subarray(0, needed);
    }

    this._device.queue.writeTexture(
      { texture: this._texture },
      uploadBytes,
      {
        offset: 0,
        bytesPerRow: alignedBytesPerRow,
        rowsPerImage: height,
      },
      { width, height, depthOrArrayLayers: 1 }
    );

    const encoder = this._device.createCommandEncoder();
    const view = this._context.getCurrentTexture().createView();
    const pass = encoder.beginRenderPass({
      colorAttachments: [
        {
          view,
          clearValue: { r: 1, g: 1, b: 1, a: 1 },
          loadOp: 'clear',
          storeOp: 'store',
        },
      ],
    });
    pass.setPipeline(this._pipeline);
    pass.setBindGroup(0, this._bindGroup);
    pass.draw(6);
    pass.end();
    this._device.queue.submit([encoder.finish()]);
    return true;
  }

  dispose() {
    if (this._disposed) return;
    this._disposed = true;
    this._texture?.destroy?.();
    this._texture = null;
    this._bindGroup = null;
    this._rowBuffer = null;
    this._context?.unconfigure?.();
  }
}

/**
 * Creates a page renderer backed by WebGPU when `preferWebGpu` is enabled and `navigator.gpu`
 * is available, falling back automatically to zero-copy Canvas2D (`paintRgbaToCanvas`).
 */
export async function createPageRenderer(canvas, options = {}) {
  const preferWebGpu = options.preferWebGpu !== false;
  if (preferWebGpu) {
    try {
      const gpuRenderer = await WebGpuPageRenderer.create(canvas);
      if (gpuRenderer) {
        return gpuRenderer;
      }
    } catch {
      // Automatic fallback to Canvas2D when WebGPU initialization is unavailable or fails.
    }
  }
  return {
    backend: 'canvas2d',
    renderRgba(rgba, width, height) {
      return paintRgbaToCanvas(canvas, rgba, width, height);
    },
    dispose() {},
  };
}
