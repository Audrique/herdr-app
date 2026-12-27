//! Embeds the default mods (defaults/mods/**), the program icons
//! (defaults/icons/*) and the frame's mods (defaults/frame/**) so Herdr can
//! install them.
//!
//! Worktrees may share one target dir, and with it this script and its output.
//! So nothing here names this checkout: paths are relative to the package and
//! the generated code includes files through the compiling crate's
//! `CARGO_MANIFEST_DIR` (assets) or `OUT_DIR` (compiled frontend).

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

fn build_frontend() -> BTreeMap<String, String> {
    for input in [
        "package.json",
        "bun.lock",
        "tsconfig.views.json",
        "tsconfig.browser.json",
        "scripts/frontend/build.ts",
        "scripts/frontend/compiler.ts",
        "scripts/frontend/bundle.ts",
        "api/gpui-kit.d.ts",
        "api/herdr.d.ts",
        "defaults/frontend.ts",
        "defaults/shared",
        "defaults/types",
    ] {
        println!("cargo:rerun-if-changed={input}");
    }
    let out = Path::new(&std::env::var_os("OUT_DIR").unwrap()).join("frontend");
    let status = Command::new("bun")
        .args(["run", "build:frontend", "--outDir"])
        .arg(&out)
        .status()
        .expect("Bun is required to build the frontend (see DEVELOPMENT.md)");
    assert!(
        status.success(),
        "frontend build failed (run `bun install --frozen-lockfile` after checkout)"
    );
    let manifest =
        std::fs::read(out.join("bundle.json")).expect("missing frontend bundle manifest");
    serde_json::from_slice(&manifest).expect("invalid frontend bundle manifest")
}

fn assets(dir: &Path, root: &Path, files: &mut BTreeMap<String, String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            assets(&path, root, files);
        } else if !matches!(
            path.extension().and_then(|ext| ext.to_str()),
            Some("ts" | "mts")
        ) {
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/");
            let path = path.to_str().unwrap().replace('\\', "/");
            files.insert(
                name,
                format!("include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/\", {path:?}))"),
            );
        }
    }
}

fn embed(modules: &BTreeMap<String, String>, folder: &str, name: &str, file: &str) {
    let root = Path::new("defaults").join(folder);
    println!("cargo:rerun-if-changed={}", root.display());
    let mut files = BTreeMap::new();
    assets(&root, &root, &mut files);
    // OUT_DIR can contain stale output. Only embed modules in this build's manifest.
    let prefix = format!("{folder}/");
    for (dest, source) in modules {
        if let Some(rel) = dest.strip_prefix(&prefix) {
            let include =
                format!("include_bytes!(concat!(env!(\"OUT_DIR\"), \"/frontend/\", {source:?}))");
            assert!(
                files.insert(rel.to_owned(), include).is_none(),
                "duplicate bundled file {dest}"
            );
        }
    }
    let lines: Vec<_> = files
        .into_iter()
        .map(|(rel, include)| format!("    ({rel:?}, {include}),"))
        .collect();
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
    let modules = build_frontend();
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
    embed(&modules, "mods", "DEFAULT_MODS", "default_mods.rs");
    embed(&modules, "addons", "DEFAULT_ADDONS", "default_addons.rs");
    embed(&modules, "icons", "DEFAULT_ICONS", "default_icons.rs");
    embed(&modules, "frame", "FRAME_MODS", "frame_mods.rs");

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
