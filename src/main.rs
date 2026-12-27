// Windows: a window app, but tests inherit Cargo's console for their child processes.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

use herdr_model::{self as model, layout, layout_sync, mirror};

mod bench;
mod cli;
mod commands;
mod core;
mod keys;
mod mods;
mod platform;
mod terminal;
mod window;
mod workspace;

#[cfg(target_os = "macos")]
use platform::macos;
use platform::wsl;
use workspace::settings;

#[cfg(test)]
fn test_tmp() -> std::path::PathBuf {
    std::env::var_os("HERDR_TEST_TMPDIR").map_or_else(
        || {
            if cfg!(target_os = "linux") {
                "/var/tmp".into()
            } else {
                std::env::temp_dir()
            }
        },
        Into::into,
    )
}

#[cfg(test)]
fn test_home() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("herdr-test-")
        .tempdir_in(test_tmp())
        .unwrap()
}

/// A Windows window app has no console: answers to `herdr-app ls` and the
/// like go to the terminal it was started from. Output already piped (agents,
/// scripts) keeps its pipes.
#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
    };
    // Attaching would point the output at the console instead of the pipe or file.
    let out = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    if out.is_null() || out == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    #[cfg(target_os = "macos")]
    macos::check::run_worker(&args);
    #[cfg(windows)]
    if args.get(1).map(String::as_str) == Some(window::browser::webview2::HELPER) {
        // Start before logging, commands, Core and the GPUI keyboard filters.
        std::process::exit(window::browser::webview2::run(&args[2..]));
    }
    #[cfg(windows)]
    if args.len() > 1 {
        attach_console();
    }
    match cli::run(&args) {
        Some(0) => return,
        Some(code) => std::process::exit(code),
        None => {}
    }

    #[cfg(target_os = "macos")]
    core::executable::fill_path();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("HERDR_APP_LOG")
                // Keep gpui_shell=info for JS console logs (SCRIPT_TARGET = "gpui_shell::script").
                .unwrap_or_else(|_| "warn,herdr_app=info,herdr_shell=info,gpui_shell=info".into()),
        )
        .init();

    // A first start sizes the app to the screen and the system's text size.
    let fresh = !settings::path().exists();
    // The core people installed; without one, the setup screen installs it.
    let choices = settings::load_connection_choices().unwrap_or_default();
    wsl::init(choices.wsl);
    let core = window::startup::connect_configured(choices.core.as_deref());
    #[cfg(target_os = "macos")]
    core::executable::install_cli_link();
    bench::start();
    let recovered = workspace::install().unwrap_or_else(|error| {
        eprintln!(
            "herdr-app: cannot write {}: {error}",
            workspace::app_dir().display()
        );
        Vec::new()
    });

    gpui_platform::application()
        // Mods run programs already; the user's own links (dotfiles, Nix) may point out.
        .with_assets(herdr_shell::AppAssets::new(workspace::app_dir()).following_links())
        .run(move |cx| {
            cx.set_app_identity("dev.herdr.app", "Herdr");
            let fonts = settings::BUNDLED_FONTS
                .iter()
                .map(|f| std::borrow::Cow::Borrowed(*f))
                .collect();
            if let Err(e) = cx.text_system().add_fonts(fonts) {
                tracing::warn!("bundled fonts not loaded: {e:#}");
            }
            settings::note_fonts(cx.text_system().all_font_names());
            settings::load_home_fonts(cx);
            mods::init(cx);
            cx.on_app_quit(|cx| {
                if let Some(active) = wsl::active()
                    && settings::load_connection_choices()
                        .is_ok_and(|choices| choices.wsl.as_deref() != Some(active))
                {
                    wsl::keep_awake(false);
                }
                let deadline = std::time::Instant::now() + std::time::Duration::from_millis(250);
                // Where the window was, for the next start (a quit never asks the window).
                for w in cx.windows() {
                    if let Some(w) = w.downcast::<window::AppWindow>() {
                        let _ = w.update(cx, |this, window, cx| {
                            this.drain_documents(window, cx);
                            this.close_mods_now(deadline, window, cx);
                            window::placement::save(window, cx);
                        });
                    }
                }
                mods::finish_shared();
                async {}
            })
            .detach();
            let requests = mods::request_channel(keys::Shortcuts::for_app(cx));
            #[cfg(target_os = "macos")]
            let menu = requests.host.sender();
            #[cfg(target_os = "macos")]
            macos::init(cx, move || {
                let _ = menu.try_send(mods::Request::Run {
                    name: "app.settings".into(),
                    args: serde_json::Value::Null,
                });
            });
            window::follow_notification_clicks(cx);
            if fresh {
                let width = cx
                    .primary_display()
                    .map(|d| f32::from(d.bounds().size.width));
                let zoom = settings::first_zoom(width);
                if zoom != 1.0 {
                    let _ = settings::create_defaults(&settings::path(), zoom);
                }
            }
            window::notify_recoveries(&requests.host, recovered);
            cli::control::listen(requests.host.sender());
            match core {
                Ok(core) => window::open(core, requests, cx),
                Err(need) => window::startup::show_setup(need, requests, cx),
            }
        });
}
