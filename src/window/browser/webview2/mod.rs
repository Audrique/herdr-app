//! Windows browser host. The helper is the same executable with a separate
//! STA, message queue and WebView2 user-data folder. GPUI must never run its
//! key or IME filters over the browser's messages.

use std::{
    env,
    ffi::OsString,
    fs,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    process::{Child, Stdio},
    sync::mpsc,
};

use sha2::{Digest, Sha256};
use webview2_com::{
    CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, Microsoft::Web::WebView2::Win32::*, take_pwstr,
    wait_with_pump,
};
use windows::{
    Win32::{
        Foundation::*,
        System::{Com::*, Diagnostics::ToolHelp::*, Threading::*},
        UI::{HiDpi::*, Shell::ShellExecuteW, WindowsAndMessaging::*},
    },
    core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, w},
};

mod ui;

pub(crate) const HELPER: &str = "--internal-browser";
pub(crate) const DEPENDENCIES: &str =
    "Install or update the Microsoft Edge WebView2 Evergreen Runtime, then retry.";
pub(crate) const FAILED: &str =
    "The Windows browser stopped. Check the WebView2 runtime and profile, then retry.";

pub(crate) fn spawn(parent: isize, home: &Path, external: &str) -> Result<Child, &'static str> {
    let mut hash = Sha256::new();
    for unit in home.as_os_str().encode_wide() {
        hash.update(unit.to_le_bytes());
    }
    let id = format!("{:x}", hash.finalize());
    let mut command = crate::platform::spawn::command(env::current_exe().map_err(|_| FAILED)?);
    command.env_clear();
    // In particular, never inherit WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS,
    // a debugger pipe, a different runtime/profile or application secrets.
    for key in [
        "SystemRoot",
        "WINDIR",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
        "ProgramData",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "CommonProgramFiles",
        "USERNAME",
        "USERDOMAIN",
        "HOMEDRIVE",
        "HOMEPATH",
    ] {
        if let Some(value) = env::var_os(key) {
            command.env(key, value);
        }
    }
    command
        .current_dir(env::var_os("SystemRoot").ok_or(FAILED)?)
        .args([HELPER, &parent.to_string(), &id[..32], external])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| FAILED)
}

// The internal entry point cannot be used to attach to an arbitrary HWND.
// Both the owner and the direct parent must be this copy of Herdr.
fn valid_parent(parent: HWND) -> bool {
    unsafe {
        let mut owner = 0;
        GetWindowThreadProcessId(parent, Some(&mut owner));
        if owner == 0 || GetAncestor(parent, GA_ROOT) != parent {
            return false;
        }
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = Process32FirstW(snapshot, &mut entry).is_ok();
        while found && entry.th32ProcessID != std::process::id() {
            found = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        if !found || entry.th32ParentProcessID != owner {
            return false;
        }
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, owner) else {
            return false;
        };
        let mut name = vec![0u16; 32768];
        let mut len = name.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_FORMAT(0),
            PWSTR(name.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        if result.is_err() {
            return false;
        }
        let launched = PathBuf::from(OsString::from_wide(&name[..len as usize]));
        env::current_exe()
            .and_then(fs::canonicalize)
            .is_ok_and(|exe| launched.canonicalize().is_ok_and(|path| path == exe))
    }
}

fn profile(id: &str) -> Option<PathBuf> {
    if id.len() != 32 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let base = PathBuf::from(env::var_os("LOCALAPPDATA")?);
    if !base.is_absolute() {
        return None;
    }
    // Resolve each component before writing into it. A junction inside
    // this namespace must not turn an existing browser into our profile.
    let mut path = base;
    let mut expected = path.canonicalize().ok()?;
    for part in ["Herdr", "Browser", id] {
        path.push(part);
        expected.push(part);
        if !path.exists() {
            fs::create_dir(&path).ok()?;
        }
        if !path.is_dir() || path.canonicalize().ok()? != expected {
            return None;
        }
    }
    Some(path)
}

pub(crate) fn run(args: &[String]) -> i32 {
    let [parent, id, external] = args else {
        return 1;
    };
    let Ok(parent) = parent.parse::<isize>() else {
        return 1;
    };
    let parent = HWND(parent as *mut _);
    if !valid_parent(parent)
        || env::vars_os().any(|(key, _)| {
            key.to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("WEBVIEW2_")
        })
    {
        return 1;
    }
    let Some(path) = profile(id) else { return 3 };
    // Match the parent before creating any HWND, including COM's hidden ones.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(GetWindowDpiAwarenessContext(parent));
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return 1;
        }
    }
    let status = match environment(&path) {
        Ok(env) if matches_profile(&env, &path) => ui::run(parent, env, external).unwrap_or(1),
        Ok(_) => 3,
        Err(webview2_com::Error::WindowsError(e))
            if e.code() == E_ACCESSDENIED || e.code() == ERROR_INVALID_STATE.to_hresult() =>
        {
            3
        }
        Err(_) => 2,
    };
    unsafe { CoUninitialize() };
    status
}

fn environment(path: &Path) -> webview2_com::Result<ICoreWebView2Environment> {
    let (tx, rx) = mpsc::channel();
    unsafe {
        let options: ICoreWebView2EnvironmentOptions =
            CoreWebView2EnvironmentOptions::default().into();
        options.SetAllowSingleSignOnUsingOSPrimaryAccount(false)?;
        options
            .cast::<ICoreWebView2EnvironmentOptions2>()?
            .SetExclusiveUserDataFolderAccess(true)?;
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &HSTRING::from(path.as_os_str()),
            &options,
            &CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |status, env| {
                let _ = tx.send(status.and_then(|_| env.ok_or_else(|| E_POINTER.into())));
                Ok(())
            })),
        )?;
    }
    Ok(wait_with_pump(rx)??)
}

// WebView2 also supports policy overrides. Never show a controller if the
// runtime selected some other folder (for example an existing browser's).
fn matches_profile(env: &ICoreWebView2Environment, expected: &Path) -> bool {
    unsafe {
        let mut path = PWSTR::null();
        let Ok(env) = env.cast::<ICoreWebView2Environment7>() else {
            return false;
        };
        if env.UserDataFolder(&mut path).is_err() || path.is_null() {
            return false;
        }
        let actual = PathBuf::from(take_pwstr(path));
        actual
            .canonicalize()
            .is_ok_and(|path| expected.canonicalize().is_ok_and(|p| p == path))
    }
}

struct Page {
    controller: ICoreWebView2Controller,
    web: ICoreWebView2,
}

impl Drop for Page {
    fn drop(&mut self) {
        unsafe {
            let _ = self.controller.Close();
        }
    }
}

impl Page {
    fn new(env: &ICoreWebView2Environment, hwnd: HWND) -> webview2_com::Result<Self> {
        let (tx, rx) = mpsc::channel();
        unsafe {
            env.CreateCoreWebView2Controller(
                hwnd,
                &CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                    move |status, controller| {
                        let _ = tx
                            .send(status.and_then(|_| controller.ok_or_else(|| E_POINTER.into())));
                        Ok(())
                    },
                )),
            )?;
            let controller = wait_with_pump(rx)??;
            controller.SetIsVisible(false)?;
            let web = controller.CoreWebView2()?;
            let page = Self { controller, web };
            page.secure()?;
            Ok(page)
        }
    }

    fn disable_autofill(&self) -> windows::core::Result<()> {
        // Apply and read back both settings before exposing the first page.
        unsafe {
            let web = &self.web;
            let profile = web
                .cast::<ICoreWebView2_13>()?
                .Profile()?
                .cast::<ICoreWebView2Profile6>()?;
            let settings = web.Settings()?.cast::<ICoreWebView2Settings4>()?;
            profile.SetIsPasswordAutosaveEnabled(false)?;
            profile.SetIsGeneralAutofillEnabled(false)?;
            settings.SetIsPasswordAutosaveEnabled(false)?;
            settings.SetIsGeneralAutofillEnabled(false)?;
            let mut enabled = [BOOL(1); 4];
            profile.IsPasswordAutosaveEnabled(&mut enabled[0])?;
            profile.IsGeneralAutofillEnabled(&mut enabled[1])?;
            settings.IsPasswordAutosaveEnabled(&mut enabled[2])?;
            settings.IsGeneralAutofillEnabled(&mut enabled[3])?;
            if enabled.iter().any(|flag| flag.as_bool()) {
                return Err(E_ACCESSDENIED.into());
            }
        }
        Ok(())
    }

    fn secure(&self) -> windows::core::Result<()> {
        use webview2_com::{
            BasicAuthenticationRequestedEventHandler, DownloadStartingEventHandler,
            LaunchingExternalUriSchemeEventHandler, PermissionRequestedEventHandler,
            ServerCertificateErrorDetectedEventHandler,
        };
        self.disable_autofill()?;
        unsafe {
            self.controller
                .cast::<ICoreWebView2Controller4>()?
                .SetAllowExternalDrop(false)?;
            let web = &self.web;
            let settings = web.Settings()?.cast::<ICoreWebView2Settings4>()?;
            settings.SetAreDevToolsEnabled(false)?;
            settings.SetIsWebMessageEnabled(false)?;
            settings.SetAreHostObjectsAllowed(false)?;
            settings.SetIsStatusBarEnabled(false)?;
            settings.SetAreBrowserAcceleratorKeysEnabled(false)?;
            settings.SetAreDefaultContextMenusEnabled(false)?;
            settings.SetAreDefaultScriptDialogsEnabled(false)?;
            settings.SetIsBuiltInErrorPageEnabled(false)?;

            let mut token = 0;
            web.add_PermissionRequested(
                &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                    args.ok_or(E_POINTER)?
                        .SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)
                })),
                &mut token,
            )?;
            web.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(|_, args| {
                    args.ok_or(E_POINTER)?.SetCancel(true)
                })),
                &mut token,
            )?;
            web.cast::<ICoreWebView2_10>()?
                .add_BasicAuthenticationRequested(
                    &BasicAuthenticationRequestedEventHandler::create(Box::new(|_, args| {
                        args.ok_or(E_POINTER)?.SetCancel(true)
                    })),
                    &mut token,
                )?;
            web.cast::<ICoreWebView2_14>()?
                .add_ServerCertificateErrorDetected(
                    &ServerCertificateErrorDetectedEventHandler::create(Box::new(|_, args| {
                        args.ok_or(E_POINTER)?
                            .SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL)
                    })),
                    &mut token,
                )?;
            web.cast::<ICoreWebView2_18>()?
                .add_LaunchingExternalUriScheme(
                    &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                        args.ok_or(E_POINTER)?.SetCancel(true)
                    })),
                    &mut token,
                )?;
        }
        Ok(())
    }

    fn source(&self) -> Option<String> {
        let mut url = PWSTR::null();
        unsafe { self.web.Source(&mut url).ok()? };
        crate::window::browser::navigation::address(&take_pwstr(url), false)
    }
}

// Select only installed programs in standard locations. No PATH search,
// command template or user-configurable arguments. The URL is one argument.
fn open_external(hwnd: HWND, browser: &str, url: &str) -> bool {
    let relative = match browser {
        "system" => {
            return unsafe {
                ShellExecuteW(
                    Some(hwnd),
                    w!("open"),
                    &HSTRING::from(url),
                    None,
                    None,
                    SW_SHOWNORMAL,
                )
                .0 as isize
                    > 32
            };
        }
        "chrome" => r"Google\Chrome\Application\chrome.exe",
        "chromium" => r"Chromium\Application\chrome.exe",
        "edge" => r"Microsoft\Edge\Application\msedge.exe",
        "firefox" => r"Mozilla Firefox\firefox.exe",
        "brave" => r"BraveSoftware\Brave-Browser\Application\brave.exe",
        _ => return false,
    };
    ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(env::var_os)
        .map(|dir| PathBuf::from(dir).join(relative))
        .filter(|exe| exe.is_absolute() && exe.is_file())
        .any(|exe| {
            crate::platform::spawn::command(exe)
                .arg(url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .is_ok()
        })
}
