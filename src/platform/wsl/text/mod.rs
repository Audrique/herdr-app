use super::{
    command,
    process::{WSL_TIMEOUT, require_success, run_input},
};
use std::process::Command;
use std::sync::OnceLock;

/// Save in the guest so Windows permissions cannot erase POSIX mode bits.
pub fn write_text(path: &str, text: &str, expected: Option<&str>) -> Result<(), String> {
    write_text_with(command("sh", None), path, text, expected)
}

fn write_text_with(
    mut cmd: Command,
    path: &str,
    text: &str,
    expected: Option<&str>,
) -> Result<(), String> {
    let mut input = expected.unwrap_or_default().as_bytes().to_vec();
    let expected_len = input.len();
    input.extend_from_slice(text.as_bytes());
    cmd.args([
        "-c",
        write_text_script(),
        "sh",
        path,
        if expected.is_some() { "1" } else { "0" },
        &expected_len.to_string(),
        &text.len().to_string(),
    ]);
    let out = run_input(cmd, WSL_TIMEOUT, Some(&input))?;
    require_success(&out, "Cannot save file in WSL")
}

/// Scripts run through `sh`, as text it can parse: a checkout can hand the
/// files CRLF, which the shell reads as part of every word.
fn write_text_script() -> &'static str {
    static SCRIPT: OnceLock<String> = OnceLock::new();
    SCRIPT.get_or_init(|| include_str!("write-text.sh").replace("\r\n", "\n"))
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
