use std::{
    fs::{self, File, TryLockError},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, bail};
use sha2::{Digest as _, Sha256};

use super::GitDependency;
use crate::host::process::capture_host_output;

const GIT_TIMEOUT: Duration = Duration::from_secs(30);
const LOCK_TIMEOUT: Duration = Duration::from_secs(120);

pub(super) fn checkout(cache: &Path, name: &str, dependency: &GitDependency) -> Result<PathBuf> {
    let remote = dependency.git();
    let key = mirror_key(remote);
    let locks = cache.join("locks");
    fs::create_dir_all(&locks)?;
    // FETCH_HEAD is per mirror. Hold the lock through publication of the checkout.
    let _lock = lock(&locks.join(format!("{key}.lock")), name)?;
    let mirror = cache.join("mirrors").join(format!("{key}.git"));
    publish(&mirror, Path::is_dir, |temp| {
        run(
            name,
            "clone",
            git_command()
                .args(["clone", "--mirror", "--", remote])
                .arg(temp),
        )?;
        Ok(())
    })?;
    verify_origin(name, &mirror, remote)?;
    run(
        name,
        "fetch",
        git_command().current_dir(&mirror).args([
            "fetch",
            "--force",
            "--depth",
            "1",
            "--",
            "origin",
            dependency.reference(),
        ]),
    )?;
    let revision = run(
        name,
        "resolve fetched commit",
        git_command()
            .current_dir(&mirror)
            .args(["rev-parse", "--verify", "FETCH_HEAD^{commit}"]),
    )?;
    let commit = std::str::from_utf8(&revision)?.trim();
    if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        bail!("Git dependency `{name}` resolved an invalid commit id `{commit}`");
    }

    let checkout = cache.join("checkouts").join(key).join(commit);
    publish(
        &checkout,
        |path| path.join(".git").is_dir(),
        |temp| {
            run(
                name,
                "create immutable checkout",
                git_command()
                    .args(["clone", "--no-checkout", "--"])
                    .arg(&mirror)
                    .arg(temp),
            )?;
            run(
                name,
                "checkout fetched commit",
                git_command()
                    .current_dir(temp)
                    .args(["checkout", "--force", "--detach", commit]),
            )?;
            Ok(())
        },
    )?;
    checkout
        .canonicalize()
        .with_context(|| format!("resolving dependency checkout {}", checkout.display()))
}

fn publish(
    destination: &Path,
    ready: impl Fn(&Path) -> bool,
    initialize: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    if ready(destination) {
        return Ok(());
    }
    let parent = destination
        .parent()
        .context("missing Git cache directory")?;
    fs::create_dir_all(parent)?;
    let temp = tempfile::tempdir_in(parent)?;
    initialize(temp.path())?;
    match fs::rename(temp.path(), destination) {
        Ok(()) => {
            let _ = temp.keep();
            Ok(())
        }
        Err(_) if ready(destination) => Ok(()),
        Err(error) => Err(error).with_context(|| format!("publishing {}", destination.display())),
    }
}

// Read the configured URL before any user-supplied insteadOf rewrite.
fn verify_origin(name: &str, mirror: &Path, remote: &str) -> Result<()> {
    let output = run(
        name,
        "inspect cached origin",
        git_command().current_dir(mirror).args([
            "config",
            "--null",
            "--get-all",
            "remote.origin.url",
        ]),
    )?;
    if output.strip_suffix(&[0]) != Some(remote.as_bytes()) {
        bail!(
            "Git dependency `{name}` cache origin does not match the manifest; remove {} and retry",
            mirror.display()
        );
    }
    Ok(())
}

pub(super) fn mirror_key(remote: &str) -> String {
    let mut digest = Sha256::new();
    for field in ["git", remote] {
        digest.update(field.len().to_le_bytes());
        digest.update(field.as_bytes());
    }
    format!("{:x}", digest.finalize())
}

pub(super) fn git_command() -> Command {
    let mut command = Command::new("git");
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "Never");
    command
}

pub(super) fn run(name: &str, operation: &str, command: &mut Command) -> Result<Vec<u8>> {
    let output = capture_host_output(command, GIT_TIMEOUT)
        .with_context(|| format!("running git to {operation} dependency `{name}`"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        bail!(
            "could not {operation} Git dependency `{name}`: {}",
            detail.trim()
        );
    }
    Ok(output.stdout)
}

fn lock(path: &Path, name: &str) -> Result<File> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .with_context(|| format!("opening Git dependency cache lock {}", path.display()))?;
    let started = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) => {
                if started.elapsed() >= LOCK_TIMEOUT {
                    bail!(
                        "timed out waiting for another process to finish Git dependency `{name}`"
                    );
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(TryLockError::Error(error)) => {
                return Err(error).context("locking Git dependency cache");
            }
        }
    }
}
