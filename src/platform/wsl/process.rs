//! WSL clients may leave descendants holding standard handles. Capture to
//! temporary files so a descendant cannot keep a pipe reader or writer alive.
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};
use tempfile::tempfile;

pub(super) const WSL_TIMEOUT: Duration = Duration::from_secs(30);
const LIMIT: u64 = 1024 * 1024;
const TIMEOUT_ERROR: &str = "WSL did not respond; is the distro starting? Try again or check that the selected distribution starts.";

pub(super) fn run(command: Command, timeout: Duration) -> Result<Output, String> {
    run_input(command, timeout, None)
}

pub(super) fn run_input(
    command: Command,
    timeout: Duration,
    input: Option<&[u8]>,
) -> Result<Output, String> {
    capture(command, timeout, input).map_err(|error| match error.kind() {
        io::ErrorKind::TimedOut => TIMEOUT_ERROR.to_owned(),
        io::ErrorKind::FileTooLarge => "WSL output exceeds 1 MiB".to_owned(),
        _ => format!("Cannot run WSL: {error}"),
    })
}

fn capture(mut command: Command, timeout: Duration, input: Option<&[u8]>) -> io::Result<Output> {
    let stdin = match input {
        Some(bytes) => {
            let mut file = tempfile()?;
            file.write_all(bytes)?;
            file.rewind()?;
            Stdio::from(file)
        }
        None => Stdio::null(),
    };
    let stdout = tempfile()?;
    let stderr = tempfile()?;
    let mut child = command
        .stdin(stdin)
        .stdout(stdout.try_clone()?)
        .stderr(stderr.try_clone()?)
        .spawn()?;
    drop(command);
    let status = wait(&mut child, timeout, [&stdout, &stderr]).inspect_err(|_| {
        let _ = child.kill();
        let _ = child.wait();
    })?;
    Ok(Output {
        status,
        stdout: read(stdout)?,
        stderr: read(stderr)?,
    })
}

fn wait(child: &mut Child, timeout: Duration, streams: [&File; 2]) -> io::Result<ExitStatus> {
    let start = Instant::now();
    loop {
        for file in streams {
            if file.metadata()?.len() > LIMIT {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
        }
        if start.elapsed() >= timeout {
            return Err(io::ErrorKind::TimedOut.into());
        }
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn read(mut file: File) -> io::Result<Vec<u8>> {
    file.rewind()?;
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(bytes)
}

pub(super) fn require_success(out: &Output, context: &str) -> Result<(), String> {
    if out.status.success() {
        return Ok(());
    }
    let detail = decode_output(&out.stderr);
    Err(format!(
        "{context}: {}",
        if detail.trim().is_empty() {
            "WSL command failed"
        } else {
            detail.trim()
        }
    ))
}

/// Decodes output from `wsl.exe`, handling both UTF-8 and UTF-16LE.
pub fn decode_output(bytes: &[u8]) -> String {
    let utf16_bom = bytes.starts_with(&[0xFF, 0xFE]);
    let bytes = bytes.strip_prefix(&[0xFF, 0xFE]).unwrap_or(bytes);
    let text = if utf16_bom
        || (bytes.len() >= 2
            && bytes.len().is_multiple_of(2)
            && bytes.iter().skip(1).step_by(2).filter(|&&b| b == 0).count() * 2 >= bytes.len() / 2)
    {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).replace('\0', "")
    };
    text.trim_start_matches('\u{feff}').replace("\r\n", "\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn guest_capture_bounds_each_output_and_stops_a_stalled_command() {
        let shell = |script: &str| {
            let mut command = Command::new("sh");
            command.args(["-c", script]);
            command
        };
        let success = run_input(
            shell("head -c 262144 /dev/zero; cat; printf status >&2"),
            Duration::MAX,
            Some(b"guest-env"),
        )
        .unwrap();
        assert_eq!(success.stdout.len(), 262144 + 9);
        assert!(success.stdout.ends_with(b"guest-env"));
        assert_eq!(success.stderr, b"status");
        for script in ["head -c 2097152 /dev/zero", "head -c 2097152 /dev/zero >&2"] {
            let error = run(shell(script), Duration::from_secs(2)).unwrap_err();
            assert!(error.contains("output exceeds"), "{error}");
        }
        let start = Instant::now();
        assert_eq!(
            run(shell("exec sleep 2"), Duration::from_millis(50)).unwrap_err(),
            TIMEOUT_ERROR
        );
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn decodes_wsl_output() {
        let text = "Ubuntu\r\n日本語\r\n";
        let utf16: Vec<_> = [0xfeff]
            .into_iter()
            .chain(text.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode_output(text.as_bytes()), "Ubuntu\n日本語\n");
        assert_eq!(decode_output(&utf16), "Ubuntu\n日本語\n");
    }
}
