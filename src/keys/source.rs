//! One source for the native bindings and the Whistle router. A managed
//! symlink may change contents without changing its mtime or link target.
use serde_json::{Value, json};
use std::path::Path;

const TOML: &str = "keybindings.toml";
const JSON: &str = "keybindings.json";

#[derive(PartialEq)]
pub struct Source {
    name: &'static str,
    contents: Result<String, String>,
}

pub(super) struct Document {
    pub(super) name: &'static str,
    pub(super) json: Result<String, String>,
}

pub fn read() -> Option<Source> {
    read_in(&crate::workspace::app_dir())
}

fn read_in(home: &Path) -> Option<Source> {
    for name in [TOML, JSON] {
        let path = home.join(name);
        let contents = match crate::workspace::text::read(&path) {
            Ok(None) if !path.is_symlink() => continue,
            Ok(None) => Err("The shortcut symlink target is missing".into()),
            Ok(Some(text)) => Ok(text),
            Err(error) => Err(error),
        };
        return Some(Source { name, contents });
    }
    None
}

fn decode(source: &Source) -> Result<String, String> {
    let text = source.contents.as_ref().map_err(Clone::clone)?;
    if source.name == JSON {
        return Ok(text.clone());
    }
    // Redact the source line from errors shown in Desktop and its logs.
    let parsed = toml::from_str::<Value>(text).map_err(|error| {
        let line = error.span().map(|s| {
            text.as_bytes()[..s.start.min(text.len())]
                .iter()
                .filter(|&&b| b == b'\n')
                .count()
                + 1
        });
        line.map_or_else(
            || "invalid TOML".to_string(),
            |line| format!("invalid TOML at line {line}"),
        )
    })?;
    Ok(parsed.to_string())
}

impl Source {
    pub(super) fn prepare(&self) -> Document {
        Document {
            name: self.name,
            json: decode(self),
        }
    }
}

impl Document {
    // A cross-layer conflict replaces the text with its diagnostic before publication.
    pub(super) fn for_whistle(self) -> Value {
        match self.json {
            Ok(text) => json!({"file":self.name,"text":text}),
            Err(problem) => json!({"file":self.name,"problem":problem}),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn toml_accepts_comments_and_nested_control_tables_and_redacts_parse_errors() {
        let source = |text: &str| Source {
            name: TOML,
            contents: Ok(text.into()),
        };
        let text = "# shortcuts\n[desktop]\nwhistle=['ctrl-g', 'f6']\n[widgets.input]\nsubmit = ['f9']\n[review]\nnext-file=['.']\nmerge-options=[]\n";
        let result = serde_json::from_str::<Value>(&decode(&source(text)).unwrap()).unwrap();
        assert_eq!(
            result,
            json!({"desktop":{"whistle":["ctrl-g","f6"]},"widgets":{"input":{"submit":["f9"]}},"review":{"next-file":["."],"merge-options":[]}})
        );
        let error = decode(&source("[desktop]\nwhistle = private-value")).unwrap_err();
        assert_eq!(error, "invalid TOML at line 2");
    }

    #[test]
    fn an_oversized_client_file_never_enters_the_whistle_snapshot() {
        let scratch = crate::test_home();
        let home = scratch.path();
        std::fs::write(home.join(JSON), "{}").unwrap();
        std::fs::File::create(home.join(TOML))
            .unwrap()
            .set_len(crate::workspace::text::LIMIT + 1)
            .unwrap();
        let selected = read_in(home).unwrap();
        assert_eq!(selected.name, TOML);
        assert!(selected.contents.is_err());
    }

    #[test]
    fn toml_takes_precedence_until_removed_including_while_broken() {
        let scratch = crate::test_home();
        let home = scratch.path();
        let text = |file: &str| home.join(file);
        assert!(read_in(home).is_none());
        std::fs::write(text(JSON), "{}").unwrap();
        std::fs::write(text(TOML), "[review]\nnext-file=['.']").unwrap();
        assert_eq!(read_in(home).unwrap().name, TOML);
        std::fs::write(text(TOML), "[").unwrap();
        assert!(decode(&read_in(home).unwrap()).is_err());
        std::fs::remove_file(text(TOML)).unwrap();
        assert_eq!(read_in(home).unwrap().name, JSON);
    }
}
