//! Ghostty calls these synchronously while processing terminal input. Keep
//! userdata at one address and never re-enter VT writes from a callback.
use crate::terminal::vt::{Vt, active_screen_is_alt};
use ghostty_sys::*;
use std::ffi::c_void;
use std::time::Instant;

/// Holds what the terminal's callbacks write into; boxed so its address is stable.
pub(super) struct CallbackState {
    pub(super) state: GhosttyRenderState,
    pub(super) captured_alt: bool,
    pub(super) size: GhosttySizeReportSize,
    pub(super) held_since: Option<Instant>,
    pub(super) title_changed: bool,
    /// Replies the terminal writes back to the program (e.g. kitty graphics acks).
    pub(super) replies: Vec<u8>,
    pub(super) core_size_reports: bool,
    pub(super) clipboard_write: bool,
    pub(super) clipboard: [Option<String>; 2],
}

impl CallbackState {
    pub(super) fn capture(&mut self, term: GhosttyTerminal) {
        if unsafe { ghostty_render_state_update(self.state, term) } == GHOSTTY_SUCCESS {
            self.captured_alt = active_screen_is_alt(term);
        }
    }
}

impl Vt {
    pub fn set_core_size_reports(&mut self, on: bool) {
        self.shared.core_size_reports = on;
    }

    /// What the terminal wants to say back to the program since the last call.
    pub fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.shared.replies)
    }

    pub fn allow_clipboard_write(&mut self, allow: bool) {
        self.shared.clipboard_write = allow;
    }

    pub fn take_clipboard(&mut self) -> [Option<String>; 2] {
        std::mem::take(&mut self.shared.clipboard)
    }

    pub fn take_title(&mut self) -> Option<String> {
        if !std::mem::take(&mut self.shared.title_changed) {
            return None;
        }
        let mut s = GhosttyString::default();
        unsafe {
            ghostty_terminal_get(
                self.term,
                GHOSTTY_TERMINAL_DATA_TITLE,
                &mut s as *mut _ as *mut c_void,
            )
        };
        if s.ptr.is_null() {
            return Some(String::new());
        }
        let bytes = unsafe { std::slice::from_raw_parts(s.ptr, s.len) };
        Some(String::from_utf8_lossy(bytes).into_owned())
    }
}

// Ghostty's pointer options take the callback itself. Check the generated
// function signature before erasing the type at the C API boundary.
macro_rules! callback {
    ($signature:ty, $handler:ident) => {{
        const _: $signature = Some($handler);
        $handler as *const c_void
    }};
}

impl CallbackState {
    /// The caller keeps this box alive until after freeing `term` and owns `state`.
    pub(super) unsafe fn install(
        term: GhosttyTerminal,
        state: GhosttyRenderState,
        cols: u16,
        rows: u16,
    ) -> Box<Self> {
        unsafe {
            install_png_decoder();
            let mut shared = Box::new(CallbackState {
                state,
                captured_alt: false,
                size: GhosttySizeReportSize {
                    rows: rows.max(1),
                    columns: cols.max(1),
                    cell_width: 0,
                    cell_height: 0,
                },
                held_since: None,
                title_changed: false,
                replies: Vec::new(),
                core_size_reports: false,
                clipboard_write: true,
                clipboard: [None, None],
            });
            let ud = &mut *shared as *mut CallbackState as *const c_void;
            ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_USERDATA, ud);
            for (option, handler) in [
                (
                    GHOSTTY_TERMINAL_OPT_RENDER_HOLD,
                    callback!(GhosttyTerminalRenderHoldFn, on_render_hold),
                ),
                (
                    GHOSTTY_TERMINAL_OPT_TITLE_CHANGED,
                    callback!(GhosttyTerminalTitleChangedFn, on_title),
                ),
                (
                    GHOSTTY_TERMINAL_OPT_SIZE,
                    callback!(GhosttyTerminalSizeFn, on_size),
                ),
                (
                    GHOSTTY_TERMINAL_OPT_WRITE_PTY,
                    callback!(GhosttyTerminalWritePtyFn, on_write_pty),
                ),
                (
                    GHOSTTY_TERMINAL_OPT_CLIPBOARD_WRITE,
                    callback!(GhosttyTerminalClipboardWriteFn, on_clipboard_write),
                ),
            ] {
                ghostty_terminal_set(term, option, handler);
            }
            let max_clipboard: usize = MAX_CLIPBOARD_BYTES;
            ghostty_terminal_set(
                term,
                GHOSTTY_TERMINAL_OPT_CLIPBOARD_WRITE_MAX_BYTES,
                &max_clipboard as *const _ as *const c_void,
            );
            // No read callback: programs can never read the local clipboard.
            shared
        }
    }
}

unsafe extern "C" fn on_render_hold(term: GhosttyTerminal, userdata: *mut c_void, held: bool) {
    let shared = unsafe { &mut *(userdata as *mut CallbackState) };
    if held {
        // Capture the finished frame the program wants on screen before it redraws.
        shared.capture(term);
        shared.held_since = Some(Instant::now());
    } else {
        shared.held_since = None;
    }
}

unsafe extern "C" fn on_size(
    _t: GhosttyTerminal,
    userdata: *mut c_void,
    out: *mut GhosttySizeReportSize,
) -> bool {
    let shared = unsafe { &*(userdata as *const CallbackState) };
    if shared.size.cell_width == 0 || shared.size.cell_height == 0 {
        return false;
    }
    unsafe { *out = shared.size };
    true
}

unsafe extern "C" fn on_title(_t: GhosttyTerminal, userdata: *mut c_void) {
    let shared = unsafe { &mut *(userdata as *mut CallbackState) };
    shared.title_changed = true;
}

unsafe extern "C" fn on_write_pty(
    _t: GhosttyTerminal,
    userdata: *mut c_void,
    data: *const u8,
    len: usize,
) {
    let shared = unsafe { &mut *(userdata as *mut CallbackState) };
    if !data.is_null() && len > 0 {
        let bytes = unsafe { std::slice::from_raw_parts(data, len) };
        if !(shared.core_size_reports && bytes.starts_with(b"\x1b[48;") && bytes.ends_with(b"t")) {
            shared.replies.extend_from_slice(bytes);
        }
    }
}

pub(super) const MAX_CLIPBOARD_BYTES: usize = 1 << 20;

unsafe extern "C" fn on_clipboard_write(
    _t: GhosttyTerminal,
    userdata: *mut c_void,
    request: *const GhosttyClipboardWrite,
) {
    let shared = unsafe { &mut *(userdata as *mut CallbackState) };
    let request = unsafe { &*request };
    if !shared.clipboard_write || request.size < std::mem::size_of::<GhosttyClipboardWrite>() {
        return;
    }
    let slot = match request.location {
        GHOSTTY_CLIPBOARD_LOCATION_STANDARD => 0,
        GHOSTTY_CLIPBOARD_LOCATION_PRIMARY if cfg!(target_os = "linux") => 1,
        _ => return,
    };
    let text = if request.contents_len == 0 {
        ""
    } else {
        if request.contents_len != 1 || request.contents.is_null() {
            return;
        }
        let content = unsafe { &*request.contents };
        if content.mime.ptr.is_null() || content.data.len > MAX_CLIPBOARD_BYTES {
            return;
        }
        let mime = unsafe { std::slice::from_raw_parts(content.mime.ptr, content.mime.len) };
        if mime != b"text/plain" {
            return;
        }
        let bytes = if content.data.len == 0 {
            &[][..]
        } else if content.data.ptr.is_null() {
            return;
        } else {
            unsafe { std::slice::from_raw_parts(content.data.ptr, content.data.len) }
        };
        let Ok(text) = std::str::from_utf8(bytes) else {
            return;
        };
        text
    };
    // Keep only the last write per destination, bounding a whole output batch.
    shared.clipboard[slot] = Some(text.to_owned());
    if let Some(reply) = request.reply {
        let result = GhosttyClipboardWriteReply {
            size: std::mem::size_of::<GhosttyClipboardWriteReply>(),
            result: GHOSTTY_CLIPBOARD_WRITE_RESULT_SUCCESS,
            remember: false,
        };
        unsafe { reply(request, &result) };
    }
}

/// PNG decoding for kitty graphics (libghostty-vt leaves it to the embedder).
unsafe extern "C" fn decode_png(
    _ud: *mut c_void,
    alloc: *const GhosttyAllocator,
    data: *const u8,
    len: usize,
    out: *mut GhosttySysImage,
) -> bool {
    if data.is_null() || out.is_null() || len == 0 {
        return false;
    }
    let bytes = unsafe { std::slice::from_raw_parts(data, len) };
    let mut decoder = png::Decoder::new(bytes);
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::STRIP_16 | png::Transformations::ALPHA,
    );
    let Ok(mut reader) = decoder.read_info() else {
        return false;
    };
    let mut buf = vec![0; reader.output_buffer_size()];
    let Ok(info) = reader.next_frame(&mut buf) else {
        return false;
    };
    let (w, h) = (info.width, info.height);
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => buf[..info.buffer_size()].to_vec(),
        png::ColorType::GrayscaleAlpha => buf[..info.buffer_size()]
            .chunks(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Rgb => buf[..info.buffer_size()]
            .chunks(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::Grayscale => buf[..info.buffer_size()]
            .iter()
            .flat_map(|g| [*g, *g, *g, 255])
            .collect(),
        _ => return false,
    };
    let ptr = unsafe { ghostty_alloc(alloc, rgba.len()) };
    if ptr.is_null() {
        return false;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(rgba.as_ptr(), ptr, rgba.len());
        *out = GhosttySysImage {
            width: w,
            height: h,
            data: ptr,
            data_len: rgba.len(),
        };
    }
    true
}

fn install_png_decoder() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        ghostty_sys_set(
            GHOSTTY_SYS_OPT_DECODE_PNG,
            callback!(GhosttySysDecodePngFn, decode_png),
        );
    });
}
