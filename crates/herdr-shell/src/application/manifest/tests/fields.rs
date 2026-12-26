use super::*;
#[test]
fn shell_version_is_declared_in_the_manifest_before_script_runs() {
    let manifest =
        Manifest::parse(VALID).expect("the runtime version belongs in inert manifest metadata");
    assert_eq!(manifest.shell_version(), SHELL_VERSION);
}

fn without(field: &str) -> String {
    let mut fields: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(VALID).unwrap();
    fields
        .remove(field)
        .expect("fixture should contain the field");
    serde_json::to_string(&fields).unwrap()
}

#[test]
fn an_omitted_shell_version_accepts_the_current_runtime() {
    let manifest = Manifest::parse(&without("shell-version")).unwrap();
    assert_eq!(manifest.shell_version(), SHELL_VERSION);
}

#[test]
fn an_omitted_application_version_is_reported_as_unknown() {
    let manifest = Manifest::parse(&without("version")).unwrap();
    assert_eq!(manifest.version(), "unknown");
}

#[test]
fn each_missing_field_names_itself() {
    for field in ["id", "name", "entry"] {
        let source = without(field);
        let error = Manifest::parse(&source).expect_err("the field is required");
        assert_eq!(error.problem(), &ManifestProblem::MissingField(field));

        let message = error.to_string();
        assert!(
            message.contains(&format!("`{field}`")),
            "the message must name the field: {message}"
        );
        assert!(
            message.contains("expected"),
            "the message must say what was expected: {message}"
        );
    }
}

#[test]
fn a_field_of_the_wrong_type_says_which_and_what() {
    let error =
        Manifest::parse(r#"{"id": "a.b", "name": 7, "version": "0.1.0", "entry": "main.js"}"#)
            .expect_err("a numeric name is not a name");

    assert_eq!(
        error.problem(),
        &ManifestProblem::WrongType {
            field: "name",
            found: "a number"
        }
    );
    assert!(error.to_string().contains("must be a string"));
}

#[test]
fn a_contribution_declared_in_the_manifest_is_refused() {
    // The rule the manifest exists to hold: contributions live in script.
    let source = VALID.replacen("\"name\"", "\"contributes\"", 1);
    let error = Manifest::parse(&source).expect_err("`contributes` is not a field");

    let message = error.to_string();
    assert!(message.contains("registered in script"), "{message}");
}

#[test]
fn an_id_that_could_leave_its_data_directory_is_refused() {
    for id in [
        "../escape",
        "com.Example.Inbox",
        "a/b",
        "..",
        ".hidden",
        "inbox.",
    ] {
        let source = VALID.replacen("com.example.inbox", id, 1);
        assert!(
            Manifest::parse(&source).is_err(),
            "`{id}` must be refused: it becomes a directory name and a panel prefix"
        );
    }
}

#[test]
fn an_invalid_id_explains_the_rule() {
    let source = VALID.replacen("com.example.inbox", "../escape", 1);
    let error = Manifest::parse(&source).expect_err("an id may not contain a separator");
    assert!(matches!(error.problem(), ManifestProblem::InvalidId { .. }));
    assert!(error.to_string().contains("script:<id>/<panel>"));
}

#[test]
fn a_version_must_be_comparable() {
    let source = VALID.replacen("\"1.2.0\"", "\"latest\"", 1);
    let error = Manifest::parse(&source).expect_err("`latest` is not a version");
    assert_eq!(
        error.problem(),
        &ManifestProblem::InvalidVersion("latest".to_owned())
    );

    for version in ["1.2.0", "0.0.1", "1.2.0-beta.1", "2.0.0+build.5"] {
        let source = VALID.replacen("\"1.2.0\"", &format!("\"{version}\""), 1);
        assert!(Manifest::parse(&source).is_ok(), "`{version}` should parse");
    }
}

#[test]
fn an_entry_outside_the_plugin_directory_is_refused() {
    let source = VALID.replacen("\"main.js\"", "\"../../etc/main.js\"", 1);
    let error = Manifest::parse(&source).expect_err("an entry may not escape");
    assert!(matches!(error.problem(), ManifestProblem::InvalidEntry(_)));
}

#[test]
fn incompatible_shell_versions_are_rejected_before_loading() {
    let runtime = Version::parse(SHELL_VERSION).expect("the crate version is semantic");
    let next_minor = Version::new(runtime.major, runtime.minor + 1, 0);
    let next_major = Version::new(runtime.major + 1, 0, 0);
    for required in [next_minor, next_major] {
        let source = VALID.replacen(
            &format!("\"{SHELL_VERSION}\""),
            &format!("\"{required}\""),
            1,
        );
        let error = Manifest::parse(&source).expect_err("incompatible shell version");
        assert!(
            matches!(
                error.problem(),
                ManifestProblem::IncompatibleShellVersion { .. }
            ),
            "{error}"
        );
    }
}

#[test]
fn an_older_minimum_runtime_version_is_accepted() {
    let source = r#"{"id":"my.view","name":"Panel","entry":"main.js","shell-version":"0.0.0"}"#;
    let manifest = Manifest::parse(source).unwrap();
    assert_eq!(manifest.shell_version(), "0.0.0");
}

#[test]
fn malformed_shell_versions_are_errors_not_panics() {
    for required in ["0.1.0-", "00.1.0", "0.1.184467440737095516160", "latest"] {
        let source = VALID.replacen(
            &format!("\"{SHELL_VERSION}\""),
            &format!("\"{required}\""),
            1,
        );
        let error = Manifest::parse(&source).expect_err("invalid semantic version");
        assert_eq!(
            error.problem(),
            &ManifestProblem::InvalidShellVersion(required.to_owned())
        );
    }
}
