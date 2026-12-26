mod capabilities;
mod dependencies;
mod fields;
use super::*;
use crate::tests::TempTree;
use std::path::PathBuf;

const VALID: &str = concat!(
    r#"{
    "id": "com.example.inbox",
    "name": "Inbox",
    "version": "1.2.0",
    "shell-version": ""#,
    env!("CARGO_PKG_VERSION"),
    r#"",
    "entry": "main.js",
    "capabilities": {
        "fs": {
            "read": ["${pluginDir}", "${dataDir}"],
            "write": ["${dataDir}"],
            "execute": ["git"]
        },
        "network": {
            "hosts": ["api.example.com"],
            "http": [{
                "host": "readonly.example.com",
                "methods": ["GET"],
                "paths": ["/v1/account"],
                "path_prefixes": ["/v1/quotes/"]
            }]
        },
        "storage": true,
        "clipboard": { "write": true },
        "process": { "exit": true }
    }
}"#
);

impl TempTree {
    fn plugin(&self, directory: &str, manifest: &str) -> PathBuf {
        self.write(Path::new(directory).join(MANIFEST_FILE), manifest);
        self.path().join(directory)
    }
}

#[test]
fn a_valid_manifest_reads_back_what_was_written() {
    let manifest = Manifest::parse(VALID).expect("the manifest should parse");

    assert_eq!(manifest.id(), "com.example.inbox");
    assert_eq!(manifest.name(), "Inbox");
    assert_eq!(manifest.version(), "1.2.0");
    assert_eq!(manifest.shell_version(), SHELL_VERSION);
    assert_eq!(manifest.entry(), "main.js");

    let capabilities = manifest.capabilities(Path::new("/plugins/inbox"), Path::new("/data/inbox"));
    assert!(capabilities.has_storage());
    assert!(capabilities.is_clipboard_writable());
    assert!(!capabilities.is_clipboard_readable());
    assert!(capabilities.may_exit());
}

#[test]
fn a_manifest_read_from_disk_carries_its_path() {
    let tree = TempTree::new("read");
    let root = tree.plugin("inbox", VALID);

    let manifest = Manifest::read_optional(&root)
        .expect("the manifest should parse")
        .unwrap();
    assert_eq!(manifest.id(), "com.example.inbox");

    let broken = tree.plugin("broken", "{ \"id\": \"a.b\" }");
    let error = Manifest::read_optional(&broken).expect_err("`name` is missing");
    assert_eq!(error.path(), Some(broken.join(MANIFEST_FILE).as_path()));
    assert!(error.to_string().contains(MANIFEST_FILE));
}
#[test]
fn the_manifest_is_optional_but_present_malformed_files_never_use_defaults() {
    let dir = TempTree::new("manifest");
    assert_eq!(Manifest::read_optional(dir.path()).unwrap(), None);
    dir.write(MANIFEST_FILE, "{");
    let error = Manifest::read_optional(dir.path()).unwrap_err();
    assert!(matches!(error.problem(), ManifestProblem::NotJson(_)));
}
#[test]
fn only_identity_name_and_entry_are_required_by_the_editor() {
    let schema = manifest_schema();
    let mut fields = schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap())
        .collect::<Vec<_>>();
    fields.sort_unstable();
    assert_eq!(fields, ["entry", "id", "name"]);
    assert_eq!(schema["additionalProperties"], false);
    assert!(Manifest::parse(r#"{"id":"my.view","name":"Panel","entry":"main.js"}"#).is_ok());
}
#[test]
fn the_schema_describes_every_field() {
    let schema = manifest_schema().to_string();
    for field in FIELDS {
        assert!(schema.contains(field), "the schema must mention `{field}`");
    }
    for grant in [
        "fs",
        "read",
        "write",
        "execute",
        "network",
        "hosts",
        "http",
        "scheme",
        "port",
        "methods",
        "paths",
        "path_prefixes",
        "storage",
        "clipboard",
        "process",
        "exit",
    ] {
        assert!(
            schema.contains(grant),
            "the schema must mention `{grant}` inside capabilities"
        );
    }
}
