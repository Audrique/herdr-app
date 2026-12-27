use super::{ManifestProblem, validate_entry};
use schemars::JsonSchema;
use serde::Deserialize;
use std::collections::BTreeMap;

/// One JavaScript package fetched from Git before an application starts.
#[derive(Clone, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(try_from = "GitDependencyFile")]
#[schemars(with = "GitDependencyFile")]
pub struct GitDependency {
    git: String,
    branch: Option<String>,
    tag: Option<String>,
    entry: String,
    reference: Option<String>,
    package_entry: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
enum GitDependencyFile {
    Shorthand(String),
    Object(GitDependencyObject),
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GitDependencyObject {
    git: String,
    #[serde(default)]
    branch: Option<String>,
    #[serde(default)]
    tag: Option<String>,
    #[serde(default = "default_dependency_entry")]
    entry: String,
}

fn default_dependency_entry() -> String {
    "index.js".to_owned()
}

impl TryFrom<GitDependencyFile> for GitDependency {
    type Error = String;

    fn try_from(value: GitDependencyFile) -> Result<Self, Self::Error> {
        match value {
            GitDependencyFile::Object(object) => Ok(Self {
                git: object.git,
                branch: object.branch,
                tag: object.tag,
                entry: object.entry,
                reference: None,
                package_entry: false,
            }),
            GitDependencyFile::Shorthand(source) => {
                let (git, reference) = parse_git_dependency_string(&source)?;
                Ok(Self {
                    git,
                    branch: None,
                    tag: None,
                    entry: default_dependency_entry(),
                    reference,
                    package_entry: true,
                })
            }
        }
    }
}

fn parse_git_dependency_string(source: &str) -> Result<(String, Option<String>), String> {
    if source.trim() != source || source.is_empty() || source.matches('#').count() > 1 {
        return Err(
            "a string dependency must be a Git URL or GitHub owner/repository with one optional #Git ref"
                .to_owned(),
        );
    }
    let (remote, fragment) = match source.split_once('#') {
        Some((_remote, "")) => {
            return Err("a string dependency #Git ref must not be empty".to_owned());
        }
        Some((remote, reference)) => (remote, Some(reference)),
        None => (source, None),
    };
    if let Some(reference) = fragment
        && !valid_git_ref_name(reference)
    {
        return Err(format!(
            "string dependency selector `{reference}` is not a valid Git ref"
        ));
    }

    if remote.contains("://") || looks_like_scp_git_url(remote) {
        if remote.chars().any(char::is_whitespace)
            || remote.ends_with("://")
            || remote.starts_with("://")
        {
            return Err("a string dependency must contain a valid Git URL".to_owned());
        }
        return Ok((remote.to_owned(), fragment.map(str::to_owned)));
    }

    let mut components = remote.split('/');
    let owner = components.next().unwrap_or_default();
    let repository = components.next().unwrap_or_default();
    if components.next().is_some()
        || !valid_github_component(owner)
        || !valid_github_component(repository)
    {
        return Err(
            "GitHub shorthand must contain exactly owner/repository plus an optional #Git ref"
                .to_owned(),
        );
    }
    Ok((
        format!("https://github.com/{owner}/{repository}"),
        Some(fragment.unwrap_or("main").to_owned()),
    ))
}

fn looks_like_scp_git_url(remote: &str) -> bool {
    let Some((authority, path)) = remote.split_once(':') else {
        return false;
    };
    authority.contains('@') && !authority.contains('/') && path.contains('/') && !path.is_empty()
}

fn valid_github_component(component: &str) -> bool {
    !component.is_empty()
        && component != "."
        && component != ".."
        && component
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

impl GitDependency {
    pub fn git(&self) -> &str {
        &self.git
    }

    pub fn branch(&self) -> Option<&str> {
        self.branch.as_deref()
    }

    pub fn tag(&self) -> Option<&str> {
        self.tag.as_deref()
    }

    pub fn entry(&self) -> &str {
        &self.entry
    }

    pub(crate) fn reference(&self) -> Option<&str> {
        self.reference.as_deref()
    }

    pub(crate) fn uses_package_entry(&self) -> bool {
        self.package_entry
    }
}

pub(super) fn validate_dependencies(
    dependencies: &BTreeMap<String, GitDependency>,
) -> Result<(), ManifestProblem> {
    for (name, dependency) in dependencies {
        if name.is_empty()
            || name.starts_with(['.', '/'])
            || name.contains(['\\', ':'])
            || name.split('/').any(|part| part.is_empty() || part == "..")
        {
            return Err(ManifestProblem::Dependencies(format!(
                "`{name}` is not a valid bare module name"
            )));
        }
        if crate::host::modules::RESERVED_SPECIFIERS.contains(&name.as_str()) {
            return Err(ManifestProblem::Dependencies(format!(
                "`{name}` is reserved by gpui-shell and cannot name a Git dependency"
            )));
        }
        if dependency.git.trim().is_empty() {
            return Err(ManifestProblem::Dependencies(format!(
                "`{name}.git` must not be empty"
            )));
        }
        if dependency.uses_package_entry() {
            if let Some(reference) = dependency.reference()
                && !valid_git_ref_name(reference)
            {
                return Err(ManifestProblem::Dependencies(format!(
                    "`{name}` selector `{reference}` is not a valid Git ref"
                )));
            }
            continue;
        }
        let reference = match (&dependency.branch, &dependency.tag) {
            (Some(branch), None) if !branch.trim().is_empty() => branch,
            (None, Some(tag)) if !tag.trim().is_empty() => tag,
            (Some(_), Some(_)) => {
                return Err(ManifestProblem::Dependencies(format!(
                    "`{name}` must select either `branch` or `tag`, not both"
                )));
            }
            _ => {
                return Err(ManifestProblem::Dependencies(format!(
                    "`{name}` must select one non-empty `branch` or `tag`"
                )));
            }
        };
        if !valid_git_ref_name(reference) {
            return Err(ManifestProblem::Dependencies(format!(
                "`{name}` selector `{reference}` is not a valid Git ref name"
            )));
        }
        validate_entry(&dependency.entry).map_err(|_| {
            ManifestProblem::Dependencies(format!(
                "`{name}.entry` must be a path inside the Git repository"
            ))
        })?;
    }
    Ok(())
}

fn valid_git_ref_name(reference: &str) -> bool {
    reference != "@"
        && !reference.starts_with(['.', '/'])
        && !reference.ends_with(['.', '/'])
        && !reference.contains("..")
        && !reference.contains("@{")
        && !reference.contains("//")
        && !reference.chars().any(|character| {
            character.is_control()
                || character.is_whitespace()
                || matches!(character, '~' | '^' | ':' | '?' | '*' | '[' | '\\')
        })
        && reference.split('/').all(|component| {
            !component.is_empty() && !component.starts_with('.') && !component.ends_with(".lock")
        })
}
