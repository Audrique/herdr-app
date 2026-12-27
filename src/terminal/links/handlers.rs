use super::{
    Origin, Resolved, Target,
    paths::place,
    uri::{can_verify_handler_path, decode_file_url_path, file_url_path, handler_file_uri},
};
use serde::{Deserialize, Deserializer, de::Error as _};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Url,
    File,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Rule {
    kind: Kind,
    #[serde(deserialize_with = "pattern")]
    pattern: regex::Regex,
}

fn pattern<'de, D: Deserializer<'de>>(d: D) -> Result<regex::Regex, D::Error> {
    regex::Regex::new(&String::deserialize(d)?).map_err(D::Error::custom)
}

pub type Handler = (String, std::rc::Rc<[Rule]>);
pub type Handlers = Vec<Handler>;

#[derive(Clone, Debug, PartialEq)]
pub struct Click {
    /// Each mod receives the link view selected by its first matching rule.
    pub handlers: Vec<(String, Value)>,
    pub native: Option<Target>,
}

enum FileView<'a> {
    Plain(&'a str),
    Uri {
        host: &'a str,
        path: &'a str,
        decoded: Option<String>,
    },
}

impl FileView<'_> {
    fn spelling(&self) -> &str {
        match self {
            Self::Plain(path) => path,
            Self::Uri { path, decoded, .. } => decoded.as_deref().unwrap_or(path),
        }
    }

    fn local_uri_file(&self) -> Option<PathBuf> {
        let Self::Uri {
            host,
            decoded: Some(decoded),
            ..
        } = self
        else {
            return None;
        };
        if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
            return None;
        }
        let path = file_url_path(decoded);
        (can_verify_handler_path(&path) && path.exists()).then_some(path)
    }

    fn payload(&self, link: &Resolved) -> Value {
        let local;
        let path = match &link.origin {
            Origin::Remote => None,
            // Guest filesystem checks already ran off the UI thread.
            Origin::Guest(path) => path.as_deref(),
            Origin::Desktop => match &link.native {
                Some(Target::File(path)) => Some(path.as_path()),
                _ => {
                    local = self.local_uri_file();
                    local.as_deref()
                }
            },
        };
        let mut payload = json!({"kind":"file","raw":link.raw,"path":path.and_then(Path::to_str)});
        if let Self::Plain(spelling) = self
            && let Some((line, column)) = place(&link.raw, spelling)
        {
            payload["line"] = line.into();
            if let Some(column) = column {
                payload["column"] = column.into();
            }
        }
        payload
    }
}

impl Resolved {
    fn file_view(&self) -> Option<FileView<'_>> {
        if let Some(end) = self.path_end {
            return Some(FileView::Plain(&self.raw[..end]));
        }
        let (host, path) = handler_file_uri(&self.raw)?;
        Some(FileView::Uri {
            host,
            path,
            decoded: decode_file_url_path(path),
        })
    }

    pub fn click(self, active: &[Handler]) -> Option<Click> {
        if active.is_empty() {
            return self.native.map(native_click);
        }
        let file = self.file_view();
        let mut handlers = Vec::new();
        let mut file_link = None;
        let mut url_link = None;
        for (id, rules) in active {
            if handlers.iter().any(|(name, _)| name == id) {
                continue;
            }
            let payload = rules.iter().find_map(|rule| match rule.kind {
                Kind::Url if self.path_end.is_none() && rule.pattern.is_match(&self.raw) => Some(
                    url_link
                        .get_or_insert_with(|| json!({"kind":"url","raw":self.raw,"url":self.raw}))
                        .clone(),
                ),
                Kind::File => {
                    let view = file
                        .as_ref()
                        .filter(|view| rule.pattern.is_match(view.spelling()))?;
                    Some(file_link.get_or_insert_with(|| view.payload(&self)).clone())
                }
                Kind::Url => None,
            });
            if let Some(payload) = payload {
                handlers.push((id.clone(), payload));
            }
        }
        if handlers.is_empty() {
            return self.native.map(native_click);
        }
        // A remote file handled by a mod must not fall through to a local opener.
        let native = if self.origin == Origin::Remote && file.is_some() {
            None
        } else {
            self.native
        };
        Some(Click { handlers, native })
    }
}

pub(super) fn native_click(native: Target) -> Click {
    Click {
        handlers: Vec::new(),
        native: Some(native),
    }
}

/// Returns true when a mod handles the click and false when native opening can proceed.
pub async fn dispatch<T, F>(
    handlers: impl IntoIterator<Item = (String, T)>,
    mut call: impl FnMut(&str, T) -> F,
) -> Result<bool, (String, String)>
where
    F: std::future::Future<Output = Result<String, String>>,
{
    for (name, entry) in handlers {
        let result = call(&name, entry)
            .await
            .map_err(|error| (name.clone(), error))?;
        match result.as_str() {
            "handled" => return Ok(true),
            "pass" => {}
            _ => {
                return Err((
                    name,
                    format!("handleLink returned {result:?}; expected \"handled\" or \"pass\""),
                ));
            }
        }
    }
    Ok(false)
}
