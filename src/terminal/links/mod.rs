//! Resolve a terminal spelling in its original namespace before consulting the
//! active mod handlers. WSL paths can require work off the UI thread.
mod detect;
mod handlers;
pub(in crate::terminal) mod interaction;
mod open;
mod paths;
#[cfg(test)]
mod tests;
mod uri;

use detect::terminal_address;
pub use detect::{find, word};
pub use handlers::{Click, Handlers, Rule, dispatch};
pub use open::open;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Url(String),
    File(PathBuf),
}

fn has_scheme(link: &str) -> bool {
    link.split_once(':').is_some_and(|(s, _)| {
        s.len() > 1
            && s.starts_with(|c: char| c.is_ascii_alphabetic())
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    })
}

#[derive(Clone, Debug, PartialEq)]
enum Origin {
    Desktop,
    Remote,
    // Preserve the original guest path separately from the native opener's path.
    Guest(Option<PathBuf>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    raw: String,
    /// End of a plain path before coordinates. URLs have no plain path.
    path_end: Option<usize>,
    origin: Origin,
    pub native: Option<Target>,
}

pub fn resolve(link: &str, cwd: Option<&Path>, remote: bool) -> Resolved {
    let guest = !remote && crate::platform::wsl::active().is_some();
    let (native, path_end, guest_file) = if has_scheme(link) {
        if guest {
            return uri::resolve_guest_url(link, crate::platform::wsl::file_link_paths);
        }
        let target = uri::existing_file_url(link, remote)
            .map_or_else(|| Target::Url(link.to_owned()), Target::File);
        (Some(target), None, None)
    } else {
        let file = paths::local_file(link, cwd, guest, remote);
        // A Desktop file cannot tell us whether a remote suffix is literal.
        let spelling = file.as_ref().filter(|_| !remote).map_or_else(
            || paths::without_suffix(link, true),
            |(_, _, spelling)| *spelling,
        );
        let (native, guest_file) = match file {
            Some((host, path, _)) => (Some(Target::File(host)), guest.then_some(path)),
            None => (None, None),
        };
        (native, Some(spelling.len()), guest_file)
    };
    let origin = if guest {
        Origin::Guest(guest_file)
    } else if remote {
        Origin::Remote
    } else {
        Origin::Desktop
    };
    Resolved {
        raw: link.to_owned(),
        path_end,
        origin,
        native,
    }
}
