//! Read gpui-shell.json without executing a script or approving its requests.
mod capabilities;
mod dependency;
mod error;
#[cfg(test)]
mod tests;

use crate::host::capability::Capabilities;
use capabilities::CapabilitiesFile;
pub use dependency::GitDependency;
use dependency::validate_dependencies;
pub use error::{ManifestError, ManifestProblem};
use schemars::JsonSchema;
use semver::Version;
use std::{collections::BTreeMap, path::Path};

pub const SHELL_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const MANIFEST_FILE: &str = "gpui-shell.json";

/// Editor schema. The parser also validates paths, versions and grants.
pub fn manifest_schema() -> serde_json::Value {
    schemars::schema_for!(Manifest).to_value()
}

#[derive(Clone, Debug, PartialEq, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct Manifest {
    id: String,
    name: String,
    #[schemars(with = "Option<String>")]
    version: String,
    #[schemars(rename = "shell-version", with = "Option<String>")]
    shell_version: String,
    entry: String,
    #[schemars(with = "Option<BTreeMap<String, GitDependency>>")]
    dependencies: BTreeMap<String, GitDependency>,
    #[schemars(with = "Option<CapabilitiesFile>")]
    capabilities: CapabilitiesFile,
}

impl Manifest {
    pub fn parse(source: &str) -> Result<Self, ManifestError> {
        Self::parse_inner(source).map_err(ManifestError::from)
    }

    pub fn read_optional(directory: &Path) -> Result<Option<Self>, ManifestError> {
        let path = directory.join(MANIFEST_FILE);
        match std::fs::read_to_string(&path) {
            Ok(source) => Self::parse_inner(&source).map(Some),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(ManifestProblem::Unreadable(error.to_string())),
        }
        .map_err(|problem| ManifestError {
            path: Some(path),
            problem,
        })
    }

    fn parse_inner(source: &str) -> Result<Self, ManifestProblem> {
        let value: serde_json::Value = serde_json::from_str(source)
            .map_err(|error| ManifestProblem::NotJson(error.to_string()))?;

        let serde_json::Value::Object(fields) = value else {
            return Err(ManifestProblem::NotAnObject(json_type_of(&value)));
        };

        // Report a misspelling before reporting the field it was meant to supply.
        for field in fields.keys() {
            if !FIELDS.contains(&field.as_str()) {
                return Err(ManifestProblem::UnknownField {
                    field: field.clone(),
                    suggestion: nearest_field(field),
                });
            }
        }

        let id = string_field(&fields, "id")?;
        validate_id(&id)?;
        let name = string_field(&fields, "name")?;
        let version = match fields.get("version") {
            None | Some(serde_json::Value::Null) => "unknown".to_owned(),
            Some(_) => {
                let version = string_field(&fields, "version")?;
                validate_version(&version)?;
                version
            }
        };
        let shell_version = match fields.get("shell-version") {
            None | Some(serde_json::Value::Null) => SHELL_VERSION.to_owned(),
            Some(_) => {
                let shell_version = string_field(&fields, "shell-version")?;
                validate_shell_version(&shell_version)?;
                shell_version
            }
        };
        let entry = string_field(&fields, "entry")?;
        validate_entry(&entry)?;
        let dependencies = match fields.get("dependencies") {
            None | Some(serde_json::Value::Null) => BTreeMap::new(),
            Some(value) => serde_json::from_value::<BTreeMap<String, GitDependency>>(value.clone())
                .map_err(|error| ManifestProblem::Dependencies(error.to_string()))?,
        };
        validate_dependencies(&dependencies)?;

        let capabilities = match fields.get("capabilities") {
            None | Some(serde_json::Value::Null) => CapabilitiesFile::default(),
            Some(value) => serde_json::from_value(value.clone())
                .map_err(|error| ManifestProblem::Capabilities(error.to_string()))?,
        };
        capabilities.validate_placeholders()?;
        capabilities.validate_network()?;

        Ok(Self {
            id,
            name,
            version,
            shell_version,
            entry,
            dependencies,
            capabilities,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn shell_version(&self) -> &str {
        &self.shell_version
    }

    pub fn entry(&self) -> &str {
        &self.entry
    }

    pub fn dependencies(&self) -> &BTreeMap<String, GitDependency> {
        &self.dependencies
    }

    /// Resolve requested grants against host-selected directories. Reading a
    /// manifest alone never gives the running script those permissions.
    pub fn capabilities(&self, plugin_dir: &Path, data_dir: &Path) -> Capabilities {
        self.capabilities.grant(plugin_dir, data_dir)
    }
}

const FIELDS: [&str; 7] = [
    "id",
    "name",
    "version",
    "shell-version",
    "entry",
    "dependencies",
    "capabilities",
];

fn string_field(
    fields: &serde_json::Map<String, serde_json::Value>,
    field: &'static str,
) -> Result<String, ManifestProblem> {
    match fields.get(field) {
        None | Some(serde_json::Value::Null) => Err(ManifestProblem::MissingField(field)),
        Some(serde_json::Value::String(value)) if value.trim().is_empty() => {
            Err(ManifestProblem::EmptyField(field))
        }
        Some(serde_json::Value::String(value)) => Ok(value.clone()),
        Some(other) => Err(ManifestProblem::WrongType {
            field,
            found: json_type_of(other),
        }),
    }
}

fn validate_id(id: &str) -> Result<(), ManifestProblem> {
    if let Some(character) = id
        .chars()
        .find(|character| !matches!(character, 'a'..='z' | '0'..='9' | '.' | '-' | '_'))
    {
        return Err(ManifestProblem::InvalidId {
            id: id.to_owned(),
            reason: format!("`{character}` is not allowed"),
        });
    }

    let bounded_by_separator =
        |value: &str| value.starts_with(['.', '-', '_']) || value.ends_with(['.', '-', '_']);
    if bounded_by_separator(id) || id.contains("..") {
        return Err(ManifestProblem::InvalidId {
            id: id.to_owned(),
            reason: "it must begin and end with a letter or a digit".to_owned(),
        });
    }

    Ok(())
}

fn validate_version(version: &str) -> Result<(), ManifestProblem> {
    Version::parse(version)
        .map(|_| ())
        .map_err(|_| ManifestProblem::InvalidVersion(version.to_owned()))
}

fn validate_shell_version(version: &str) -> Result<(), ManifestProblem> {
    let required = Version::parse(version)
        .map_err(|_| ManifestProblem::InvalidShellVersion(version.to_owned()))?;
    let runtime = Version::parse(SHELL_VERSION).expect("the crate version is semantic");

    if runtime >= required {
        Ok(())
    } else {
        Err(ManifestProblem::IncompatibleShellVersion {
            required: version.to_owned(),
            runtime: SHELL_VERSION.to_owned(),
        })
    }
}

fn validate_entry(entry: &str) -> Result<(), ManifestProblem> {
    let path = Path::new(entry);
    let escapes = path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
        || entry.starts_with('\\')
        || entry.contains(':');

    if escapes {
        Err(ManifestProblem::InvalidEntry(entry.to_owned()))
    } else {
        Ok(())
    }
}

fn json_type_of(value: &serde_json::Value) -> &'static str {
    match value {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "a boolean",
        serde_json::Value::Number(_) => "a number",
        serde_json::Value::String(_) => "a string",
        serde_json::Value::Array(_) => "an array",
        serde_json::Value::Object(_) => "an object",
    }
}

fn nearest_field(unknown: &str) -> Option<&'static str> {
    FIELDS
        .iter()
        .map(|field| (edit_distance(field, unknown), *field))
        .filter(|(distance, _)| *distance <= 3)
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, field)| field)
}

fn edit_distance(left: &str, right: &str) -> usize {
    let right: Vec<char> = right.chars().collect();
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    let mut current = vec![0; right.len() + 1];

    for (row, left_character) in left.chars().enumerate() {
        current[0] = row + 1;
        for (column, right_character) in right.iter().enumerate() {
            let substitution = usize::from(left_character != *right_character);
            current[column + 1] = (previous[column] + substitution)
                .min(previous[column + 1] + 1)
                .min(current[column] + 1);
        }
        std::mem::swap(&mut previous, &mut current);
    }

    previous[right.len()]
}
