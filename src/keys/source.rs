//! One source for the native bindings and the Whistle router. A managed
//! symlink may change contents without changing its mtime or link target.
use serde_json::{Value, json};
use std::path::Path;
use std::sync::RwLock;

const TOML: &str = "keybindings.toml";
const JSON: &str = "keybindings.json";

#[derive(PartialEq)]
pub struct Source {
    name: &'static str,
    contents: Result<String, String>,
}

pub struct Document {
    pub(super) name: &'static str,
    pub(super) json: Result<String, String>,
}

// Only the managed anchor reads this snapshot. Never persist the source
// in shared.json or expose it in the public shortcut guide.
static CURRENT: RwLock<Option<Value>> = RwLock::new(None);

pub fn snapshot() -> Option<Value> {
    CURRENT.read().unwrap().clone()
}

pub fn read() -> Option<Source> {
    read_in(&crate::workspace::app_dir())
}

fn read_in(home: &Path) -> Option<Source> {
    for name in [TOML, JSON] {
        let path = home.join(name);
        let contents = match std::fs::read_to_string(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !path.is_symlink() => continue,
            result => result.map_err(|error| error.to_string()),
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

pub fn prepare(source: Option<&Source>) -> Option<Document> {
    source.map(|source| Document {
        name: source.name,
        json: decode(source),
    })
}

// Publish only after checking for conflicts that affect both layers.
pub fn publish(document: Option<&Document>) {
    *CURRENT.write().unwrap() = document.map(|doc| match &doc.json {
        Ok(text) => json!({"file": doc.name, "text": text}),
        Err(problem) => json!({"file": doc.name, "problem": problem}),
    });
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
    fn toml_takes_precedence_until_removed_including_while_broken() {
        let dir = std::env::temp_dir().join(format!(
            "herdr-source-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let home = dir.as_path();
        let text = |file: &str| home.join(file);
        assert!(read_in(home).is_none());
        std::fs::write(text(JSON), "{}").unwrap();
        std::fs::write(text(TOML), "[review]\nnext-file=['.']").unwrap();
        assert_eq!(read_in(home).unwrap().name, TOML);
        std::fs::write(text(TOML), "[").unwrap();
        assert!(decode(&read_in(home).unwrap()).is_err());
        std::fs::remove_file(text(TOML)).unwrap();
        assert_eq!(read_in(home).unwrap().name, JSON);
        std::fs::remove_file(text(JSON)).unwrap();
        std::fs::remove_dir(home).unwrap();
    }
}
