//! Native Win32 toolbar. Keep it outside page content and use real EDIT and
//! BUTTON controls so the browser never has to emulate text input or IME.

use super::*;
use crate::window::browser::navigation::MAX_ADDRESS;
use windows::Win32::{Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW, UI::Controls::*};

const BACKGROUND: COLORREF = COLORREF(0x1d1917);
const INPUT: COLORREF = COLORREF(0x302b29);
const TEXT: COLORREF = COLORREF(0xefeeee);
const FOCUS: COLORREF = COLORREF(0xd7b296);
const MUTED: COLORREF = COLORREF(0x837d7a);
const HTTP: COLORREF = COLORREF(0x74bae8);

pub(super) fn surface(parent: HWND, handler: WNDPROC) -> windows::core::Result<HWND> {
    unsafe {
        let class = WNDCLASSW {
            hInstance: GetModuleHandleW(None)?.into(),
            lpfnWndProc: handler,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: CreateSolidBrush(BACKGROUND),
            lpszClassName: w!("HerdrBrowser"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class.lpszClassName,
            w!("Herdr Browser"),
            WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            0,
            0,
            1,
            1,
            Some(parent),
            None,
            Some(class.hInstance),
            None,
        )
    }
}

pub(super) struct Toolbar {
    pub(super) address: HWND,
    pub(super) buttons: [HWND; 5],
    label: HWND,
    input: HBRUSH,
    base: HBRUSH,
    font: Cell<HFONT>,
    dpi: Cell<u32>,
    http: Cell<bool>,
    loading: Cell<bool>,
}

fn place(hwnd: HWND, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
            w.max(1),
            h.max(1),
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

impl Toolbar {
    pub(super) fn new(hwnd: HWND) -> windows::core::Result<Self> {
        unsafe {
            let item = |class: PCWSTR, text: PCWSTR, style: WINDOW_STYLE| {
                CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    class,
                    text,
                    WS_VISIBLE | WS_CHILD | style,
                    0,
                    0,
                    1,
                    1,
                    Some(hwnd),
                    None,
                    None,
                    None,
                )
            };
            let button = |name| {
                item(
                    w!("BUTTON"),
                    name,
                    WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as _),
                )
            };
            let address = item(
                w!("EDIT"),
                w!(""),
                WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as _),
            )?;
            SendMessageW(address, EM_LIMITTEXT, Some(WPARAM(MAX_ADDRESS)), None);
            SendMessageW(
                address,
                EM_SETCUEBANNER,
                Some(WPARAM(1)),
                Some(LPARAM(w!("Enter a site address").as_ptr() as _)),
            );
            Ok(Self {
                address,
                buttons: [
                    button(w!("Back"))?,
                    button(w!("Forward"))?,
                    button(w!("Reload"))?,
                    button(w!("Open in external browser"))?,
                    button(w!("Clear browsing data"))?,
                ],
                // SS_CENTER and SS_NOPREFIX: a multiline help or error message.
                label: item(w!("STATIC"), w!(""), WINDOW_STYLE(0x1 | 0x80))?,
                input: CreateSolidBrush(INPUT),
                base: CreateSolidBrush(BACKGROUND),
                font: Cell::default(),
                dpi: Cell::default(),
                http: Cell::default(),
                loading: Cell::default(),
            })
        }
    }

    pub(super) fn layout(&self, hwnd: HWND) -> windows::core::Result<RECT> {
        unsafe {
            let mut r = RECT::default();
            GetClientRect(hwnd, &mut r)?;
            let dpi = GetDpiForWindow(hwnd).max(96);
            let px = |n: i32| (n * dpi as i32 + 48) / 96;
            if self.dpi.replace(dpi) != dpi {
                let font = CreateFontW(
                    -px(13),
                    0,
                    0,
                    0,
                    FW_NORMAL.0 as i32,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    CLEARTYPE_QUALITY,
                    0,
                    w!("Segoe UI"),
                );
                for child in self.buttons.into_iter().chain([self.address, self.label]) {
                    SendMessageW(
                        child,
                        WM_SETFONT,
                        Some(WPARAM(font.0 as _)),
                        Some(LPARAM(1)),
                    );
                }
                let old = self.font.replace(font);
                if !old.is_invalid() {
                    let _ = DeleteObject(old.into());
                }
            }
            let pad = px(6);
            let h = px(28);
            let compact = r.right < px(328);
            let row = if compact { h + pad } else { pad };
            let width = px(31).min((r.right - 2 * pad) / 6);
            let x = if compact { pad } else { pad + 3 * width };
            place(
                self.address,
                x,
                pad,
                if compact {
                    r.right - 2 * pad
                } else {
                    r.right - 2 * x
                },
                h,
            );
            SendMessageW(
                self.address,
                EM_SETMARGINS,
                Some(WPARAM((EC_LEFTMARGIN | EC_RIGHTMARGIN) as _)),
                Some(LPARAM((pad | (pad << 16)) as _)),
            );
            for (i, child) in self.buttons.into_iter().enumerate() {
                let x = match i {
                    0..=2 => pad + i as i32 * width,
                    3 => r.right - pad - 3 * width,
                    _ => r.right - pad - 2 * width,
                };
                place(child, x, row, if i == 4 { 2 * width } else { width }, h);
            }
            r.top = row + h + pad;
            let y = r.top + ((r.bottom - r.top) / 3 - px(16)).max(pad);
            place(self.label, pad, y, r.right - 2 * pad, r.bottom - y);
            Ok(r)
        }
    }

    pub(super) fn text(&self) -> String {
        let mut buf = vec![0; MAX_ADDRESS + 1];
        let n = unsafe { GetWindowTextW(self.address, &mut buf) };
        String::from_utf16_lossy(&buf[..n as usize])
    }

    pub(super) fn display(&self, url: &str) {
        unsafe {
            self.http.set(url.starts_with("http://"));
            let _ = SetWindowTextW(self.address, &HSTRING::from(url));
            SendMessageW(self.address, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(0)));
        }
    }

    pub(super) fn edit(&self) {
        unsafe {
            let _ = SetFocus(Some(self.address));
            SendMessageW(self.address, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        }
    }

    pub(super) fn status(&self, message: &str) {
        unsafe {
            let _ = SetWindowTextW(self.label, &HSTRING::from(message));
            let _ = ShowWindow(
                self.label,
                if message.is_empty() {
                    SW_HIDE
                } else {
                    SW_SHOWNA
                },
            );
        }
    }

    pub(super) fn enabled(
        &self,
        back: bool,
        forward: bool,
        reload: bool,
        loading: bool,
        external: bool,
    ) {
        unsafe {
            for (button, enabled) in self
                .buttons
                .into_iter()
                .zip([back, forward, reload, external, true])
            {
                let _ = EnableWindow(button, enabled);
            }
            if self.loading.replace(loading) != loading {
                let _ = SetWindowTextW(
                    self.buttons[2],
                    if loading { w!("Stop") } else { w!("Reload") },
                );
                let _ = InvalidateRect(Some(self.buttons[2]), None, false);
            }
        }
    }

    pub(super) fn color(&self, edit: bool, dc: HDC) -> LRESULT {
        unsafe {
            SetBkColor(dc, if edit { INPUT } else { BACKGROUND });
            SetTextColor(dc, if edit && self.http.get() { HTTP } else { TEXT });
        }
        LRESULT(if edit { self.input } else { self.base }.0 as _)
    }

    pub(super) fn draw(&self, item: &DRAWITEMSTRUCT) {
        let [back, forward, refresh, external, clear] = self.buttons;
        let label = match item.hwndItem {
            b if b == back => "←",
            b if b == forward => "→",
            b if b == refresh => {
                if self.loading.get() {
                    "×"
                } else {
                    "↻"
                }
            }
            b if b == external => "↗",
            b if b == clear => "Clear",
            _ => return,
        };
        let state = item.itemState;
        let active = state.0 & (ODS_FOCUS.0 | ODS_SELECTED.0 | ODS_HOTLIGHT.0) != 0;
        let fg = if state.0 & ODS_DISABLED.0 != 0 {
            MUTED
        } else if active {
            FOCUS
        } else {
            TEXT
        };
        let mut rect = item.rcItem;
        unsafe {
            FillRect(item.hDC, &rect, if active { self.input } else { self.base });
            SetTextColor(item.hDC, fg);
            let _ = SetBkMode(item.hDC, TRANSPARENT);
            let _ = DrawTextW(
                item.hDC,
                &mut label.encode_utf16().collect::<Vec<_>>(),
                &mut rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }
    }
}

impl Drop for Toolbar {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.font.get().into());
            let _ = DeleteObject(self.base.into());
            let _ = DeleteObject(self.input.into());
        }
    }
}
