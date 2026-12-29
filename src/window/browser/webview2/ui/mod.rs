//! Single-threaded WebView2 host. Win32 can re-enter the window procedure
//! synchronously. Never hold a borrow of UI or navigation state across a call.

use super::*;
use crate::window::browser::navigation::{Navigation, address};
use std::{
    cell::{Cell, RefCell},
    io::{BufRead, Write},
    rc::Rc,
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, ClearBrowsingDataCompletedHandler,
    HistoryChangedEventHandler, MoveFocusRequestedEventHandler, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler, ProcessFailedEventHandler,
    SourceChangedEventHandler,
};
use windows::Win32::{
    Graphics::Gdi::HDC,
    UI::{Controls::DRAWITEMSTRUCT, Input::KeyboardAndMouse::*},
};

mod toolbar;
use toolbar::Toolbar;

const WELCOME: &str =
    "Herdr profile\n\nEnter a site address above.\nCtrl+L for address · Ctrl+F to find in a page";
const RETRY: &str = "Couldn't load the page.\nCheck the address or press Reload to retry.";
const PLACEMENT: u32 = WM_APP + 1;
const ACTION: u32 = WM_APP + 2;
const CLEAR_PROFILE: i32 = 5;

const BACK: usize = 0;
const FORWARD: usize = 1;
const RELOAD: usize = 2;
const EXTERNAL: usize = 3;
const CLEAR: usize = 4;
const ADDRESS: usize = 5;
const RELEASE: usize = 6;
const CLOSE: usize = 7;
const POPUP: usize = 8;
const FAILED: usize = 9;

thread_local! {
    static UI: RefCell<Option<Rc<Browser>>> = const { RefCell::new(None) };
}

fn active() -> Option<Rc<Browser>> {
    UI.with_borrow(Clone::clone)
}

fn post(hwnd: HWND, action: usize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd), ACTION, WPARAM(action), LPARAM(0));
    }
}

struct Browser {
    hwnd: HWND,
    parent: HWND,
    toolbar: Rc<Toolbar>,
    external: String,
    page: Page,
    nav: RefCell<Navigation>,
    popup: RefCell<Option<String>>,
    input: Rc<mpsc::Receiver<String>>,
    visible: Cell<bool>,
    focus_on_show: Cell<bool>,
    focused: Cell<bool>,
}

// Only the app writes to this inherited pipe. A blocked read must never
// hold up the browser's STA. All Win32 calls except PostMessage stay on it.
fn input(hwnd: HWND) -> Rc<mpsc::Receiver<String>> {
    let (tx, rx) = mpsc::channel();
    let raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        let hwnd = HWND(raw as _);
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
            unsafe {
                let _ = PostMessageW(Some(hwnd), PLACEMENT, WPARAM(0), LPARAM(0));
            }
        }
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    });
    Rc::new(rx)
}

pub(super) fn run(
    parent: HWND,
    env: ICoreWebView2Environment,
    external: &str,
) -> webview2_com::Result<i32> {
    let hwnd = toolbar::surface(parent, Some(window_proc))?;
    let input = input(hwnd);
    let toolbar = Rc::new(Toolbar::new(hwnd)?);
    let mut clearing = false;
    loop {
        let page = match Page::new(&env, hwnd) {
            Ok(page) => page,
            Err(_) => return Ok(2),
        };
        let message = if !clearing {
            WELCOME
        } else if clear_data(&page).is_ok() {
            "Browsing data cleared.\nEnter a site address to start again."
        } else {
            "Clearing failed. Try Clear again."
        };
        // Clearing all data can reset user preferences. Require the same
        // privacy checks before the replacement page can accept input.
        if clearing {
            page.disable_autofill()?;
        }
        let browser = Rc::new(Browser {
            hwnd,
            parent,
            toolbar: toolbar.clone(),
            external: external.into(),
            page,
            nav: RefCell::default(),
            popup: RefCell::default(),
            input: input.clone(),
            visible: Cell::new(clearing),
            focus_on_show: Cell::new(false),
            focused: Cell::new(false),
        });
        browser.install()?;
        UI.with_borrow_mut(|ui| *ui = Some(browser.clone()));
        unsafe {
            let _ = EnableWindow(hwnd, true);
            SetTimer(Some(hwnd), 1, 60, None);
        }
        toolbar.display("");
        toolbar.status(message);
        browser.controls();
        browser.placement();
        if clearing {
            browser.layout();
            browser.focus();
        }
        let status = pump(&browser);
        UI.with_borrow_mut(|ui| *ui = None);
        if status != CLEAR_PROFILE {
            drop(browser);
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return Ok(status);
        }
        // Close the old controller and forget its history and all navigation
        // state before asking a fresh, blank controller to clear site data.
        unsafe {
            let _ = EnableWindow(hwnd, false);
            let _ = browser.page.controller.SetIsVisible(false);
        }
        toolbar.display("");
        toolbar.status("Clearing browsing data…");
        clearing = true;
    }
}

fn clear_data(page: &Page) -> webview2_com::Result<()> {
    let (tx, rx) = mpsc::channel();
    unsafe {
        page.web
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile2>()?
            .ClearBrowsingDataAll(&ClearBrowsingDataCompletedHandler::create(Box::new(
                move |result| {
                    let _ = tx.send(result);
                    Ok(())
                },
            )))?;
    }
    Ok(wait_with_pump(rx)??)
}

fn pressed(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(key.0 as i32) < 0 }
}

fn shortcut(key: u16) -> Option<usize> {
    if pressed(VK_SHIFT) {
        return None;
    }
    match (pressed(VK_CONTROL), pressed(VK_MENU), VIRTUAL_KEY(key)) {
        (true, false, VK_L) => Some(ADDRESS),
        (true, false, VK_W) => Some(CLOSE),
        (true, false, VK_SPACE) => Some(RELEASE),
        (true, false, VK_R) => Some(RELOAD),
        (false, true, VK_LEFT) => Some(BACK),
        (false, true, VK_RIGHT) => Some(FORWARD),
        _ => None,
    }
}

fn pump(browser: &Browser) -> i32 {
    let mut msg = MSG::default();
    unsafe {
        loop {
            match GetMessageW(&mut msg, None, 0, 0).0 {
                -1 => return 1,
                0 => return msg.wParam.0 as i32,
                _ => {}
            }
            let bar = &browser.toolbar;
            if matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN)
                && (msg.hwnd == bar.address || bar.buttons.contains(&msg.hwnd))
            {
                let key = VIRTUAL_KEY(msg.wParam.0 as u16);
                if let Some(action) = shortcut(key.0) {
                    browser.act(action);
                    continue;
                }
                if key == VK_TAB {
                    browser.tab(msg.hwnd, pressed(VK_SHIFT));
                    continue;
                }
                if msg.hwnd == bar.address {
                    match key {
                        VK_RETURN => {
                            browser.submit();
                            continue;
                        }
                        VK_ESCAPE => {
                            browser.restore();
                            browser.focus_page();
                            continue;
                        }
                        _ => {}
                    }
                }
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_DESTROY {
        unsafe {
            PostQuitMessage(0);
        }
        return LRESULT(0);
    }
    if let Some(ui) = active() {
        let bar = &ui.toolbar;
        match msg {
            PLACEMENT => ui.placement(),
            ACTION => ui.act(wp.0),
            WM_TIMER if wp.0 == 1 => ui.report_focus(),
            WM_DPICHANGED_AFTERPARENT | WM_SIZE => ui.layout(),
            WM_COMMAND => {
                let child = HWND(lp.0 as _);
                let notice = (wp.0 >> 16) as u32;
                if notice == EN_KILLFOCUS && child == bar.address {
                    ui.restore();
                } else if notice == BN_CLICKED
                    && let Some(id) = bar.buttons.iter().position(|b| *b == child)
                {
                    post(hwnd, id);
                }
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                return bar.color(msg == WM_CTLCOLOREDIT, HDC(wp.0 as _));
            }
            WM_DRAWITEM if lp.0 != 0 => {
                // WM_DRAWITEM passes a Win32-owned structure valid for this call.
                bar.draw(unsafe { &*(lp.0 as *const DRAWITEMSTRUCT) });
                return LRESULT(1);
            }
            _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

impl Browser {
    fn placement(&self) {
        for line in self.input.try_iter() {
            match line.as_str() {
                "focus" if !self.visible.get() => self.focus_on_show.set(true),
                "focus" => self.focus(),
                "edit" => {
                    if self.foreground() {
                        self.toolbar.edit();
                    }
                }
                "blur" => {
                    self.focus_on_show.set(false);
                    self.release();
                }
                "hide" => {
                    self.release();
                    self.visible.set(false);
                    unsafe {
                        let _ = self.page.controller.SetIsVisible(false);
                        let _ = ShowWindow(self.hwnd, SW_HIDE);
                    }
                }
                _ => {
                    let parts = line
                        .split(' ')
                        .map(str::parse::<i32>)
                        .collect::<Result<Vec<_>, _>>();
                    let Ok(parts) = parts else { continue };
                    let [x, y, w, h] = parts.as_slice() else {
                        continue;
                    };
                    if *x < 0 || *y < 0 || *w < 200 || *h < 160 {
                        continue;
                    }
                    unsafe {
                        if SetWindowPos(
                            self.hwnd,
                            Some(HWND_TOP),
                            *x,
                            *y,
                            *w,
                            *h,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        )
                        .is_err()
                        {
                            PostQuitMessage(1);
                            return;
                        }
                    }
                    self.visible.set(true);
                    self.layout();
                    if self.focus_on_show.replace(false) {
                        self.focus();
                    }
                }
            }
        }
        self.report_focus();
    }

    fn layout(&self) {
        let Ok(bounds) = self.toolbar.layout(self.hwnd) else {
            return;
        };
        unsafe {
            let _ = self.page.controller.SetBounds(bounds);
            let _ = self.page.controller.NotifyParentWindowPositionChanged();
            let show = self.visible.get() && self.nav.borrow().committed.is_some();
            let _ = self.page.controller.SetIsVisible(show);
        }
    }

    fn owns_focus(&self) -> bool {
        unsafe {
            let focus = GetFocus();
            focus == self.hwnd || IsChild(self.hwnd, focus).as_bool()
        }
    }

    fn report_focus(&self) {
        let owned = self.owns_focus();
        if self.focused.replace(owned) != owned {
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(if owned { b"+" } else { b"-" });
            let _ = out.flush();
        }
    }

    fn release(&self) {
        if self.owns_focus() {
            unsafe {
                let _ = SetFocus(Some(self.parent));
            }
        }
        self.report_focus();
    }

    fn foreground(&self) -> bool {
        self.visible.get()
            && unsafe {
                GetForegroundWindow() == self.parent && IsWindowVisible(self.hwnd).as_bool()
            }
    }

    fn focus(&self) {
        if self.foreground() {
            if self.nav.borrow().committed.is_some() {
                self.focus_page();
            } else {
                self.toolbar.edit();
            }
            self.report_focus();
        }
    }

    fn focus_page(&self) {
        if self.foreground() && self.nav.borrow().committed.is_some() {
            unsafe {
                let _ = self
                    .page
                    .controller
                    .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
            }
        }
    }

    fn tab(&self, from: HWND, reverse: bool) {
        let mut order = vec![self.toolbar.address];
        order.extend(
            self.toolbar
                .buttons
                .into_iter()
                .filter(|b| unsafe { IsWindowEnabled(*b).as_bool() }),
        );
        if reverse {
            order.reverse()
        }
        let next = order
            .iter()
            .position(|b| *b == from)
            .and_then(|i| order.get(i + 1));
        if let Some(next) = next {
            unsafe {
                let _ = SetFocus(Some(*next));
            }
        } else {
            self.focus();
        }
    }

    fn restore(&self) {
        let text = {
            let nav = self.nav.borrow();
            nav.committed
                .as_ref()
                .or(nav.retry.as_ref())
                .cloned()
                .or_else(|| nav.pending.as_ref().map(|p| p.1.clone()))
                .unwrap_or_default()
        };
        self.toolbar.display(&text);
    }

    fn controls(&self) {
        let mut back = BOOL(0);
        let mut forward = BOOL(0);
        unsafe {
            let _ = self.page.web.CanGoBack(&mut back);
            let _ = self.page.web.CanGoForward(&mut forward);
        }
        let loading = self.nav.borrow().pending.is_some();
        let committed = self.nav.borrow().committed.is_some();
        let retry = self.nav.borrow().retry.is_some();
        self.toolbar.enabled(
            back.as_bool(),
            forward.as_bool(),
            loading || committed || retry,
            loading,
            committed && !loading,
        );
    }

    fn submit(&self) {
        if let Some(url) = address(self.toolbar.text().trim(), true) {
            self.navigate(&url);
        } else {
            self.notice(w!(
                "Enter a valid HTTP or HTTPS address without a username or password."
            ));
            self.toolbar.edit();
        }
    }

    fn navigate(&self, url: &str) {
        unsafe {
            let _ = SetFocus(Some(self.hwnd));
            if self.page.web.Navigate(&HSTRING::from(url)).is_err() {
                self.restore();
                self.notice(w!("Couldn't open this address."));
            }
        }
    }

    fn notice(&self, text: PCWSTR) {
        unsafe {
            MessageBoxW(
                Some(self.parent),
                text,
                w!("Herdr Browser"),
                MB_ICONINFORMATION,
            );
        }
    }

    fn act(&self, action: usize) {
        unsafe {
            let web = &self.page.web;
            match action {
                CLOSE => PostQuitMessage(0),
                FAILED => PostQuitMessage(1),
                RELEASE if self.owns_focus() => {
                    let mut out = std::io::stdout().lock();
                    let _ = out.write_all(b"~");
                    let _ = out.flush();
                    drop(out);
                    self.release();
                }
                ADDRESS if self.foreground() => self.toolbar.edit(),
                BACK => {
                    let _ = web.GoBack();
                }
                FORWARD => {
                    let _ = web.GoForward();
                }
                RELOAD => {
                    let retry = self.nav.borrow().retry.clone();
                    if self.nav.borrow().pending.is_some() {
                        let _ = web.Stop();
                    } else if let Some(url) = retry {
                        self.navigate(&url);
                    } else {
                        let _ = web.Reload();
                    }
                }
                POPUP => {
                    let url = self.popup.take();
                    if let Some(url) = url {
                        self.navigate(&url);
                    }
                }
                EXTERNAL => {
                    let visible = self.toolbar.text();
                    let Some(actual) = self.page.source() else {
                        return;
                    };
                    let url = self.nav.borrow().external(&visible, &actual);
                    if let Some(url) = url
                        && !open_external(self.hwnd, &self.external, &url)
                    {
                        self.notice(w!("Couldn't open this site. Check the installed browser or choose system in browser_external."));
                    }
                }
                CLEAR
                    if MessageBoxW(
                        Some(self.parent),
                        w!(
                            "Sign out of sites and remove browsing data from this Herdr profile? This does not affect other browsers."
                        ),
                        w!("Clear browsing data?"),
                        MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
                    ) == IDYES =>
                {
                    PostQuitMessage(CLEAR_PROFILE)
                }
                _ => {}
            }
        }
    }

    fn install(&self) -> windows::core::Result<()> {
        let hwnd = self.hwnd;
        let web = &self.page.web;
        let mut token = 0;
        unsafe {
            web.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(|_, args| {
                    let args = args.ok_or(E_POINTER)?;
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let uri = address(&take_pwstr(uri), false);
                    let (Some(browser), Some(uri)) = (active(), uri) else {
                        return args.SetCancel(true);
                    };
                    let mut id = 0;
                    args.NavigationId(&mut id)?;
                    browser.nav.borrow_mut().start(id, uri);
                    browser.controls();
                    if browser.nav.borrow().committed.is_none() {
                        browser.toolbar.status("Loading…");
                        browser.restore();
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            // The history list may update after SourceChanged, including
            // pushState and same-document Back/Forward.
            web.add_HistoryChanged(
                &HistoryChangedEventHandler::create(Box::new(|_, _| {
                    if let Some(browser) = active() {
                        browser.controls();
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            web.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(|_, args| {
                    let Some(browser) = active() else {
                        return Ok(());
                    };
                    let mut new_document = BOOL(1);
                    args.ok_or(E_POINTER)?.IsNewDocument(&mut new_document)?;
                    let source = browser.page.source();
                    if new_document.as_bool() && browser.nav.borrow().pending.is_none() {
                        return Ok(());
                    }
                    // Includes same-document history and fragment changes.
                    let Some(source) = source else { return Ok(()) };
                    if browser.nav.borrow().retry.is_some() {
                        return Ok(());
                    }
                    browser.nav.borrow_mut().committed = Some(source);
                    browser.toolbar.status("");
                    if GetFocus() != browser.toolbar.address {
                        browser.restore();
                    }
                    browser.layout();
                    browser.controls();
                    Ok(())
                })),
                &mut token,
            )?;

            web.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    let Some(browser) = active() else {
                        return Ok(());
                    };
                    let args = args.ok_or(E_POINTER)?;
                    let mut id = 0;
                    let mut success = BOOL(0);
                    args.NavigationId(&mut id)?;
                    args.IsSuccess(&mut success)?;
                    let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                    args.WebErrorStatus(&mut status)?;
                    let stopped = status == COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED;
                    let source = if success.as_bool() || stopped {
                        browser.page.source()
                    } else {
                        None
                    };
                    let loaded = source.is_some();
                    if browser.nav.borrow_mut().finish(id, source) {
                        browser.toolbar.status(if loaded { "" } else { RETRY });
                        if GetFocus() != browser.toolbar.address {
                            browser.restore();
                        }
                        browser.layout();
                        browser.controls();
                        if loaded && GetFocus() == hwnd {
                            browser.focus_page();
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            web.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                    let args = args.ok_or(E_POINTER)?;
                    args.SetHandled(true)?;
                    let mut initiated = BOOL(0);
                    args.IsUserInitiated(&mut initiated)?;
                    if initiated.as_bool()
                        && let Some(browser) = active()
                    {
                        let mut uri = PWSTR::null();
                        args.Uri(&mut uri)?;
                        if let Some(url) = address(&take_pwstr(uri), false) {
                            browser.popup.replace(Some(url));
                            post(hwnd, POPUP);
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            web.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                    // GPU and utility processes can be recovered by WebView2.
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                    args.ok_or(E_POINTER)?.ProcessFailedKind(&mut kind)?;
                    if matches!(
                        kind,
                        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
                            | COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                            | COREWEBVIEW2_PROCESS_FAILED_KIND_SANDBOX_HELPER_PROCESS_EXITED
                    ) {
                        post(hwnd, FAILED);
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            self.page.controller.add_MoveFocusRequested(
                &MoveFocusRequestedEventHandler::create(Box::new(move |_, args| {
                    args.ok_or(E_POINTER)?.SetHandled(true)?;
                    post(hwnd, ADDRESS);
                    Ok(())
                })),
                &mut token,
            )?;
            self.page.controller.add_AcceleratorKeyPressed(
                &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                    // WebView2 owns ordinary text, editing and IME. Only handle
                    // browser shortcuts here. Never forward a key to the parent.
                    // Ctrl+Alt can be AltGr text input.
                    if pressed(VK_CONTROL) == pressed(VK_MENU) || pressed(VK_SHIFT) {
                        return Ok(());
                    }
                    let args = args.ok_or(E_POINTER)?;
                    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                    args.KeyEventKind(&mut kind)?;
                    if !matches!(
                        kind,
                        COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                            | COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                    ) {
                        return Ok(());
                    }
                    let mut key = 0;
                    args.VirtualKey(&mut key)?;
                    if pressed(VK_CONTROL) && key == VK_F.0 as u32 {
                        // Let the runtime own its Find bar, including its text.
                        args.cast::<ICoreWebView2AcceleratorKeyPressedEventArgs2>()?
                            .SetIsBrowserAcceleratorKeyEnabled(true)?;
                    } else if let Some(action) = shortcut(key as u16) {
                        args.SetHandled(true)?;
                        post(hwnd, action);
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        Ok(())
    }
}
