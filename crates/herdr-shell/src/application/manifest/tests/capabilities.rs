use super::*;
use crate::host::capability::ExecuteGrant;
#[test]
fn capabilities_become_a_real_grant() {
    let manifest = Manifest::parse(VALID).expect("the manifest should parse");
    // Real directories, because a grant is an open handle now: the
    // placeholders still resolve to paths, but a path is only half of one.
    let temp = crate::tests::TempTree::new("grant");
    let base = temp.path();
    let plugin_dir = base.join("plugins/inbox");
    let data_dir = base.join("data/inbox");
    std::fs::create_dir_all(&plugin_dir).expect("a plugin directory");
    std::fs::create_dir_all(&data_dir).expect("a data directory");
    let capabilities = manifest.capabilities(&plugin_dir, &data_dir);

    assert_eq!(
        capabilities.execute_grant(),
        &ExecuteGrant::Allowed(vec!["git".to_owned()])
    );
    assert!(capabilities.may_run("git"));
    assert!(!capabilities.may_run("curl"));
    assert!(capabilities.may_reach("api.example.com"));
    assert!(!capabilities.may_reach("evil.example.com"));
    assert!(capabilities.may_request("https", "readonly.example.com", None, "GET", "/v1/account"));
    assert!(capabilities.may_request(
        "https",
        "readonly.example.com",
        None,
        "GET",
        "/v1/quotes/AAPL.US"
    ));
    assert!(!capabilities.may_request(
        "https",
        "readonly.example.com",
        None,
        "POST",
        "/v1/account"
    ));

    // The placeholders are the only way a manifest can name a directory it
    // does not know the path of.
    assert_eq!(
        capabilities
            .open(Path::new("main.js"), crate::host::capability::Access::Read)
            .expect("the plugin directory should be readable")
            .path(),
        Path::new("main.js")
    );
    assert_eq!(
        capabilities
            .open(
                &data_dir.join("items.json"),
                crate::host::capability::Access::Write
            )
            .expect("the data directory should be writable")
            .path(),
        Path::new("items.json")
    );
    assert!(
        capabilities
            .open(
                Path::new("/etc/passwd"),
                crate::host::capability::Access::Read
            )
            .is_err()
    );
}

/// Everything that reaches outside the application is denied; its own
/// storage is not, on the same reasoning a browser gives every origin a
/// `localStorage` without asking.
#[test]
fn an_absent_capabilities_block_grants_nothing_but_storage() {
    let manifest =
        Manifest::parse(r#"{"id": "a.b", "name": "B", "version": "0.1.0", "entry": "main.js"}"#)
            .expect("capabilities may be omitted");

    let capabilities = manifest.capabilities(Path::new("/plugins/b"), Path::new("/data/b"));
    assert!(capabilities.has_storage());
    assert!(!capabilities.has_read_access());
    assert!(!capabilities.has_write_access());
    assert_eq!(capabilities.execute_grant(), &ExecuteGrant::Denied);
}

/// The point of keeping storage a capability rather than making it ambient
/// like `sessionStorage`: a host running code it does not trust can still
/// refuse, and refusing has to actually work.
#[test]
fn a_manifest_may_still_refuse_storage() {
    let manifest = Manifest::parse(
        r#"{"id": "a.b", "name": "B", "version": "0.1.0",
            "entry": "main.js", "capabilities": {"storage": false}}"#,
    )
    .expect("storage may be declined");

    assert!(
        !manifest
            .capabilities(Path::new("/plugins/b"), Path::new("/data/b"))
            .has_storage()
    );
}

/// The trap this default exists to close: declaring one unrelated grant
/// must not silently cost an application its settings.
#[test]
fn declaring_another_grant_does_not_cost_an_application_its_storage() {
    let manifest = Manifest::parse(
        r#"{"id": "a.b", "name": "B", "version": "0.1.0",
            "entry": "main.js", "capabilities": {"network": {"hosts": ["example.com"]}}}"#,
    )
    .expect("a network grant is legal on its own");

    assert!(
        manifest
            .capabilities(Path::new("/plugins/b"), Path::new("/data/b"))
            .has_storage()
    );
}

#[test]
fn a_typo_in_capabilities_is_refused_rather_than_granting_nothing() {
    let source = VALID.replacen("\"capabilities\"", "\"capabilites\"", 1);
    let error = Manifest::parse(&source).expect_err("an unknown field is not accepted");

    assert_eq!(
        error.problem(),
        &ManifestProblem::UnknownField {
            field: "capabilites".to_owned(),
            suggestion: Some("capabilities"),
        }
    );
    let message = error.to_string();
    assert!(
        message.contains("did you mean `capabilities`?"),
        "{message}"
    );
}

#[test]
fn a_typo_inside_the_capabilities_block_is_refused_too() {
    let source = VALID.replacen("\"network\"", "\"netwrok\"", 1);
    let error = Manifest::parse(&source).expect_err("an unknown grant is not accepted");

    let message = error.to_string();
    assert!(message.contains("netwrok"), "{message}");
    assert!(message.contains("invalid `capabilities`"), "{message}");
}

#[test]
fn malformed_http_grants_are_rejected_at_manifest_parse_time() {
    for (needle, replacement, expected) in [
        (
            "api.example.com",
            "https://api.example.com",
            "without a scheme",
        ),
        ("GET", "GETT", "invalid HTTP method"),
        ("/v1/account", "v1/account", "must start with `/`"),
    ] {
        let source = VALID.replacen(needle, replacement, 1);
        let error = Manifest::parse(&source).expect_err("invalid grant must fail fast");
        assert!(error.to_string().contains(expected), "{error}");
    }

    let source = VALID.replacen(
        "\"host\": \"readonly.example.com\"",
        "\"scheme\": \"ftp\", \"host\": \"readonly.example.com\"",
        1,
    );
    let error = Manifest::parse(&source).expect_err("invalid scheme must fail fast");
    assert!(error.to_string().contains("must be `http` or `https`"));
}

#[test]
fn an_unexpanded_placeholder_is_caught_before_it_becomes_a_directory() {
    let source = VALID.replacen("${dataDir}", "${homeDir}", 1);
    let error = Manifest::parse(&source).expect_err("`${homeDir}` does not exist");
    assert_eq!(
        error.problem(),
        &ManifestProblem::UnknownPlaceholder {
            field: "capabilities.fs.read".to_owned(),
            placeholder: "${homeDir}".to_owned(),
        }
    );
}

#[test]
fn an_unrestricted_execute_grant_is_spelled_differently_from_an_allowlist() {
    let source = VALID.replacen("[\"git\"]", "\"*\"", 1);
    let manifest = Manifest::parse(&source).expect("`*` is a valid execute grant");
    let capabilities = manifest.capabilities(Path::new("/plugins/a"), Path::new("/data/a"));
    assert_eq!(capabilities.execute_grant(), &ExecuteGrant::Unrestricted);
    assert!(capabilities.may_run("anything"));
}
