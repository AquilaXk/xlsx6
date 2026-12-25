#![forbid(unsafe_code)]

//! Clean-room pure-Rust baseline (`SOF0`) and progressive (`SOF2`) JPEG decoder
//! for worksheet background `<picture>` and embedded drawing media rendering.
//!
//! Enforces strict Fail-Closed bounds (`MAX_JPEG_DIM`, `MAX_JPEG_PIXELS`, `MAX_JPEG_SCANS`)
//! with zero external dependencies and `#![forbid(unsafe_code)]`.

const MAX_JPEG_DIM: usize = 8_192;
const MAX_JPEG_PIXELS: usize = 32_000_000;
const MAX_JPEG_SCANS: usize = 64;

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// Decoded JPEG image with RGBA8 pixels and optional JFIF physical density metadata.
#[derive(Debug, Clone)]
pub struct DecodedJpeg {
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Row-major `width * height * 4` RGBA8 pixel buffer.
    pub rgba: Vec<u8>,
    /// JFIF density units (`0` = aspect ratio only, `1` = dots per inch, `2` = dots per cm).
    pub density_units: u8,
    /// JFIF horizontal density value.
    pub x_density: u16,
    /// JFIF vertical density value.
    pub y_density: u16,
}

#[derive(Clone, Default)]
struct HuffTable {
    valid: bool,
    min_code: [i32; 17],
    max_code: [i32; 17],
    val_ptr: [usize; 17],
    values: Vec<u8>,
}

impl HuffTable {
    fn from_dht(counts: &[u8; 16], vals: &[u8]) -> Option<Self> {
        let total: usize = counts.iter().map(|&c| c as usize).sum();
        if total > vals.len() || total > 256 {
            return None;
        }
        let mut t = Self {
            valid: true,
            min_code: [0; 17],
            max_code: [-1; 17],
            val_ptr: [0; 17],
            values: vals[..total].to_vec(),
        };
        let mut code: i32 = 0;
        let mut idx: usize = 0;
        for bits in 1..=16usize {
            let cnt = counts[bits - 1] as usize;
            if cnt > 0 {
                t.val_ptr[bits] = idx;
                t.min_code[bits] = code;
                t.max_code[bits] = code + (cnt as i32) - 1;
                code += cnt as i32;
                idx += cnt;
            } else {
                t.max_code[bits] = -1;
            }
            code <<= 1;
        }
        Some(t)
    }
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_buf: u64,
    bit_cnt: u32,
    hit_marker: Option<u8>,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8], pos: usize) -> Self {
        Self {
            data,
            pos,
            bit_buf: 0,
            bit_cnt: 0,
            hit_marker: None,
        }
    }

    #[inline]
    fn refill(&mut self) {
        while self.bit_cnt <= 56 {
            if self.pos >= self.data.len() || self.hit_marker.is_some() {
                break;
            }
            let b = self.data[self.pos];
            self.pos += 1;
            if b == 0xFF {
                while self.pos < self.data.len() && self.data[self.pos] == 0xFF {
                    self.pos += 1;
                }
                if self.pos >= self.data.len() {
                    self.hit_marker = Some(0xD9);
                    break;
                }
                let next = self.data[self.pos];
                if next == 0x00 {
                    self.pos += 1;
                    self.bit_buf = (self.bit_buf << 8) | 0xFF;
                    self.bit_cnt += 8;
                } else {
                    // Rewind before marker byte so caller sees marker
                    self.pos -= 2;
                    self.hit_marker = Some(next);
                    break;
                }
            } else {
                self.bit_buf = (self.bit_buf << 8) | (b as u64);
                self.bit_cnt += 8;
            }
        }
    }

    #[inline]
    fn read_bit(&mut self) -> Option<u32> {
        if self.bit_cnt == 0 {
            self.refill();
            if self.bit_cnt == 0 {
                return Some(0);
            }
        }
        self.bit_cnt -= 1;
        Some(((self.bit_buf >> self.bit_cnt) & 1) as u32)
    }

    #[inline]
    fn read_bits(&mut self, n: u32) -> Option<u32> {
        if n == 0 {
            return Some(0);
        }
        if self.bit_cnt < n {
            self.refill();
        }
        if self.bit_cnt >= n {
            self.bit_cnt -= n;
            let mask = (1u64 << n) - 1;
            Some(((self.bit_buf >> self.bit_cnt) & mask) as u32)
        } else {
            let avail = self.bit_cnt;
            let hi = if avail > 0 {
                let mask = (1u64 << avail) - 1;
                self.bit_cnt = 0;
                ((self.bit_buf & mask) as u32) << (n - avail)
            } else {
                0
            };
            Some(hi)
        }
    }

    #[inline]
    fn decode_huff(&mut self, table: &HuffTable) -> Option<u8> {
        if !table.valid {
            return None;
        }
        let mut code: i32 = 0;
        for bits in 1..=16usize {
            let bit = self.read_bit()? as i32;
            code = (code << 1) | bit;
            if code <= table.max_code[bits] {
                let idx = table.val_ptr[bits] + (code - table.min_code[bits]) as usize;
                return table.values.get(idx).copied();
            }
        }
        None
    }

    fn consume_restart_marker(&mut self) {
        self.bit_buf = 0;
        self.bit_cnt = 0;
        self.hit_marker = None;
        while self.pos + 1 < self.data.len() {
            if self.data[self.pos] == 0xFF {
                let m = self.data[self.pos + 1];
                if (0xD0..=0xD7).contains(&m) {
                    self.pos += 2;
                    return;
                }
                if m == 0xFF {
                    self.pos += 1;
                    continue;
                }
                return;
            }
            self.pos += 1;
        }
    }

    fn finish_position(&mut self) -> usize {
        // Skip to next 0xFF marker (non-0x00)
        if let Some(_m) = self.hit_marker {
            return self.pos;
        }
        while self.pos + 1 < self.data.len() {
            if self.data[self.pos] == 0xFF {
                let next = self.data[self.pos + 1];
                if next != 0x00 && next != 0xFF {
                    return self.pos;
                }
                self.pos += 2;
            } else {
                self.pos += 1;
            }
        }
        self.data.len()
    }
}

#[inline]
fn extend_sign(v: u32, nbits: u32) -> i32 {
    if nbits == 0 {
        return 0;
    }
    let half = 1u32 << (nbits - 1);
    if v < half {
        (v as i32) - ((1i32 << nbits) - 1)
    } else {
        v as i32
    }
}

#[derive(Clone, Copy)]
struct ComponentInfo {
    id: u8,
    h_samp: usize,
    v_samp: usize,
    q_idx: usize,
    blocks_w: usize,
    blocks_h: usize,
}

#[derive(Clone, Copy)]
struct ScanComponent {
    comp_idx: usize,
    dc_table: usize,
    ac_table: usize,
}

/// Decodes a baseline (`SOF0`) or progressive (`SOF2`) JPEG byte stream to RGBA8.
/// Returns `None` Fail-Closed on invalid markers, unsupported SOF types, or exceeded safety limits.
pub fn decode_jpeg_to_rgba(bytes: &[u8]) -> Option<DecodedJpeg> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }

    let mut quant_tables: [[i32; 64]; 4] = [[16; 64]; 4];
    let mut dc_tables: [HuffTable; 4] = Default::default();
    let mut ac_tables: [HuffTable; 4] = Default::default();
    let mut restart_interval: usize = 0;

    let mut density_units: u8 = 0;
    let mut x_density: u16 = 1;
    let mut y_density: u16 = 1;

    let mut width: usize = 0;
    let mut height: usize = 0;
    let mut is_progressive = false;
    let mut components: Vec<ComponentInfo> = Vec::new();
    let mut max_h: usize = 1;
    let mut max_v: usize = 1;
    let mut mcu_cols: usize = 0;
    let mut mcu_rows: usize = 0;
    let mut coeff_planes: Vec<Vec<[i32; 64]>> = Vec::new();

    let mut pos = 2usize;
    let mut scans_seen = 0usize;

    while pos + 1 < bytes.len() {
        while pos < bytes.len() && bytes[pos] != 0xFF {
            pos += 1;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let marker = bytes[pos];
        pos += 1;

        if marker == 0xD9 {
            break;
        }
        if marker == 0x01 || (0xD0..=0xD7).contains(&marker) || marker == 0xD8 {
            continue;
        }
        if pos + 2 > bytes.len() {
            return None;
        }
        let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            return None;
        }
        let seg = &bytes[pos + 2..pos + seg_len];
        pos += seg_len;

        match marker {
            0xE0 => {
                // JFIF APP0
                if seg.len() >= 12 && &seg[..5] == b"JFIF\0" {
                    density_units = seg[7];
                    x_density = u16::from_be_bytes([seg[8], seg[9]]);
                    y_density = u16::from_be_bytes([seg[10], seg[11]]);
                }
            }
            0xDB => {
                // DQT
                let mut off = 0usize;
                while off < seg.len() {
                    let pq_tq = seg[off];
                    off += 1;
                    let prec = (pq_tq >> 4) & 0x0F;
                    let tid = (pq_tq & 0x0F) as usize;
                    if tid >= 4 {
                        return None;
                    }
                    if prec == 0 {
                        if off + 64 > seg.len() {
                            return None;
                        }
                        for k in 0..64 {
                            quant_tables[tid][ZIGZAG[k]] = seg[off + k] as i32;
                        }
                        off += 64;
                    } else if prec == 1 {
                        if off + 128 > seg.len() {
                            return None;
                        }
                        for k in 0..64 {
                            let v = u16::from_be_bytes([seg[off + k * 2], seg[off + k * 2 + 1]]);
                            quant_tables[tid][ZIGZAG[k]] = v as i32;
                        }
                        off += 128;
                    } else {
                        return None;
                    }
                }
            }
            0xC4 => {
                // DHT
                let mut off = 0usize;
                while off < seg.len() {
                    if off + 17 > seg.len() {
                        return None;
                    }
                    let tc_th = seg[off];
                    off += 1;
                    let tc = (tc_th >> 4) & 0x0F;
                    let th = (tc_th & 0x0F) as usize;
                    if th >= 4 || tc > 1 {
                        return None;
                    }
                    let mut counts = [0u8; 16];
                    counts.copy_from_slice(&seg[off..off + 16]);
                    off += 16;
                    let total: usize = counts.iter().map(|&c| c as usize).sum();
                    if off + total > seg.len() {
                        return None;
                    }
                    let table = HuffTable::from_dht(&counts, &seg[off..off + total])?;
                    off += total;
                    if tc == 0 {
                        dc_tables[th] = table;
                    } else {
                        ac_tables[th] = table;
                    }
                }
            }
            0xDD => {
                // DRI
                if seg.len() >= 2 {
                    restart_interval = u16::from_be_bytes([seg[0], seg[1]]) as usize;
                }
            }
            0xC0 | 0xC2 => {
                // SOF0 (Baseline) / SOF2 (Progressive)
                if seg.len() < 6 {
                    return None;
                }
                let precision = seg[0];
                if precision != 8 {
                    return None;
                }
                is_progressive = marker == 0xC2;
                height = u16::from_be_bytes([seg[1], seg[2]]) as usize;
                width = u16::from_be_bytes([seg[3], seg[4]]) as usize;
                let ncomp = seg[5] as usize;
                if width == 0
                    || height == 0
                    || width > MAX_JPEG_DIM
                    || height > MAX_JPEG_DIM
                    || width.saturating_mul(height) > MAX_JPEG_PIXELS
                    || !(ncomp == 1 || ncomp == 3)
                    || seg.len() < 6 + ncomp * 3
                {
                    return None;
                }
                components.clear();
                max_h = 1;
                max_v = 1;
                for i in 0..ncomp {
                    let id = seg[6 + i * 3];
                    let hv = seg[6 + i * 3 + 1];
                    let h = ((hv >> 4) & 0x0F) as usize;
                    let v = (hv & 0x0F) as usize;
                    let q_idx = seg[6 + i * 3 + 2] as usize;
                    if h == 0 || v == 0 || h > 4 || v > 4 || q_idx >= 4 {
                        return None;
                    }
                    max_h = max_h.max(h);
                    max_v = max_v.max(v);
                    components.push(ComponentInfo {
                        id,
                        h_samp: h,
                        v_samp: v,
                        q_idx,
                        blocks_w: 0,
                        blocks_h: 0,
                    });
                }
                let mcu_w = max_h * 8;
                let mcu_h = max_v * 8;
                mcu_cols = width.div_ceil(mcu_w);
                mcu_rows = height.div_ceil(mcu_h);
                coeff_planes.clear();
                for c in &mut components {
                    c.blocks_w = mcu_cols * c.h_samp;
                    c.blocks_h = mcu_rows * c.v_samp;
                    let total_blocks = c.blocks_w.checked_mul(c.blocks_h)?;
                    if total_blocks > 500_000 {
                        return None;
                    }
                    coeff_planes.push(vec![[0i32; 64]; total_blocks]);
                }
            }
            0xDA => {
                // SOS
                scans_seen += 1;
                if scans_seen > MAX_JPEG_SCANS || components.is_empty() || seg.is_empty() {
                    return None;
                }
                let ns = seg[0] as usize;
                if ns == 0 || ns > components.len() || seg.len() < 1 + ns * 2 + 3 {
                    return None;
                }
                let mut scan_comps = Vec::with_capacity(ns);
                for i in 0..ns {
                    let cid = seg[1 + i * 2];
                    let td_ta = seg[1 + i * 2 + 1];
                    let dc_t = ((td_ta >> 4) & 0x0F) as usize;
                    let ac_t = (td_ta & 0x0F) as usize;
                    if dc_t >= 4 || ac_t >= 4 {
                        return None;
                    }
                    let c_idx = components.iter().position(|c| c.id == cid)?;
                    scan_comps.push(ScanComponent {
                        comp_idx: c_idx,
                        dc_table: dc_t,
                        ac_table: ac_t,
                    });
                }
                let ss = seg[1 + ns * 2] as usize;
                let se = seg[1 + ns * 2 + 1] as usize;
                let ah_al = seg[1 + ns * 2 + 2];
                let ah = (ah_al >> 4) & 0x0F;
                let al = ah_al & 0x0F;
                if ss > se || se >= 64 {
                    return None;
                }

                let mut br = BitReader::new(bytes, pos);
                if !is_progressive {
                    decode_baseline_scan(
                        &mut br,
                        &components,
                        &scan_comps,
                        &dc_tables,
                        &ac_tables,
                        (mcu_cols, mcu_rows, restart_interval),
                        &mut coeff_planes,
                    )?;
                } else {
                    decode_progressive_scan(
                        &mut br,
                        &components,
                        &scan_comps,
                        &dc_tables,
                        &ac_tables,
                        ProgressiveScanSpec {
                            ss,
                            se,
                            ah,
                            al,
                            width,
                            height,
                            mcu_cols,
                            mcu_rows,
                            max_h,
                            max_v,
                            restart_interval,
                        },
                        &mut coeff_planes,
                    )?;
                }
                pos = br.finish_position();
            }
            _ => {}
        }
    }

    if width == 0 || height == 0 || coeff_planes.is_empty() || scans_seen == 0 {
        return None;
    }

    // Dequantize & IDCT each component into an 8-bit sample plane
    let mut planes: Vec<(usize, usize, Vec<u8>)> = Vec::with_capacity(components.len());
    for (ci, comp) in components.iter().enumerate() {
        let pw = comp.blocks_w * 8;
        let ph = comp.blocks_h * 8;
        let mut plane = vec![0u8; pw * ph];
        let qt = &quant_tables[comp.q_idx];
        for by in 0..comp.blocks_h {
            for bx in 0..comp.blocks_w {
                let raw = &coeff_planes[ci][by * comp.blocks_w + bx];
                let mut deq = [0i32; 64];
                for k in 0..64 {
                    let zz = ZIGZAG[k];
                    deq[zz] = raw[k].saturating_mul(qt[zz]);
                }
                let pix = idct_8x8(&deq);
                for dy in 0..8 {
                    let row_off = (by * 8 + dy) * pw + bx * 8;
                    plane[row_off..row_off + 8].copy_from_slice(&pix[dy * 8..dy * 8 + 8]);
                }
            }
        }
        planes.push((pw, ph, plane));
    }

    let mut rgba = vec![255u8; width * height * 4];
    if components.len() == 1 {
        let (pw, _, ref y_plane) = planes[0];
        for y in 0..height {
            let srow = y * pw;
            let drow = y * width * 4;
            for x in 0..width {
                let g = y_plane[srow + x];
                let di = drow + x * 4;
                rgba[di] = g;
                rgba[di + 1] = g;
                rgba[di + 2] = g;
                rgba[di + 3] = 255;
            }
        }
    } else {
        let (yw, _, ref y_plane) = planes[0];
        let (cbw, _, ref cb_plane) = planes[1];
        let (crw, _, ref cr_plane) = planes[2];
        let c0 = components[0];
        let c1 = components[1];
        let c2 = components[2];
        for y in 0..height {
            let yy = (y * c0.v_samp) / max_v;
            let cby = (y * c1.v_samp) / max_v;
            let cry = (y * c2.v_samp) / max_v;
            let drow = y * width * 4;
            for x in 0..width {
                let yx = (x * c0.h_samp) / max_h;
                let cbx = (x * c1.h_samp) / max_h;
                let crx = (x * c2.h_samp) / max_h;

                let yv = y_plane[yy * yw + yx] as f32;
                let cb = cb_plane[cby * cbw + cbx] as f32 - 128.0;
                let cr = cr_plane[cry * crw + crx] as f32 - 128.0;

                let r = (yv + 1.402 * cr).round().clamp(0.0, 255.0) as u8;
                let g = (yv - 0.344136 * cb - 0.714136 * cr)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                let b = (yv + 1.772 * cb).round().clamp(0.0, 255.0) as u8;

                let di = drow + x * 4;
                rgba[di] = r;
                rgba[di + 1] = g;
                rgba[di + 2] = b;
                rgba[di + 3] = 255;
            }
        }
    }

    Some(DecodedJpeg {
        width: width as u32,
        height: height as u32,
        rgba,
        density_units,
        x_density,
        y_density,
    })
}

fn decode_baseline_scan(
    br: &mut BitReader<'_>,
    components: &[ComponentInfo],
    scan_comps: &[ScanComponent],
    dc_tables: &[HuffTable; 4],
    ac_tables: &[HuffTable; 4],
    grid: (usize, usize, usize),
    coeff_planes: &mut [Vec<[i32; 64]>],
) -> Option<()> {
    let (mcu_cols, mcu_rows, restart_interval) = grid;
    let mut dc_pred = vec![0i32; components.len()];
    let mut mcu_done = 0usize;

    for my in 0..mcu_rows {
        for mx in 0..mcu_cols {
            if restart_interval > 0 && mcu_done > 0 && mcu_done % restart_interval == 0 {
                br.consume_restart_marker();
                dc_pred.fill(0);
            }
            for sc in scan_comps {
                let comp = components[sc.comp_idx];
                let dc_t = &dc_tables[sc.dc_table];
                let ac_t = &ac_tables[sc.ac_table];
                let hv_cnt_v = if scan_comps.len() == 1 {
                    1
                } else {
                    comp.v_samp
                };
                let hv_cnt_h = if scan_comps.len() == 1 {
                    1
                } else {
                    comp.h_samp
                };
                for vy in 0..hv_cnt_v {
                    for hx in 0..hv_cnt_h {
                        let bx = mx * hv_cnt_h + hx;
                        let by = my * hv_cnt_v + vy;
                        let block = &mut coeff_planes[sc.comp_idx][by * comp.blocks_w + bx];
                        let s = br.decode_huff(dc_t)? as u32;
                        let diff = if s == 0 {
                            0
                        } else {
                            extend_sign(br.read_bits(s)?, s)
                        };
                        dc_pred[sc.comp_idx] = dc_pred[sc.comp_idx].wrapping_add(diff);
                        block[0] = dc_pred[sc.comp_idx];

                        let mut k = 1usize;
                        while k < 64 {
                            let rs = br.decode_huff(ac_t)?;
                            if rs == 0 {
                                break;
                            }
                            let run = (rs >> 4) as usize;
                            let size = (rs & 0x0F) as u32;
                            if size == 0 {
                                if run == 15 {
                                    k += 16;
                                    continue;
                                }
                                break;
                            }
                            k += run;
                            if k >= 64 {
                                break;
                            }
                            block[k] = extend_sign(br.read_bits(size)?, size);
                            k += 1;
                        }
                    }
                }
            }
            mcu_done += 1;
        }
    }
    Some(())
}

struct ProgressiveScanSpec {
    ss: usize,
    se: usize,
    ah: u8,
    al: u8,
    width: usize,
    height: usize,
    mcu_cols: usize,
    mcu_rows: usize,
    max_h: usize,
    max_v: usize,
    restart_interval: usize,
}

fn decode_progressive_scan(
    br: &mut BitReader<'_>,
    components: &[ComponentInfo],
    scan_comps: &[ScanComponent],
    dc_tables: &[HuffTable; 4],
    ac_tables: &[HuffTable; 4],
    spec: ProgressiveScanSpec,
    coeff_planes: &mut [Vec<[i32; 64]>],
) -> Option<()> {
    let mut dc_pred = vec![0i32; components.len()];
    let mut eob_run: usize = 0;

    if scan_comps.len() == 1 && spec.ss > 0 {
        // Non-interleaved AC scan
        let sc = scan_comps[0];
        let comp = components[sc.comp_idx];
        let ac_t = &ac_tables[sc.ac_table];
        let active_w = ((spec.width * comp.h_samp).div_ceil(spec.max_h))
            .div_ceil(8)
            .min(comp.blocks_w);
        let active_h = ((spec.height * comp.v_samp).div_ceil(spec.max_v))
            .div_ceil(8)
            .min(comp.blocks_h);
        let mut blk_done = 0usize;
        for by in 0..active_h {
            for bx in 0..active_w {
                if spec.restart_interval > 0
                    && blk_done > 0
                    && blk_done % spec.restart_interval == 0
                {
                    br.consume_restart_marker();
                    eob_run = 0;
                }
                let block = &mut coeff_planes[sc.comp_idx][by * comp.blocks_w + bx];
                if spec.ah == 0 {
                    decode_ac_first(br, ac_t, spec.ss, spec.se, spec.al, &mut eob_run, block)?;
                } else {
                    decode_ac_refine(br, ac_t, spec.ss, spec.se, spec.al, &mut eob_run, block)?;
                }
                blk_done += 1;
            }
        }
        return Some(());
    }

    // DC scan (interleaved or single-component)
    if scan_comps.len() == 1 {
        let sc = scan_comps[0];
        let comp = components[sc.comp_idx];
        let dc_t = &dc_tables[sc.dc_table];
        let active_w = ((spec.width * comp.h_samp).div_ceil(spec.max_h))
            .div_ceil(8)
            .min(comp.blocks_w);
        let active_h = ((spec.height * comp.v_samp).div_ceil(spec.max_v))
            .div_ceil(8)
            .min(comp.blocks_h);
        let mut blk_done = 0usize;
        for by in 0..active_h {
            for bx in 0..active_w {
                if spec.restart_interval > 0
                    && blk_done > 0
                    && blk_done % spec.restart_interval == 0
                {
                    br.consume_restart_marker();
                    dc_pred.fill(0);
                }
                let block = &mut coeff_planes[sc.comp_idx][by * comp.blocks_w + bx];
                if spec.ah == 0 {
                    let s = br.decode_huff(dc_t)? as u32;
                    let diff = if s == 0 {
                        0
                    } else {
                        extend_sign(br.read_bits(s)?, s)
                    };
                    dc_pred[sc.comp_idx] = dc_pred[sc.comp_idx].wrapping_add(diff);
                    block[0] = dc_pred[sc.comp_idx] << spec.al;
                } else {
                    let bit = br.read_bit()? as i32;
                    block[0] |= bit << spec.al;
                }
                blk_done += 1;
            }
        }
        return Some(());
    }

    // Interleaved DC scan
    let mut mcu_done = 0usize;
    for my in 0..spec.mcu_rows {
        for mx in 0..spec.mcu_cols {
            if spec.restart_interval > 0 && mcu_done > 0 && mcu_done % spec.restart_interval == 0 {
                br.consume_restart_marker();
                dc_pred.fill(0);
            }
            for sc in scan_comps {
                let comp = components[sc.comp_idx];
                let dc_t = &dc_tables[sc.dc_table];
                for vy in 0..comp.v_samp {
                    for hx in 0..comp.h_samp {
                        let bx = mx * comp.h_samp + hx;
                        let by = my * comp.v_samp + vy;
                        let block = &mut coeff_planes[sc.comp_idx][by * comp.blocks_w + bx];
                        if spec.ah == 0 {
                            let s = br.decode_huff(dc_t)? as u32;
                            let diff = if s == 0 {
                                0
                            } else {
                                extend_sign(br.read_bits(s)?, s)
                            };
                            dc_pred[sc.comp_idx] = dc_pred[sc.comp_idx].wrapping_add(diff);
                            block[0] = dc_pred[sc.comp_idx] << spec.al;
                        } else {
                            let bit = br.read_bit()? as i32;
                            block[0] |= bit << spec.al;
                        }
                    }
                }
            }
            mcu_done += 1;
        }
    }
    Some(())
}

fn decode_ac_first(
    br: &mut BitReader<'_>,
    ac_t: &HuffTable,
    ss: usize,
    se: usize,
    al: u8,
    eob_run: &mut usize,
    block: &mut [i32; 64],
) -> Option<()> {
    if *eob_run > 0 {
        *eob_run -= 1;
        return Some(());
    }
    let mut k = ss;
    while k <= se {
        let rs = br.decode_huff(ac_t)?;
        let r = (rs >> 4) as usize;
        let s = (rs & 0x0F) as u32;
        if s == 0 {
            if r == 15 {
                k += 16;
            } else {
                let extra = if r > 0 {
                    br.read_bits(r as u32)? as usize
                } else {
                    0
                };
                *eob_run = ((1usize << r) + extra).saturating_sub(1);
                break;
            }
        } else {
            k += r;
            if k > se {
                break;
            }
            block[k] = extend_sign(br.read_bits(s)?, s) << al;
            k += 1;
        }
    }
    Some(())
}

fn decode_ac_refine(
    br: &mut BitReader<'_>,
    ac_t: &HuffTable,
    ss: usize,
    se: usize,
    al: u8,
    eob_run: &mut usize,
    block: &mut [i32; 64],
) -> Option<()> {
    let p1 = 1i32 << al;
    let m1 = -p1;
    let mut k = ss;

    if *eob_run == 0 {
        while k <= se {
            let rs = br.decode_huff(ac_t)?;
            let mut r = (rs >> 4) as usize;
            let s = (rs & 0x0F) as u32;
            let new_val = if s != 0 {
                let bit = br.read_bit()?;
                if bit != 0 {
                    p1
                } else {
                    m1
                }
            } else if r != 15 {
                let extra = if r > 0 {
                    br.read_bits(r as u32)? as usize
                } else {
                    0
                };
                *eob_run = (1usize << r) + extra;
                break;
            } else {
                0
            };

            while k <= se {
                if block[k] != 0 {
                    if br.read_bit()? != 0 && (block[k] & p1) == 0 {
                        if block[k] >= 0 {
                            block[k] += p1;
                        } else {
                            block[k] += m1;
                        }
                    }
                } else {
                    if r == 0 {
                        if new_val != 0 {
                            block[k] = new_val;
                        }
                        k += 1;
                        break;
                    }
                    r -= 1;
                }
                k += 1;
            }
        }
    }

    if *eob_run > 0 {
        while k <= se {
            if block[k] != 0 && br.read_bit()? != 0 && (block[k] & p1) == 0 {
                if block[k] >= 0 {
                    block[k] += p1;
                } else {
                    block[k] += m1;
                }
            }
            k += 1;
        }
        *eob_run -= 1;
    }
    Some(())
}

/// Separable 2D inverse DCT (IEEE 1180 / ITU-T T.81 reference cosine basis) for an 8x8 block.
fn idct_8x8(coeff: &[i32; 64]) -> [u8; 64] {
    use std::f64::consts::PI;
    // Precompute 1D cosine matrix (8x8)
    let mut cos_tbl = [[0.0f64; 8]; 8];
    for (u, row) in cos_tbl.iter_mut().enumerate() {
        let cu = if u == 0 {
            std::f64::consts::FRAC_1_SQRT_2
        } else {
            1.0
        };
        for (x, slot) in row.iter_mut().enumerate() {
            *slot = 0.5 * cu * (((2 * x + 1) * u) as f64 * PI / 16.0).cos();
        }
    }

    // 1D IDCT on rows
    let mut tmp = [0.0f64; 64];
    for y in 0..8 {
        for x in 0..8 {
            let mut sum = 0.0;
            for (u, c_row) in cos_tbl.iter().enumerate() {
                sum += (coeff[y * 8 + u] as f64) * c_row[x];
            }
            tmp[y * 8 + x] = sum;
        }
    }

    // 1D IDCT on columns + level shift +128
    let mut out = [0u8; 64];
    for y in 0..8 {
        for x in 0..8 {
            let mut sum = 0.0;
            for (v, c_row) in cos_tbl.iter().enumerate() {
                sum += tmp[v * 8 + x] * c_row[y];
            }
            out[y * 8 + x] = (sum + 128.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_or_truncated_jpeg_fail_closed() {
        assert!(decode_jpeg_to_rgba(b"").is_none());
        assert!(decode_jpeg_to_rgba(b"not a jpeg").is_none());
        assert!(decode_jpeg_to_rgba(&[0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x02]).is_none());
    }
}
