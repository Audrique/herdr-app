use super::{Origin, Resolved, Target, paths::without_colon_suffix};
use std::path::{Path, PathBuf};

pub(super) fn resolve_guest_url(
    link: &str,
    paths: impl FnOnce(&Path) -> Result<(PathBuf, PathBuf), String>,
) -> Resolved {
    let mut resolved = Resolved {
        raw: link.to_owned(),
        path_end: None,
        origin: Origin::Guest(None),
        native: None,
    };
    if let Some((_, spelling)) = handler_file_uri(link)
        .filter(|(host, _)| host.is_empty() || host.eq_ignore_ascii_case("localhost"))
    {
        // Decode before converting. Keep the guest path for mods and use the
        // translated path for Windows. Never let Windows reinterpret a missing guest file.
        if let Some(path) = decode_file_url_path(spelling)
            .filter(|p| p.starts_with('/') && !p.starts_with("//"))
            .map(PathBuf::from)
            && let Ok((host, guest)) = paths(&path)
            && host.exists()
        {
            resolved.native = Some(Target::File(host));
            resolved.origin = Origin::Guest(Some(guest));
        }
    } else {
        resolved.native = Some(Target::Url(link.to_owned()));
    }
    resolved
}

pub(super) fn existing_file_url(link: &str, remote: bool) -> Option<PathBuf> {
    let rest = link.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    // Another host's file, or no path.
    if !rest.starts_with('/') {
        return None;
    }
    let path = rest.split(['?', '#']).next()?;
    let exact = file_url_path(&decode_file_url_path(path)?);
    if exact.exists() {
        return Some(exact);
    }
    if remote {
        return None;
    }
    // Escaped suffix characters belong to the filename.
    let bare = without_colon_suffix(path);
    if bare == path {
        return None;
    }
    let file = file_url_path(&decode_file_url_path(bare)?);
    file.exists().then_some(file)
}

/// File rules see all file URIs. Only an empty authority or localhost
/// can name a local file.
pub(super) fn handler_file_uri(link: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = link.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("file") {
        return None;
    }
    let rest = rest.split(['?', '#']).next()?;
    Some(
        if let Some(rest) = rest.strip_prefix("//").or_else(|| rest.strip_prefix(r"\\")) {
            rest.split_at(rest.find(['/', '\\']).unwrap_or(rest.len()))
        } else {
            ("", rest)
        },
    )
}

pub(super) fn decode_file_url_path(path: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(path.len());
    let mut i = 0;
    while i < path.len() {
        if path.as_bytes()[i] == b'%' {
            bytes.push(u8::from_str_radix(path.get(i + 1..i + 3)?, 16).ok()?);
            i += 3;
        } else {
            bytes.push(path.as_bytes()[i]);
            i += 1;
        }
    }
    String::from_utf8(bytes).ok()
}

pub(super) fn file_url_path(path: &str) -> PathBuf {
    // `/C:/Users/...` names `C:\Users\...`.
    if cfg!(windows)
        && path.as_bytes().get(2) == Some(&b':')
        && path.as_bytes()[1].is_ascii_alphabetic()
    {
        return PathBuf::from(path[1..].replace('/', "\\"));
    }
    PathBuf::from(path)
}

pub(super) fn can_verify_handler_path(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};

        let bytes = path.as_os_str().as_encoded_bytes();
        if bytes.starts_with(br"\\")
            || bytes.starts_with(b"//")
            || matches!(path.components().next(), Some(Component::Prefix(prefix))
                if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..) | Prefix::DeviceNS(..)))
        {
            return false;
        }
    }
    path.has_root()
}
