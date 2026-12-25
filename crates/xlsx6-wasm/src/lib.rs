#![cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))]
#![cfg_attr(target_arch = "wasm32", deny(unsafe_op_in_unsafe_fn))]

//! Pure-Rust WebAssembly `cdylib` + `rlib` runtime for `xlsx6`.
//!
//! Features:
//! - Zero unsafe blocks across the entire crate (`cfg_attr` strictly for `#[no_mangle]` C-ABI exports on `wasm32`)
//! - Dynamic linear-memory staging buffers up to 64 MiB Fail-Closed (no 1 MiB `.bss` limit, no silent truncation)
//! - Multi-session handle registry (`u32` handles `1, 2, 3, ...`) for concurrent workbook tabs
//! - Zero-copy RGBA8 TrueType framebuffer views (`xlsx6_resp_rgba_ptr/len/width/height`) backed by `xlsx6-render`
//! - `host-fonts-v1` TrueType font byte registration (`xlsx6_register_font_bytes`)

/// Built-in demo workbook presets for Wasm sessions.
pub mod presets;
/// Stateful interactive workbook session and JSON/binary RPC dispatcher.
pub mod session;

use std::collections::BTreeMap;
use std::sync::Mutex;

use xlsx6::{FontRegistry, RenderPageOptions, SheetId, TrueTypeFont, WorkbookRenderExt};

pub use session::{locale_to_code, parse_locale_code, WasmBridgeReply, WasmDemoSession};

/// Wire ABI version exported to JS/TS hosts.
pub const XLSX6_WASM_ABI_VERSION: u32 = 2;
/// Maximum Fail-Closed binary/JSON payload size (64 MiB — matches host office shell contract).
pub const XLSX6_MAX_FILE_BYTES: usize = 64 * 1024 * 1024;
/// Maximum Fail-Closed single font payload size (32 MiB).
pub const XLSX6_MAX_FONT_BYTES: usize = 32 * 1024 * 1024;

struct SessionSlot {
    session: WasmDemoSession,
    resp_ok: bool,
    resp_json: Vec<u8>,
    resp_bin: Vec<u8>,
    resp_rgba: Vec<u8>,
    resp_rgba_width: u32,
    resp_rgba_height: u32,
}

impl SessionSlot {
    fn new(session: WasmDemoSession) -> Self {
        Self {
            session,
            resp_ok: true,
            resp_json: Vec::new(),
            resp_bin: Vec::new(),
            resp_rgba: Vec::new(),
            resp_rgba_width: 0,
            resp_rgba_height: 0,
        }
    }

    fn store_reply(&mut self, reply: WasmBridgeReply) {
        self.resp_ok = reply.ok;
        self.resp_json = reply.json.into_bytes();
        self.resp_bin = reply.binary;
        self.resp_rgba = reply.rgba;
        self.resp_rgba_width = reply.rgba_width;
        self.resp_rgba_height = reply.rgba_height;
    }
}

struct WasmRuntimeState {
    next_id: u32,
    stage_json: Vec<u8>,
    stage_bin: Vec<u8>,
    stage_font: Vec<u8>,
    shared_fonts: Vec<(Vec<u8>, usize)>,
    sessions: BTreeMap<u32, SessionSlot>,
}

impl WasmRuntimeState {
    const fn new() -> Self {
        Self {
            next_id: 1,
            stage_json: Vec::new(),
            stage_bin: Vec::new(),
            stage_font: Vec::new(),
            shared_fonts: Vec::new(),
            sessions: BTreeMap::new(),
        }
    }

    fn alloc_session(&mut self, mut session: WasmDemoSession) -> u32 {
        for (bytes, face_idx) in &self.shared_fonts {
            if let Ok(ttf) = TrueTypeFont::from_bytes(bytes.clone(), *face_idx) {
                session.fonts.register_font(ttf);
            }
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.sessions.insert(id, SessionSlot::new(session));
        id
    }
}

static RUNTIME: Mutex<WasmRuntimeState> = Mutex::new(WasmRuntimeState::new());

fn with_runtime<R>(f: impl FnOnce(&mut WasmRuntimeState) -> R) -> R {
    let mut guard = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut guard)
}

/// Returns the ABI version (`2`).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_abi_version() -> u32 {
    XLSX6_WASM_ABI_VERSION
}

/// Returns the maximum supported Fail-Closed file size in bytes (`67_108_864` = 64 MiB).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_max_file_bytes() -> u32 {
    XLSX6_MAX_FILE_BYTES as u32
}

/// Reserves `len` bytes in the JSON staging buffer (up to 64 MiB) and returns its linear-memory pointer (`0` on rejection).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_stage_json_alloc(len: u32) -> u32 {
    let n = len as usize;
    if n > XLSX6_MAX_FILE_BYTES {
        return 0;
    }
    with_runtime(|rt| {
        rt.stage_json.resize(n, 0);
        if n == 0 {
            0
        } else {
            rt.stage_json.as_ptr() as usize as u32
        }
    })
}

/// Reserves `len` bytes in the binary staging buffer (up to 64 MiB) and returns its linear-memory pointer (`0` on rejection).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_stage_bin_alloc(len: u32) -> u32 {
    let n = len as usize;
    if n > XLSX6_MAX_FILE_BYTES {
        return 0;
    }
    with_runtime(|rt| {
        rt.stage_bin.resize(n, 0);
        if n == 0 {
            0
        } else {
            rt.stage_bin.as_ptr() as usize as u32
        }
    })
}

/// Reserves `len` bytes in the TrueType font staging buffer (up to 32 MiB) and returns its pointer (`0` on rejection).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_stage_font_alloc(len: u32) -> u32 {
    let n = len as usize;
    if n == 0 || n > XLSX6_MAX_FONT_BYTES {
        return 0;
    }
    with_runtime(|rt| {
        rt.stage_font.resize(n, 0);
        rt.stage_font.as_ptr() as usize as u32
    })
}

/// Creates a new interactive workbook session (default KPI dashboard preset) and returns its session handle (`>= 1`).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_session_create() -> u32 {
    with_runtime(|rt| rt.alloc_session(WasmDemoSession::default()))
}

/// Creates a new rich multi-sheet sample workbook session (formulas, styles, borders, chart,
/// conditional formatting) and returns its session handle (`>= 1`).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_session_create_sample() -> u32 {
    with_runtime(|rt| rt.alloc_session(WasmDemoSession::default()))
}

/// Creates a new blank workbook session (`Sheet1`) and returns its session handle (`>= 1`).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_session_create_blank() -> u32 {
    with_runtime(|rt| rt.alloc_session(WasmDemoSession::blank()))
}

/// Destroys a session and releases all dynamic memory associated with it (`1` = removed, `0` = unknown handle).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_session_destroy(session_id: u32) -> u32 {
    with_runtime(|rt| u32::from(rt.sessions.remove(&session_id).is_some()))
}

/// Registers staged TrueType/OpenType font bytes (`host-fonts-v1`) into `session_id` (or globally when `session_id == 0`).
/// Returns the resulting registered face count (`0` on invalid font bytes or unknown session).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_register_font_bytes(
    session_id: u32,
    byte_len: u32,
    face_index: u32,
) -> u32 {
    let n = byte_len as usize;
    if n == 0 || n > XLSX6_MAX_FONT_BYTES {
        return 0;
    }
    with_runtime(|rt| {
        if n > rt.stage_font.len() {
            return 0;
        }
        let bytes = rt.stage_font[..n].to_vec();
        let ttf = match TrueTypeFont::from_bytes(bytes.clone(), face_index as usize) {
            Ok(f) => f,
            Err(_) => return 0,
        };
        if session_id == 0 {
            rt.shared_fonts.push((bytes, face_index as usize));
            for slot in rt.sessions.values_mut() {
                slot.session.fonts.register_font(ttf.clone());
            }
            rt.shared_fonts.len() as u32
        } else if let Some(slot) = rt.sessions.get_mut(&session_id) {
            slot.session.fonts.register_font(ttf);
            slot.session.fonts.font_count() as u32
        } else {
            0
        }
    })
}

/// Returns the number of registered TrueType font faces in `session_id` (or shared global count when `session_id == 0`).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_font_count(session_id: u32) -> u32 {
    with_runtime(|rt| {
        if session_id == 0 {
            rt.shared_fonts.len() as u32
        } else {
            rt.sessions
                .get(&session_id)
                .map(|s| s.session.fonts.font_count() as u32)
                .unwrap_or(0)
        }
    })
}

/// Dispatches staged JSON + binary RPC input to `session_id`, populating dynamic zero-copy output buffers.
/// Returns `1` on ok, `0` on error.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_session_dispatch(session_id: u32, json_len: u32, bin_len: u32) -> u32 {
    let jn = json_len as usize;
    let bn = bin_len as usize;
    with_runtime(|rt| {
        if jn > rt.stage_json.len() || bn > rt.stage_bin.len() {
            return 0;
        }
        let req_str = if jn == 0 {
            "{\"cmd\":\"state\"}".to_owned()
        } else {
            match std::str::from_utf8(&rt.stage_json[..jn]) {
                Ok(s) => s.to_owned(),
                Err(_) => return 0,
            }
        };
        let bin_in = rt.stage_bin[..bn].to_vec();
        let Some(slot) = rt.sessions.get_mut(&session_id) else {
            return 0;
        };
        let reply = slot.session.execute_json_command(&req_str, &bin_in);
        let ok = reply.ok;
        slot.store_reply(reply);
        u32::from(ok)
    })
}

/// Directly renders print page `(sheet_idx, page_idx)` at `dpi = dpi_x100 / 100.0` via the exact
/// `xlsx6-render` TrueType pipeline, storing RGBA8 bytes in the session's zero-copy RGBA buffer.
/// Returns `1` on ok, `0` on error.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_render_page_rgba(
    session_id: u32,
    sheet_idx: u32,
    page_idx: u32,
    dpi_x100: u32,
) -> u32 {
    with_runtime(|rt| {
        let Some(slot) = rt.sessions.get_mut(&session_id) else {
            return 0;
        };
        let dpi = ((dpi_x100.max(100)) as f64) / 100.0;
        let opts = RenderPageOptions {
            dpi,
            ..RenderPageOptions::default()
        };
        let sid = SheetId(sheet_idx as u16);
        let res = match slot
            .session
            .engine
            .render_sheet_pages(sid, &mut slot.session.fonts, &opts)
        {
            Ok(pages) if pages.is_empty() && page_idx == 0 => {
                let mut fb_opts = opts;
                fb_opts.rect_override =
                    Some(xlsx6::CellRect::single(xlsx6::CellAddr { row: 1, col: 1 }));
                slot.session
                    .engine
                    .render_sheet_pages(sid, &mut slot.session.fonts, &fb_opts)
            }
            other => other,
        };
        match res {
            Ok(pages) => {
                if let Some(page) = pages.into_iter().nth(page_idx as usize) {
                    slot.resp_ok = true;
                    slot.resp_rgba_width = page.framebuffer.width;
                    slot.resp_rgba_height = page.framebuffer.height;
                    slot.resp_rgba = page.framebuffer.pixels;
                    slot.resp_json = format!(
                        "{{\"ok\":true,\"sheet_idx\":{},\"page_idx\":{},\"width\":{},\"height\":{}}}",
                        sheet_idx, page_idx, slot.resp_rgba_width, slot.resp_rgba_height
                    )
                    .into_bytes();
                    1
                } else {
                    slot.resp_ok = false;
                    slot.resp_rgba.clear();
                    slot.resp_rgba_width = 0;
                    slot.resp_rgba_height = 0;
                    slot.resp_json = format!(
                        "{{\"ok\":false,\"error\":\"page_idx {} out of bounds for sheet {}\"}}",
                        page_idx, sheet_idx
                    )
                    .into_bytes();
                    0
                }
            }
            Err(e) => {
                slot.resp_ok = false;
                slot.resp_rgba.clear();
                slot.resp_rgba_width = 0;
                slot.resp_rgba_height = 0;
                slot.resp_json = format!("{{\"ok\":false,\"error\":\"{}\"}}", e).into_bytes();
                0
            }
        }
    })
}

/// Returns `1` if the last response on `session_id` succeeded, `0` otherwise.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_resp_ok(session_id: u32) -> u32 {
    with_runtime(|rt| {
        rt.sessions
            .get(&session_id)
            .map(|s| u32::from(s.resp_ok))
            .unwrap_or(0)
    })
}

/// Linear-memory pointer to the last JSON response bytes for `session_id`.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_resp_json_ptr(session_id: u32) -> u32 {
    with_runtime(|rt| {
        rt.sessions
            .get(&session_id)
            .filter(|s| !s.resp_json.is_empty())
            .map(|s| s.resp_json.as_ptr() as usize as u32)
            .unwrap_or(0)
    })
}

/// Byte length of the last JSON response for `session_id`.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_resp_json_len(session_id: u32) -> u32 {
    with_runtime(|rt| {
        rt.sessions
            .get(&session_id)
            .map(|s| s.resp_json.len() as u32)
            .unwrap_or(0)
    })
}

/// Linear-memory pointer to the last binary export payload for `session_id`.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_resp_bin_ptr(session_id: u32) -> u32 {
    with_runtime(|rt| {
        rt.sessions
            .get(&session_id)
            .filter(|s| !s.resp_bin.is_empty())
            .map(|s| s.resp_bin.as_ptr() as usize as u32)
            .unwrap_or(0)
    })
}

/// Byte length of the last binary export payload for `session_id`.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_resp_bin_len(session_id: u32) -> u32 {
    with_runtime(|rt| {
        rt.sessions
            .get(&session_id)
            .map(|s| s.resp_bin.len() as u32)
            .unwrap_or(0)
    })
}

/// Linear-memory pointer to the zero-copy RGBA8 framebuffer for `session_id`.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_resp_rgba_ptr(session_id: u32) -> u32 {
    with_runtime(|rt| {
        rt.sessions
            .get(&session_id)
            .filter(|s| !s.resp_rgba.is_empty())
            .map(|s| s.resp_rgba.as_ptr() as usize as u32)
            .unwrap_or(0)
    })
}

/// Byte length (`width * height * 4`) of the zero-copy RGBA8 framebuffer for `session_id`.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_resp_rgba_len(session_id: u32) -> u32 {
    with_runtime(|rt| {
        rt.sessions
            .get(&session_id)
            .map(|s| s.resp_rgba.len() as u32)
            .unwrap_or(0)
    })
}

/// Width in pixels of the zero-copy RGBA8 framebuffer for `session_id`.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_resp_rgba_width(session_id: u32) -> u32 {
    with_runtime(|rt| {
        rt.sessions
            .get(&session_id)
            .map(|s| s.resp_rgba_width)
            .unwrap_or(0)
    })
}

/// Height in pixels of the zero-copy RGBA8 framebuffer for `session_id`.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn xlsx6_resp_rgba_height(session_id: u32) -> u32 {
    with_runtime(|rt| {
        rt.sessions
            .get(&session_id)
            .map(|s| s.resp_rgba_height)
            .unwrap_or(0)
    })
}

/// Convenience helper for creating a blank `FontRegistry` in host tests.
pub fn empty_font_registry() -> FontRegistry {
    FontRegistry::new()
}
