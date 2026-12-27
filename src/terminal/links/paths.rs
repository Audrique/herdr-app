use std::{
    num::NonZeroU32,
    path::{Path, PathBuf},
};

pub(super) fn local_file<'a>(
    link: &'a str,
    cwd: Option<&Path>,
    guest: bool,
    remote: bool,
) -> Option<(PathBuf, PathBuf, &'a str)> {
    let full = expand_file(link, cwd, guest)?;
    let paths = |path: &Path| {
        if guest {
            crate::platform::wsl::file_link_paths(path)
        } else {
            Ok((path.to_path_buf(), path.to_path_buf()))
        }
    };
    // Windows ignores a trailing period when checking whether a path exists.
    if let Ok((host, path)) = paths(&full)
        && !(cfg!(windows) && host.extension().is_some_and(|ext| ext.is_empty()))
        && host.exists()
    {
        return Some((host, path, link));
    }
    let full = full.to_str()?;
    // Strip punctuation in the original namespace, before converting to Windows.
    let bare = without_suffix(full, !remote);
    if bare == full {
        return None;
    }
    let (host, path) = paths(Path::new(bare)).ok()?;
    host.exists()
        .then(|| (host, path, without_suffix(link, !remote)))
}

fn expand_file(link: &str, cwd: Option<&Path>, guest: bool) -> Option<PathBuf> {
    let home = if guest {
        crate::platform::wsl::home()
    } else {
        std::env::home_dir()
    };
    let expanded = if let Some(rest) = link.strip_prefix("~/") {
        join_file_path(&home?, rest, guest)
    } else if let Some(var) = link.strip_prefix('$') {
        let (name, rest) = var.split_once('/').unwrap_or((var, ""));
        let base = link_variable(name, cwd, home.as_deref(), guest)?;
        join_file_path(&base, rest, guest)
    } else {
        PathBuf::from(link)
    };
    let abs = expanded.is_absolute() || (guest && expanded.to_string_lossy().starts_with('/'));
    Some(if abs {
        expanded
    } else if guest {
        join_file_path(cwd?, expanded.to_str()?, true)
    } else {
        cwd?.join(expanded)
    })
}

// Plain paths may end in a period, diagnostic coordinates or a line range.
pub(super) fn without_suffix(path: &str, ranges: bool) -> &str {
    let bare = path.strip_suffix('.').unwrap_or(path);
    if ranges {
        if let Some((head, lines)) = bare.rsplit_once("#L")
            && line_range(lines).is_some()
        {
            return head;
        }
        return without_colon_suffix(bare);
    }
    without_coordinates(bare)
}

pub(super) fn without_colon_suffix(path: &str) -> &str {
    if let Some((head, lines)) = path.rsplit_once(':')
        && lines.contains('-')
        && line_range(lines).is_some()
    {
        return head;
    }
    without_coordinates(path)
}

fn without_coordinates(mut bare: &str) -> &str {
    for _ in 0..2 {
        match bare.rsplit_once(':') {
            Some((head, n)) if is_number(n) => bare = head,
            _ => break,
        }
    }
    bare
}

/// `5`, `5-12` or `5-L12`: the first line of a range.
fn line_range(text: &str) -> Option<u32> {
    let (start, end) = text.split_once('-').unwrap_or((text, "1"));
    let end = end.strip_prefix('L').unwrap_or(end);
    is_number(end).then_some(())?;
    start.parse::<NonZeroU32>().ok().map(NonZeroU32::get)
}

/// The `:line[:column]`, `:start-end` or `#Lstart[-end]` that `raw` adds after
/// the path spelling `bare`. A range gives its first line.
pub(super) fn place(raw: &str, bare: &str) -> Option<(u32, Option<u32>)> {
    let rest = raw.strip_prefix(bare)?;
    let rest = rest.strip_suffix('.').unwrap_or(rest);
    if let Some(lines) = rest.strip_prefix("#L") {
        return line_range(lines).map(|line| (line, None));
    }
    let rest = rest.strip_prefix(':')?;
    if rest.contains('-') {
        return line_range(rest).map(|line| (line, None));
    }
    let (line, column) = rest.split_once(':').unwrap_or((rest, ""));
    let line = line.parse::<NonZeroU32>().ok()?.get();
    let column = column.parse::<NonZeroU32>().ok().map(NonZeroU32::get);
    Some((line, column))
}

fn link_variable(
    name: &str,
    cwd: Option<&Path>,
    home: Option<&Path>,
    guest: bool,
) -> Option<PathBuf> {
    match name {
        "PWD" => cwd.map(Path::to_path_buf),
        "HOME" => home.map(Path::to_path_buf),
        _ if guest => None,
        _ => std::env::var_os(name).map(PathBuf::from),
    }
}

fn join_file_path(base: &Path, rest: &str, guest: bool) -> PathBuf {
    if guest && base.to_string_lossy().starts_with('/') {
        PathBuf::from(format!(
            "{}/{}",
            base.to_string_lossy().trim_end_matches('/'),
            rest
        ))
    } else {
        base.join(rest)
    }
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guest_link_variables_never_read_host_environment() {
        let home = Path::new("/home/guest");
        let cwd = Path::new("/work");
        assert_eq!(
            link_variable("HOME", Some(cwd), Some(home), true),
            Some(home.to_path_buf())
        );
        assert_eq!(
            link_variable("PWD", Some(cwd), Some(home), true),
            Some(cwd.to_path_buf())
        );
        assert_eq!(link_variable("HOME", Some(cwd), None, true), None);
        assert_eq!(link_variable("PATH", Some(cwd), Some(home), true), None);
        assert_eq!(
            link_variable("PATH", None, None, false),
            std::env::var_os("PATH").map(PathBuf::from)
        );
    }

    #[test]
    fn guest_file_joins_keep_posix_separators_on_every_host() {
        assert_eq!(
            join_file_path(Path::new("/home/alice"), "src/main.rs", true),
            PathBuf::from("/home/alice/src/main.rs")
        );
        assert_eq!(
            join_file_path(Path::new("/"), "src/main.rs", true),
            PathBuf::from("/src/main.rs")
        );
        assert_eq!(
            join_file_path(Path::new(r"C:\Users\alice"), "src/main.rs", true),
            Path::new(r"C:\Users\alice").join("src/main.rs")
        );
        assert_eq!(
            join_file_path(Path::new("/home/alice"), "src/main.rs", false),
            Path::new("/home/alice").join("src/main.rs")
        );
    }

    #[test]
    fn places_come_from_the_suffix_after_the_path() {
        assert_eq!(place("src/a.rs:12:5", "src/a.rs"), Some((12, Some(5))));
        assert_eq!(place("src/a.rs:12", "src/a.rs"), Some((12, None)));
        assert_eq!(place("src/a.rs:12.", "src/a.rs"), Some((12, None)));
        assert_eq!(place("src/a.rs", "src/a.rs"), None);
        assert_eq!(place("src/a.rs:7", "src/a.rs:7"), None);
        assert_eq!(place("src/a.rs:x", "src/a.rs"), None);
        assert_eq!(place("src/a.rs:4294967296:5", "src/a.rs"), None);
        assert_eq!(
            place("src/a.rs:12:4294967296", "src/a.rs"),
            Some((12, None))
        );
        assert_eq!(place("file:///a.rs", "/a.rs"), None);
        assert_eq!(
            place("C:/src/a.rs:12:5", "C:/src/a.rs"),
            Some((12, Some(5)))
        );
        assert_eq!(
            place(r"C:\src\a.rs:12:5", r"C:\src\a.rs"),
            Some((12, Some(5)))
        );
        assert_eq!(place("C:/src/a.rs", "C:/src/a.rs"), None);
        assert_eq!(place("src/a.rs:5-12", "src/a.rs"), Some((5, None)));
        assert_eq!(place("src/a.rs#L42", "src/a.rs"), Some((42, None)));
        assert_eq!(place("src/a.rs#L5-L12", "src/a.rs"), Some((5, None)));
        assert_eq!(place("src/a.rs#L5-12.", "src/a.rs"), Some((5, None)));
        assert_eq!(place("src/a.rs:5-x", "src/a.rs"), None);
        assert_eq!(place("src/a.rs#Lx", "src/a.rs"), None);
    }
}
