use super::{HostError, RESERVED_SPECIFIERS, list};
use std::collections::BTreeSet;
use std::fmt::Write as _;

pub(super) fn check<'a>(
    module: &str,
    exports: impl Iterator<Item = &'a str>,
    declarations: Option<&str>,
) -> Result<(), HostError> {
    if RESERVED_SPECIFIERS.contains(&module) {
        return Err(HostError::new(format!(
            "`{module}` is one of the runtime's own module names and cannot be registered. The reserved names are: {}",
            list(RESERVED_SPECIFIERS)
        )));
    }
    if module.is_empty()
        || module.starts_with(['.', '/'])
        || module.contains(['"', '\\'])
        || module.chars().any(char::is_control)
    {
        return Err(HostError::new(format!(
            "HostModule `{module}` needs a bare module name"
        )));
    }
    let names: BTreeSet<_> = exports.collect();
    if let Some(name) = names.iter().find(|name| !is_identifier(name)) {
        return Err(HostError::new(format!(
            "HostModule `{module}` export `{name}` is not a JavaScript identifier"
        )));
    }
    let Some(source) = declarations else {
        return Ok(());
    };
    // Only named value declarations are part of the native contract.
    let declared: BTreeSet<_> = source
        .lines()
        .filter_map(|line| {
            let line = line.trim_start();
            let rest = line
                .strip_prefix("export function ")
                .or_else(|| line.strip_prefix("export declare function "))
                .or_else(|| line.strip_prefix("export const "))?;
            Some(
                rest.split(|c: char| !identifier_char(c))
                    .next()
                    .unwrap_or_default(),
            )
        })
        .collect();
    if names == declared {
        return Ok(());
    }
    let mut message =
        format!("HostModule `{module}` declares a different set of exports than it registers");
    for (difference, reason) in [
        (names.difference(&declared), "registered but not declared"),
        (declared.difference(&names), "declared but not registered"),
    ] {
        let missing: Vec<_> = difference.copied().collect();
        if !missing.is_empty() {
            let _ = write!(message, "; {reason}: {}", list(&missing));
        }
    }
    Err(HostError::new(message))
}

fn identifier_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '$')
}

// The generated TypeScript declarations bind these names in strict modules.
fn is_identifier(name: &str) -> bool {
    const RESERVED: &[&str] = &[
        "arguments",
        "await",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "debugger",
        "default",
        "delete",
        "do",
        "else",
        "enum",
        "eval",
        "export",
        "extends",
        "false",
        "finally",
        "for",
        "function",
        "if",
        "implements",
        "import",
        "in",
        "instanceof",
        "interface",
        "let",
        "new",
        "null",
        "package",
        "private",
        "protected",
        "public",
        "return",
        "static",
        "super",
        "switch",
        "this",
        "throw",
        "true",
        "try",
        "typeof",
        "var",
        "void",
        "while",
        "with",
        "yield",
    ];
    name.chars()
        .next()
        .is_some_and(|first| !first.is_ascii_digit())
        && name.chars().all(identifier_char)
        && !RESERVED.contains(&name)
}
