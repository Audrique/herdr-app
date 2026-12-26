//! Compare the generated GPUI API to its checked-in declarations. The hand-written
//! `api/herdr.d.ts` is installed directly. The kitchen-sink test exercises its exports,
//! and scripts/api/compatibility.test.ts checks both declarations against api/released/.

use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn current_gpui_kit_dts() -> String {
    herdr_shell::type_declarations(&herdr_shell::FrozenComponentRegistry::default())
        .replace("\r\n", "\n")
}

/// Strips `//` and `/* ... */` comments outside string/template literals and
/// trims blank lines so doc-comment-only edits do not require regenerating
/// `api/`, while any real declaration change fails Gate 1.
fn strip_comments(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        if b == b'"' || b == b'\'' || b == b'`' {
            let quote = b;
            out.push(quote as char);
            i += 1;
            while i < bytes.len() {
                let c = bytes[i];
                let ch = source[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
                if c == b'\\' && i < bytes.len() {
                    let esc = source[i..].chars().next().unwrap();
                    out.push(esc);
                    i += esc.len_utf8();
                    continue;
                }
                if c == quote {
                    break;
                }
            }
            continue;
        }
        let ch = source[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out.lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn write_lf(path: &Path, content: &str) {
    std::fs::write(path, content.replace("\r\n", "\n"))
        .unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
}

#[test]
fn api_baseline_matches_generated() {
    let path = repo_root().join("api/gpui-kit.d.ts");
    let committed = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing {} ({e}). Run `just api-update`", path.display()));
    assert!(
        strip_comments(&committed.replace("\r\n", "\n")) == strip_comments(&current_gpui_kit_dts()),
        "Regenerate api/gpui-kit.d.ts with `just api-update` and include it in the diff"
    );
}

#[test]
fn comment_only_edit_matches_gate_one() {
    let a = "/** old */\nexport function home(): \"/* literal */\";\n";
    let b = "// new banner\n/** rewritten\n * multi-line */\nexport function home(): \"/* literal */\";\n";
    assert_eq!(strip_comments(a), strip_comments(b));
    let c = "export function home(): string | null;\n";
    assert_ne!(strip_comments(a), strip_comments(c));
}

/// Regenerates `api/gpui-kit.d.ts` via `just api-update`.
#[test]
#[ignore = "writes api/ baseline files; run via `just api-update`"]
fn update_api_baseline() {
    let api_dir = repo_root().join("api");
    std::fs::create_dir_all(&api_dir).expect("create api/");
    write_lf(&api_dir.join("gpui-kit.d.ts"), &current_gpui_kit_dts());
    println!("Updated api/gpui-kit.d.ts");
}

/// Advances the locked compatibility floor in `api/released/` (requires Can's OK).
#[test]
#[ignore = "writes api/released/ compatibility floor; run via `just api-bless` only with Can's OK"]
fn bless_api_baseline() {
    let api_dir = repo_root().join("api");
    let released_dir = api_dir.join("released");
    std::fs::create_dir_all(&released_dir).expect("create api/released/");
    let kit = current_gpui_kit_dts();
    let herdr = std::fs::read_to_string(api_dir.join("herdr.d.ts")).expect("read api/herdr.d.ts");
    write_lf(&api_dir.join("gpui-kit.d.ts"), &kit);
    write_lf(&released_dir.join("gpui-kit.d.ts"), &kit);
    write_lf(&released_dir.join("herdr.d.ts"), &herdr);
    println!("Blessed api/ and api/released/ baselines");
}
