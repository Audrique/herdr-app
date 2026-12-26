//! One-shot checks use the Desktop host module and an in-memory shared store.
mod permissions;

use super::{CHECKING, discovery, shared_store};
use crate::{core::executable, platform::wsl, workspace::settings};
use gpui::{App, AppContext as _, Bounds, WindowBounds, WindowOptions, px, size};
use herdr_shell::{AppAssets, ApplicationSource, ShellRuntime};
use std::path::Path;

pub(super) fn install_policy() {
    CHECKING.with(|c| c.set(true));
    shared_store::use_memory();
    super::register_host();
}

pub(crate) fn write_types(path: &Path) -> anyhow::Result<()> {
    super::register_host();
    herdr_shell::write_type_declarations(path, &Default::default())?;
    Ok(())
}

pub(crate) fn run(path: &Path, print_spec: bool) -> anyhow::Result<()> {
    validate_guest_core().map_err(anyhow::Error::msg)?;
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::WARN)
        .with_writer(std::io::stderr)
        .without_time()
        .with_ansi(false)
        .try_init()
        .ok();
    install_policy();
    let dir = if path.is_file() {
        path.parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
    } else {
        path
    };
    if discovery::check_link_only(dir)? {
        println!("check passed: {}", dir.display());
        return Ok(());
    }

    let source = ApplicationSource::open(dir)?;
    permissions::grant(&source)?;
    let path = path.to_path_buf();
    gpui_platform::application()
        // Set this before AppKit starts so a check never takes focus or joins the Dock.
        .with_activation_policy(gpui::ActivationPolicy::Prohibited)
        .with_assets(AppAssets::new(source.root().to_path_buf()))
        .run(move |cx| {
            let code = match render(source, cx) {
                Ok(spec) => {
                    if print_spec {
                        println!("{spec}");
                    }
                    println!("check passed: {}", path.display());
                    0
                }
                Err(error) => {
                    eprintln!(
                        "herdr-app check: {error:#}\ncheck failed: {}",
                        path.display()
                    );
                    1
                }
            };
            // GPUI can quit with status zero before returning from its native event loop.
            std::process::exit(code);
        });
    anyhow::bail!("check did not run: the window never opened")
}

fn render(source: ApplicationSource, cx: &mut App) -> anyhow::Result<String> {
    super::init(cx);
    let runtime = ShellRuntime::new(cx)?;
    let options = WindowOptions {
        show: false,
        focus: false,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(320.), px(240.)),
            cx,
        ))),
        ..Default::default()
    };
    let window = cx.open_window(options, |_, cx| cx.new(|_| gpui::Empty))?;
    window.update(cx, |_, window, cx| runtime.check(source, window, cx))?
}

fn validate_guest_core() -> Result<(), String> {
    if !cfg!(windows) || !settings::path().try_exists().map_err(|e| e.to_string())? {
        return Ok(());
    }
    let Ok(choices) = settings::load_connection_choices() else {
        return Ok(());
    };
    wsl::init(choices.wsl);
    if let Some(distro) = wsl::active() {
        // A check runs real mod operations. Never fall back to an unvalidated `hc`.
        let bin = executable::find(choices.core.as_deref())?.ok_or_else(|| format!("No guest herdr-core found in WSL ({distro}); install it in Setup before checking mods."))?;
        executable::use_core(bin);
    }
    Ok(())
}
