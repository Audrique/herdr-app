use super::{ManifestProblem, validate_entry};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// One JavaScript package fetched from Git before an application starts.
#[derive(Clone, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(try_from = "GitDependencyFile")]
#[schemars(with = "GitDependencyFile")]
pub struct GitDependency {
    git: String,
    reference: String,
    entry: Option<String>,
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
            GitDependencyFile::Shorthand(source) => {
                let (git, reference) = parse_git_dependency_string(&source)?;
                Ok(Self {
                    git,
                    reference,
                    entry: None,
                })
            }
            GitDependencyFile::Object(GitDependencyObject {
                git,
                branch,
                tag,
                entry,
            }) => {
                if git.trim().is_empty() {
                    return Err("`git` must not be empty".into());
                }
                let (namespace, selector) = match (branch, tag) {
                    (Some(branch), None) if !branch.trim().is_empty() => ("heads", branch),
                    (None, Some(tag)) if !tag.trim().is_empty() => ("tags", tag),
                    (Some(_), Some(_)) => {
                        return Err("must select either `branch` or `tag`, not both".into());
                    }
                    _ => return Err("must select one non-empty `branch` or `tag`".into()),
                };
                if !valid_git_ref_name(&selector) {
                    return Err(format!("selector `{selector}` is not a valid Git ref name"));
                }
                validate_entry(&entry)
                    .map_err(|_| "`entry` must be a path inside the Git repository")?;
                Ok(Self {
                    git,
                    reference: format!("refs/{namespace}/{selector}"),
                    entry: Some(entry),
                })
            }
        }
    }
}

fn parse_git_dependency_string(source: &str) -> Result<(String, String), String> {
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
        return Ok((remote.to_owned(), fragment.unwrap_or("HEAD").to_owned()));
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
        fragment.unwrap_or("main").to_owned(),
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

    /// The ref to fetch, including the namespace for explicit branches and tags.
    pub fn reference(&self) -> &str {
        &self.reference
    }

    /// An absent entry uses the package's own main module.
    pub fn entry(&self) -> Option<&str> {
        self.entry.as_deref()
    }
}

pub(super) fn parse_dependencies(
    value: Option<&Value>,
) -> Result<BTreeMap<String, GitDependency>, ManifestProblem> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Ok(BTreeMap::new());
    };
    let object = value
        .as_object()
        .ok_or_else(|| ManifestProblem::Dependencies("expected an object".into()))?;
    let mut dependencies = BTreeMap::new();
    for (name, spec) in object {
        if name.starts_with('.')
            || name.contains(['\\', ':'])
            || name.split('/').any(|part| matches!(part, "" | "." | ".."))
            || name.chars().any(char::is_control)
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
        let dependency = GitDependency::deserialize(spec)
            .map_err(|error| ManifestProblem::Dependencies(format!("`{name}` {error}")))?;
        dependencies.insert(name.clone(), dependency);
    }
    Ok(dependencies)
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
