use super::{
    FIELDS,
    capabilities::{DATA_DIR_PLACEHOLDER, PLUGIN_DIR_PLACEHOLDER},
};
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq)]
pub struct ManifestError {
    pub(super) path: Option<PathBuf>,
    pub(super) problem: ManifestProblem,
}

impl ManifestError {
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn problem(&self) -> &ManifestProblem {
        &self.problem
    }
}

impl From<ManifestProblem> for ManifestError {
    fn from(problem: ManifestProblem) -> Self {
        Self {
            path: None,
            problem,
        }
    }
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.path {
            Some(path) => write!(f, "{}: {}", path.display(), self.problem),
            None => self.problem.fmt(f),
        }
    }
}

impl std::error::Error for ManifestError {}

#[derive(Debug, PartialEq)]
pub enum ManifestProblem {
    Unreadable(String),
    NotJson(String),
    NotAnObject(&'static str),
    MissingField(&'static str),
    EmptyField(&'static str),
    WrongType {
        field: &'static str,
        found: &'static str,
    },
    UnknownField {
        field: String,
        suggestion: Option<&'static str>,
    },
    InvalidId {
        id: String,
        reason: String,
    },
    InvalidVersion(String),
    InvalidShellVersion(String),
    IncompatibleShellVersion {
        required: String,
        runtime: String,
    },
    InvalidEntry(String),
    UnknownPlaceholder {
        field: String,
        placeholder: String,
    },
    Capabilities(String),
    Dependencies(String),
}

fn field_expectation(field: &str) -> &'static str {
    match field {
        "id" => {
            "a reverse-DNS identifier such as \"com.example.inbox\"; it is also the plugin's namespace for panels, storage and permissions"
        }
        "name" => {
            "a human-readable name such as \"Inbox\", shown in menus and in the permission prompt"
        }
        "version" => "the plugin's own semantic version such as \"1.2.0\"",
        "shell-version" => "the oldest compatible gpui-shell semantic version, such as \"0.1.0\"",
        "entry" => {
            "the module to evaluate at load, such as \"main.js\", relative to the plugin directory"
        }
        _ => "a value",
    }
}

impl std::fmt::Display for ManifestProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ManifestProblem::Unreadable(error) => {
                write!(f, "cannot read the manifest: {error}")
            }
            ManifestProblem::NotJson(error) => {
                write!(f, "the manifest is not valid JSON: {error}")
            }
            ManifestProblem::NotAnObject(found) => write!(
                f,
                "the manifest must be a JSON object with the fields {}, found {found}",
                FIELDS.join(", ")
            ),
            ManifestProblem::MissingField(field) => write!(
                f,
                "missing field `{field}`: expected {}",
                field_expectation(field)
            ),
            ManifestProblem::EmptyField(field) => write!(
                f,
                "field `{field}` is empty: expected {}",
                field_expectation(field)
            ),
            ManifestProblem::WrongType { field, found } => write!(
                f,
                "field `{field}` must be a string, found {found}: expected {}",
                field_expectation(field)
            ),
            ManifestProblem::UnknownField { field, suggestion } => {
                write!(f, "unknown field `{field}`")?;
                if let Some(suggestion) = suggestion {
                    write!(f, "; did you mean `{suggestion}`?")?;
                }
                write!(
                    f,
                    " A manifest has exactly the fields {}. Commands, panels, keybindings, settings and themes are registered in script, not declared here.",
                    FIELDS.join(", ")
                )
            }
            ManifestProblem::InvalidId { id, reason } => write!(
                f,
                "invalid `id` \"{id}\": {reason}; an id may contain lowercase letters, digits, `.`, `-` and `_`, because it is used verbatim as a panel name prefix (script:<id>/<panel>) and as a directory name under the user's data directory"
            ),
            ManifestProblem::InvalidVersion(version) => write!(
                f,
                "invalid `version` \"{version}\": expected a semantic version such as \"1.2.0\""
            ),
            ManifestProblem::InvalidShellVersion(version) => write!(
                f,
                "invalid `shell-version` \"{version}\": expected a semantic version such as \"0.1.0\""
            ),
            ManifestProblem::IncompatibleShellVersion { required, runtime } => write!(
                f,
                "this application requires gpui-shell {required}, but this runtime is {runtime} and is not compatible"
            ),
            ManifestProblem::InvalidEntry(entry) => write!(
                f,
                "invalid `entry` \"{entry}\": expected a path inside the plugin directory, such as \"main.js\"; an absolute path or one containing `..` is refused for the same reason an `import` of one is"
            ),
            ManifestProblem::UnknownPlaceholder { field, placeholder } => write!(
                f,
                "unknown placeholder `{placeholder}` in {field}: the manifest may use {PLUGIN_DIR_PLACEHOLDER} and {DATA_DIR_PLACEHOLDER}"
            ),
            ManifestProblem::Capabilities(error) => write!(
                f,
                "invalid `capabilities`: {error}. The block accepts fs (read, write, execute), network (hosts, http), storage, clipboard (read, write) and process (exit)"
            ),
            ManifestProblem::Dependencies(error) => write!(
                f,
                "invalid `dependencies`: {error}. Use a GitHub owner/repository shorthand or full Git URL with an optional #ref, or an object with a Git URL, exactly one non-empty `branch` or `tag`, and an optional repository-relative `entry`"
            ),
        }
    }
}
