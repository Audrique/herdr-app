//! Embeds the default mods (defaults/mods/**), the program icons
//! (defaults/icons/*) and the frame's mods (defaults/frame/**) so Herdr can
//! install them.
//!
//! Worktrees may share one target dir, and with it this script and its output.
//! So nothing here names this checkout: paths are relative to the package and
//! the generated code includes files through the compiling crate's
//! `CARGO_MANIFEST_DIR` (assets) or `OUT_DIR` (compiled frontend).

use std::path::Path;
use std::process::Command;

fn build_frontend() {
    for input in [
        "package.json",
        "bun.lock",
        "tsconfig.json",
        "tsconfig.browser.json",
        "scripts/build-frontend.ts",
        "api/gpui-kit.d.ts",
        "defaults/herdr.d.ts",
        "defaults/frontend.ts",
        "defaults/shared",
        "defaults/types",
    ] {
        println!("cargo:rerun-if-changed={input}");
    }
    let out = Path::new(&std::env::var_os("OUT_DIR").unwrap()).join("frontend");
    let status = Command::new("bun")
        .args(["run", "build:frontend", "--outDir"])
        .arg(out)
        .status()
        .expect("Bun is required to build the frontend (see DEVELOPMENT.md)");
    assert!(
        status.success(),
        "frontend build failed (run `bun install --frozen-lockfile` after checkout)"
    );
}

fn walk(dir: &Path, base: &Path, root: &Path, out: &mut Vec<String>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            walk(&p, base, root, out);
        } else {
            let path = p
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            println!("cargo:rerun-if-changed={path}");
            let rel = p
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            // Walk the source tree, never the persistent OUT_DIR. Deleting a
            // module must remove it from the bundle even after a cached build.
            if path.ends_with(".d.ts") || path.ends_with(".d.mts") {
                continue;
            }
            let output = match p.extension().and_then(|ext| ext.to_str()) {
                Some("ts") => Some("js"),
                Some("mts") => Some("mjs"),
                _ => None,
            };
            if let Some(ext) = output {
                let dest = format!("{}.{ext}", rel.rsplit_once('.').unwrap().0);
                let source = path.strip_prefix("defaults/").unwrap();
                let source = format!("{}.{ext}", source.rsplit_once('.').unwrap().0);
                out.push(format!(
                    "    ({dest:?}, include_bytes!(concat!(env!(\"OUT_DIR\"), \"/frontend/{source}\"))),"
                ));
            } else {
                out.push(format!(
                    "    ({rel:?}, include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/{path}\"))),"
                ));
            }
        }
    }
}

fn embed(base: &Path, folder: &str, name: &str, file: &str) {
    println!("cargo:rerun-if-changed={folder}");
    let mut lines = Vec::new();
    let root = base.join(folder);
    walk(&root, base, &root, &mut lines);
    // Mods can only import files inside their own installed directory. Keep a
    // single source for the helpers shared by shipped views and owned add-ons.
    let mut alias = |dir: &str, dest: &str, source: &str| {
        let rel = format!("{dir}/{dest}");
        let dest = root.join(&rel);
        assert!(
            !dest.exists() && !dest.with_extension("ts").exists(),
            "duplicate bundled file {rel}"
        );
        let input = base.join("defaults").join(source).with_extension("ts");
        assert!(input.is_file(), "missing bundled helper {source}");
        lines.push(format!(
            "    ({rel:?}, include_bytes!(concat!(env!(\"OUT_DIR\"), \"/frontend/{source}\"))),"
        ));
    };
    let registry = "addons/nix-whistle/utilities.js";
    match folder {
        "defaults/mods" => alias("sheet-tabs", "utilities.js", registry),
        "defaults/frame" => alias("welcome", "utilities.js", registry),
        "defaults/addons" => {
            alias("nix-whistle-ui", "utilities.js", registry);
            alias("nix-whistle", "visual-lines.js", "shared/visual-lines.js");
        }
        _ => {}
    }
    let dialogs: &[&str] = match folder {
        "defaults/mods" => {
            alias("sheet-side", "keynav.js", "addons/nix-whistle/keynav.js");
            alias("sheet-side", "projects.js", "shared/projects.js");
            for panel in ["sheet-side", "sheet-tabs", "sheet-pane", "confirm", "prs"] {
                alias(panel, "visual-lines.js", "shared/visual-lines.js");
            }
            for panel in ["sheet-side", "sheet-tabs"] {
                alias(panel, "sidebar.js", "shared/sidebar.js");
            }
            for panel in ["tasks", "automations", "artifacts", "automation-runner"] {
                alias(panel, "rules.js", "shared/automations/rules.js");
                alias(panel, "github.js", "mods/prs/github.js");
                alias(panel, "archive.js", "shared/automations/archive.js");
            }
            for panel in ["tasks", "automations", "artifacts"] {
                alias(panel, "panel.js", "shared/automations/panel.js");
                alias(panel, "brief-view.js", "shared/automations/brief-view.js");
            }
            for panel in ["prs", "tasks", "automations", "artifacts"] {
                alias(panel, "utility.js", "shared/utility.js");
            }
            &[
                "agents",
                "artifacts",
                "automations",
                "tasks",
                "confirm",
                "help",
                "machine-add",
                "menu",
                "new-menu",
                "picker",
                "prompt",
                "prs",
                "sheet-side",
                "sheet-tabs",
                "worktree",
            ]
        }
        "defaults/frame" => &["history", "settings", "welcome"],
        "defaults/addons" => &[
            "nix-browser",
            "nix-whistle-ui",
            "nix-space-create",
            "nix-space-edit",
            "nix-space-remove",
            "nix-space-session",
        ],
        _ => &[],
    };
    for &dir in dialogs {
        alias(dir, "keynames.js", "addons/nix-whistle/keynames.js");
        alias(dir, "field-outline.js", "shared/field-outline.js");
        alias(dir, "dialog-keys.js", "shared/dialog-keys.js");
        if dir == "nix-whistle-ui" {
            alias(dir, "visual-lines.js", "shared/visual-lines.js");
        }
        if matches!(dir, "settings" | "machine-add") {
            alias(dir, "surfaces.js", "shared/surfaces.js");
        }
        if dir == "nix-browser" {
            alias(dir, "utility.js", "shared/utility.js");
        }
        if dir != "nix-whistle-ui" {
            alias(dir, "bar.js", "addons/nix-whistle-ui/bar.js");
        }
        if dir.starts_with("nix-space-") {
            alias(dir, "main.js", "shared/project-dialog.js");
            alias(dir, "projects.js", "shared/projects.js");
            alias(dir, "worktree.js", "shared/worktree.js");
        }
    }
    let code = format!(
        "pub const {name}: &[(&str, &[u8])] = &[\n{}\n];\n",
        lines.join("\n")
    );
    std::fs::write(
        Path::new(&std::env::var("OUT_DIR").unwrap()).join(file),
        code,
    )
    .unwrap();
}

fn main() {
    build_frontend();
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let browser = "src/window/browser/webkit.m";
        println!("cargo:rerun-if-changed={browser}");
        cc::Build::new()
            .file(browser)
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("herdr_browser");
        println!("cargo:rustc-link-lib=framework=WebKit");
    }
    let base = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    embed(&base, "defaults/mods", "DEFAULT_MODS", "default_mods.rs");
    embed(
        &base,
        "defaults/addons",
        "DEFAULT_ADDONS",
        "default_addons.rs",
    );
    embed(&base, "defaults/icons", "DEFAULT_ICONS", "default_icons.rs");
    embed(&base, "defaults/frame", "FRAME_MODS", "frame_mods.rs");

    // Windows takes the window, taskbar and Start menu icon from the program file.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/icons/herdr-app.ico");
        winresource::WindowsResource::new()
            .set_icon("assets/icons/herdr-app.ico")
            .compile()
            .expect("cannot embed the icon");
    }
}
