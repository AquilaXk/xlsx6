#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use std::sync::Mutex;

use xlsx6_edit::WasmDemoSession;

pub const WBOX_MAGIC_0: u32 = 0x584C_5358; // "XLSX"
pub const WBOX_MAGIC_1: u32 = 0x365F_5742; // "6_WB"

pub const REQ_JSON_CAP: usize = 256 * 1024;
pub const REQ_BIN_CAP: usize = 1024 * 1024;
pub const RESP_JSON_CAP: usize = 512 * 1024;
pub const RESP_RGBA_CAP: usize = 4 * 1024 * 1024;
pub const RESP_BIN_CAP: usize = 1024 * 1024;

#[allow(clippy::declare_interior_mutable_const)]
const ZERO_U8: AtomicU8 = AtomicU8::new(0);

#[repr(C)]
pub struct WasmMailboxHeader {
    pub magic0: AtomicU32,
    pub magic1: AtomicU32,
    pub self_ptr: AtomicU32,
    pub dispatch_fn_idx: AtomicU32,
    pub req_json_offset: AtomicU32,
    pub req_json_cap: AtomicU32,
    pub req_bin_offset: AtomicU32,
    pub req_bin_cap: AtomicU32,
    pub resp_json_offset: AtomicU32,
    pub resp_json_cap: AtomicU32,
    pub resp_rgba_offset: AtomicU32,
    pub resp_rgba_cap: AtomicU32,
    pub resp_bin_offset: AtomicU32,
    pub resp_bin_cap: AtomicU32,
    pub req_json_len: AtomicU32,
    pub req_bin_len: AtomicU32,
    pub resp_ok: AtomicU32,
    pub resp_json_len: AtomicU32,
    pub resp_rgba_width: AtomicU32,
    pub resp_rgba_height: AtomicU32,
    pub resp_rgba_len: AtomicU32,
    pub resp_bin_len: AtomicU32,
    pub call_seq: AtomicU32,
    pub reserved: AtomicU32,
}

pub static MAILBOX: WasmMailboxHeader = WasmMailboxHeader {
    magic0: AtomicU32::new(WBOX_MAGIC_0),
    magic1: AtomicU32::new(WBOX_MAGIC_1),
    self_ptr: AtomicU32::new(0),
    dispatch_fn_idx: AtomicU32::new(0),
    req_json_offset: AtomicU32::new(0),
    req_json_cap: AtomicU32::new(REQ_JSON_CAP as u32),
    req_bin_offset: AtomicU32::new(0),
    req_bin_cap: AtomicU32::new(REQ_BIN_CAP as u32),
    resp_json_offset: AtomicU32::new(0),
    resp_json_cap: AtomicU32::new(RESP_JSON_CAP as u32),
    resp_rgba_offset: AtomicU32::new(0),
    resp_rgba_cap: AtomicU32::new(RESP_RGBA_CAP as u32),
    resp_bin_offset: AtomicU32::new(0),
    resp_bin_cap: AtomicU32::new(RESP_BIN_CAP as u32),
    req_json_len: AtomicU32::new(0),
    req_bin_len: AtomicU32::new(0),
    resp_ok: AtomicU32::new(1),
    resp_json_len: AtomicU32::new(0),
    resp_rgba_width: AtomicU32::new(0),
    resp_rgba_height: AtomicU32::new(0),
    resp_rgba_len: AtomicU32::new(0),
    resp_bin_len: AtomicU32::new(0),
    call_seq: AtomicU32::new(0),
    reserved: AtomicU32::new(0),
};

// Zero-initialized buffers placed in .bss (0 bytes in the .wasm file on disk!)
static REQ_JSON_BUF: [AtomicU8; REQ_JSON_CAP] = [ZERO_U8; REQ_JSON_CAP];
static REQ_BIN_BUF: [AtomicU8; REQ_BIN_CAP] = [ZERO_U8; REQ_BIN_CAP];
static RESP_JSON_BUF: [AtomicU8; RESP_JSON_CAP] = [ZERO_U8; RESP_JSON_CAP];
static RESP_RGBA_BUF: [AtomicU8; RESP_RGBA_CAP] = [ZERO_U8; RESP_RGBA_CAP];
static RESP_BIN_BUF: [AtomicU8; RESP_BIN_CAP] = [ZERO_U8; RESP_BIN_CAP];

static SESSION: Mutex<Option<WasmDemoSession>> = Mutex::new(None);

fn read_atomic_bytes(src: &[AtomicU8], len: usize) -> Vec<u8> {
    let n = len.min(src.len());
    let mut out = Vec::with_capacity(n);
    for slot in &src[..n] {
        out.push(slot.load(Ordering::Relaxed));
    }
    out
}

fn write_atomic_bytes(dst: &[AtomicU8], bytes: &[u8]) -> usize {
    let n = bytes.len().min(dst.len());
    for (slot, &b) in dst[..n].iter().zip(&bytes[..n]) {
        slot.store(b, Ordering::Relaxed);
    }
    n
}

pub extern "C" fn xlsx6_wasm_dispatch(op_hint: u32) -> u32 {
    let mut guard = SESSION.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() || op_hint == 99 {
        *guard = Some(WasmDemoSession::default());
    }
    let sess = match guard.as_mut() {
        Some(s) => s,
        None => return 0,
    };

    let jlen = MAILBOX.req_json_len.load(Ordering::Relaxed) as usize;
    let blen = MAILBOX.req_bin_len.load(Ordering::Relaxed) as usize;
    let req_bytes = read_atomic_bytes(&REQ_JSON_BUF, jlen);
    let bin_in = read_atomic_bytes(&REQ_BIN_BUF, blen);

    let req_str = if req_bytes.is_empty() {
        "{\"cmd\":\"state\"}".to_owned()
    } else {
        match String::from_utf8(req_bytes) {
            Ok(s) => s,
            Err(_) => "{\"cmd\":\"state\"}".to_owned(),
        }
    };

    let reply = sess.execute_json_command(&req_str, &bin_in);
    let written_json = write_atomic_bytes(&RESP_JSON_BUF, reply.json.as_bytes());
    let written_rgba = write_atomic_bytes(&RESP_RGBA_BUF, &reply.rgba);
    let written_bin = write_atomic_bytes(&RESP_BIN_BUF, &reply.binary);

    MAILBOX
        .resp_ok
        .store(if reply.ok { 1 } else { 0 }, Ordering::Relaxed);
    MAILBOX
        .resp_json_len
        .store(written_json as u32, Ordering::Relaxed);
    MAILBOX
        .resp_rgba_width
        .store(reply.rgba_width, Ordering::Relaxed);
    MAILBOX
        .resp_rgba_height
        .store(reply.rgba_height, Ordering::Relaxed);
    MAILBOX
        .resp_rgba_len
        .store(written_rgba as u32, Ordering::Relaxed);
    MAILBOX
        .resp_bin_len
        .store(written_bin as u32, Ordering::Relaxed);
    MAILBOX.call_seq.fetch_add(1, Ordering::Relaxed) + 1
}

fn init_mailbox_descriptors() {
    let base = (&MAILBOX as *const WasmMailboxHeader as usize) as u32;
    let fidx = (xlsx6_wasm_dispatch as *const () as usize) as u32;
    let rj_off = (REQ_JSON_BUF.as_ptr() as usize) as u32;
    let rb_off = (REQ_BIN_BUF.as_ptr() as usize) as u32;
    let pj_off = (RESP_JSON_BUF.as_ptr() as usize) as u32;
    let pr_off = (RESP_RGBA_BUF.as_ptr() as usize) as u32;
    let pb_off = (RESP_BIN_BUF.as_ptr() as usize) as u32;

    MAILBOX.req_json_offset.store(rj_off, Ordering::Relaxed);
    MAILBOX.req_bin_offset.store(rb_off, Ordering::Relaxed);
    MAILBOX.resp_json_offset.store(pj_off, Ordering::Relaxed);
    MAILBOX.resp_rgba_offset.store(pr_off, Ordering::Relaxed);
    MAILBOX.resp_bin_offset.store(pb_off, Ordering::Relaxed);
    MAILBOX.dispatch_fn_idx.store(fidx, Ordering::Relaxed);
    MAILBOX.self_ptr.store(base, Ordering::Relaxed);

    let mut guard = SESSION.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(WasmDemoSession::default());
    }
}

fn main() {
    init_mailbox_descriptors();
    let _ = xlsx6_wasm_dispatch(0);
}
