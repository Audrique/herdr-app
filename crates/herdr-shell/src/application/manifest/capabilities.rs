use super::ManifestProblem;
use crate::host::capability::{Capabilities, ExecuteGrant, HttpRequestGrant};
use schemars::JsonSchema;
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// The `capabilities` block, before it is anchored to real directories.
#[derive(Clone, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CapabilitiesFile {
    /// Filesystem and subprocess access.
    #[serde(default)]
    fs: Option<FsGrantFile>,
    /// Outbound network access, by host.
    #[serde(default)]
    network: Option<NetworkGrantFile>,
    /// Storage is scoped to this app. Declaring a network grant alone
    /// must not make an existing user's saved settings disappear.
    #[serde(default = "granted")]
    storage: bool,
    /// Clipboard access.
    #[serde(default)]
    clipboard: Option<ClipboardGrantFile>,
    /// Process-level host requests, separate from filesystem execution.
    #[serde(default)]
    process: Option<ProcessGrantFile>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FsGrantFile {
    /// Directories that may be read. `${pluginDir}` and `${dataDir}` expand to
    /// the plugin's own directory and its storage directory.
    #[serde(default)]
    read: Vec<String>,
    /// Directories that may be written.
    #[serde(default)]
    write: Vec<String>,
    /// Commands `process.run` may start.
    #[serde(default)]
    execute: Option<ExecuteFile>,
}

/// Either an allowlist of command names, or the string `"*"`.
///
/// Unrestricted execution has to be spellable — a host that cannot express it
/// pushes its users to grant a wildcard read root instead, which is worse — but
/// it is spelled differently from an allowlist so that a permission sheet can
/// show it at the severity it deserves (§19.2).
#[derive(Clone, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(untagged)]
enum ExecuteFile {
    Allowed(Vec<String>),
    Unrestricted(String),
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NetworkGrantFile {
    /// Hosts that may be reached, e.g. `api.example.com`.
    #[serde(default)]
    hosts: Vec<String>,
    /// HTTP requests constrained by host, method and URL path.
    #[serde(default)]
    http: Vec<HttpRequestGrantFile>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HttpRequestGrantFile {
    #[serde(default = "default_https_scheme")]
    scheme: String,
    host: String,
    #[serde(default)]
    port: Option<u16>,
    methods: Vec<String>,
    #[serde(default)]
    paths: Vec<String>,
    #[serde(default)]
    path_prefixes: Vec<String>,
}

fn default_https_scheme() -> String {
    "https".to_owned()
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ClipboardGrantFile {
    #[serde(default)]
    read: bool,
    #[serde(default)]
    write: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ProcessGrantFile {
    #[serde(default)]
    exit: bool,
}

pub(super) const PLUGIN_DIR_PLACEHOLDER: &str = "${pluginDir}";
pub(super) const DATA_DIR_PLACEHOLDER: &str = "${dataDir}";

fn granted() -> bool {
    true
}

/// Written out rather than derived, because a derived `Default` would ignore
/// the `serde` field defaults above — and then an absent `capabilities` block
/// and a block that merely omits `storage` would disagree about storage. They
/// have to be the same answer, or "does declaring a network host cost me my
/// settings?" depends on whether the block exists at all.
impl Default for CapabilitiesFile {
    fn default() -> Self {
        Self {
            fs: None,
            network: None,
            storage: granted(),
            clipboard: None,
            process: None,
        }
    }
}

impl CapabilitiesFile {
    pub(super) fn grant(&self, plugin_dir: &Path, data_dir: &Path) -> Capabilities {
        let fs = self.fs.clone().unwrap_or_default();
        let clipboard = self.clipboard.clone().unwrap_or_default();
        let process = self.process.clone().unwrap_or_default();
        let execute = match fs.execute {
            None => ExecuteGrant::Denied,
            Some(ExecuteFile::Unrestricted(_)) => ExecuteGrant::Unrestricted,
            Some(ExecuteFile::Allowed(commands)) => ExecuteGrant::Allowed(commands),
        };

        let network = self.network.clone().unwrap_or_default();
        Capabilities::new()
            .read_roots(expand_all(&fs.read, plugin_dir, data_dir))
            .write_roots(expand_all(&fs.write, plugin_dir, data_dir))
            .execute(execute)
            .network_hosts(network.hosts.into_iter().map(|host| host.to_lowercase()))
            .http_requests(network.http.into_iter().map(|request| {
                let mut grant = HttpRequestGrant::new(
                    request.host,
                    request.methods,
                    request.paths,
                    request.path_prefixes,
                )
                .scheme(request.scheme);
                if let Some(port) = request.port {
                    grant = grant.port(port);
                }
                grant
            }))
            .storage(self.storage)
            .clipboard_read(clipboard.read)
            .clipboard_write(clipboard.write)
            .exit(process.exit)
    }

    pub(super) fn validate_placeholders(&self) -> Result<(), ManifestProblem> {
        let Some(fs) = &self.fs else {
            return Ok(());
        };

        for (field, paths) in [("read", &fs.read), ("write", &fs.write)] {
            for path in paths {
                if let Some(placeholder) = unknown_placeholder(path) {
                    return Err(ManifestProblem::UnknownPlaceholder {
                        field: format!("capabilities.fs.{field}"),
                        placeholder,
                    });
                }
            }
        }

        Ok(())
    }

    pub(super) fn validate_network(&self) -> Result<(), ManifestProblem> {
        let Some(network) = &self.network else {
            return Ok(());
        };
        for host in network
            .hosts
            .iter()
            .chain(network.http.iter().map(|rule| &rule.host))
        {
            if host.is_empty() || host.contains("://") || host.contains('/') {
                return Err(ManifestProblem::Capabilities(format!(
                    "network host `{host}` must be a hostname without a scheme or path"
                )));
            }
        }
        for (index, rule) in network.http.iter().enumerate() {
            if !matches!(rule.scheme.as_str(), "http" | "https") {
                return Err(ManifestProblem::Capabilities(format!(
                    "network.http[{index}].scheme must be `http` or `https`"
                )));
            }
            if rule.methods.is_empty() {
                return Err(ManifestProblem::Capabilities(format!(
                    "network.http[{index}].methods must contain at least one HTTP method"
                )));
            }
            for method in &rule.methods {
                if !matches!(method.as_str(), "GET" | "POST") {
                    return Err(ManifestProblem::Capabilities(format!(
                        "network.http[{index}].methods contains invalid HTTP method `{method}`"
                    )));
                }
            }
            for (field, paths) in [
                ("paths", &rule.paths),
                ("path_prefixes", &rule.path_prefixes),
            ] {
                for path in paths {
                    if !path.starts_with('/') {
                        return Err(ManifestProblem::Capabilities(format!(
                            "network.http[{index}].{field} entry `{path}` must start with `/`"
                        )));
                    }
                }
            }
        }
        Ok(())
    }
}

fn unknown_placeholder(value: &str) -> Option<String> {
    let mut rest = value;
    while let Some(start) = rest.find("${") {
        let tail = &rest[start..];
        let end = tail.find('}')? + 1;
        let placeholder = &tail[..end];
        if placeholder != PLUGIN_DIR_PLACEHOLDER && placeholder != DATA_DIR_PLACEHOLDER {
            return Some(placeholder.to_owned());
        }
        rest = &tail[end..];
    }
    None
}

fn expand_all(paths: &[String], plugin_dir: &Path, data_dir: &Path) -> Vec<PathBuf> {
    paths
        .iter()
        .map(|path| expand(path, plugin_dir, data_dir))
        .collect()
}

fn expand(raw: &str, plugin_dir: &Path, data_dir: &Path) -> PathBuf {
    let expanded = raw
        .replace(
            PLUGIN_DIR_PLACEHOLDER,
            plugin_dir.to_string_lossy().as_ref(),
        )
        .replace(DATA_DIR_PLACEHOLDER, data_dir.to_string_lossy().as_ref());

    let path = PathBuf::from(expanded);
    if path.is_absolute() {
        path
    } else {
        plugin_dir.join(path)
    }
}
