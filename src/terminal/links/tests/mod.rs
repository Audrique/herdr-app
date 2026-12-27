use super::handlers::{Handler, native_click};
use super::uri::{
    can_verify_handler_path, decode_file_url_path, file_url_path, handler_file_uri,
    resolve_guest_url,
};
use super::*;
use serde_json::{Value, json};
mod files;
mod handlers;

fn uri_paths(path: &Path) -> (String, String) {
    let root = if cfg!(windows) { "/" } else { "" };
    let slashed = format!("{root}{}", path.to_str().unwrap().replace('\\', "/"));
    let encoded = slashed
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"/-._~:".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    (slashed, encoded)
}

fn rules(value: Value) -> std::rc::Rc<[Rule]> {
    serde_json::from_value::<Vec<Rule>>(value).unwrap().into()
}

fn native_target(link: &str, cwd: Option<&Path>) -> Option<Target> {
    resolve(link, cwd, false).native
}
