use super::*;

fn registry() -> HostModules {
    let mut modules = HostModules::default();
    modules
        .insert(
            HostModule::new("workspace")
                .function("project_name", |_| Ok(HostValue::from("gpui-component")))
                .function("open_count", |arguments| {
                    Ok(HostValue::from(arguments.len()))
                })
                .function("echo", |arguments| Ok(arguments.value(0)?.clone()))
                .function("close", |arguments| {
                    let id = arguments.integer(0)?;
                    Err(HostError::new(format!("tab {id} is already closed")))
                }),
        )
        .unwrap();
    modules
        .insert(HostModule::new("editor").function("line_count", |_| Ok(HostValue::from(12))))
        .unwrap();
    modules
}

#[test]
fn a_registered_function_is_callable_and_returns_its_value() {
    let modules = registry();
    assert_eq!(
        modules
            .call("workspace", "project_name", &HostArguments::default())
            .unwrap(),
        HostValue::Str("gpui-component".into())
    );
    assert_eq!(
        modules
            .call(
                "workspace",
                "open_count",
                &HostArguments::new([HostValue::from(1), HostValue::from(2)])
            )
            .unwrap(),
        HostValue::Number(2.)
    );
}

#[test]
fn an_unregistered_module_reports_the_registered_ones() {
    let error = registry()
        .call("workspce", "project_name", &HostArguments::default())
        .unwrap_err();
    assert_eq!(
        error.message(),
        "unknown HostModule `workspce`; this Host registered: editor, workspace"
    );
}

#[test]
fn an_empty_registry_says_the_host_granted_nothing() {
    let error = HostModules::default()
        .call("workspace", "project_name", &HostArguments::default())
        .unwrap_err();
    assert!(
        error.message().contains("this Host registered none"),
        "an empty registry must not read like an unknown name: {}",
        error.message()
    );
    assert!(
        error.message().contains("Policy::with_host_module"),
        "the refusal must name the entry point that fixes it: {}",
        error.message()
    );
}

#[test]
fn an_unknown_function_reports_what_the_module_provides() {
    let error = registry()
        .call("editor", "line_cont", &HostArguments::default())
        .unwrap_err();
    assert_eq!(
        error.message(),
        "HostModule `editor` has no function `line_cont`; it provides: line_count"
    );
}

#[test]
fn a_failing_function_surfaces_its_message() {
    let error = registry()
        .call(
            "workspace",
            "close",
            &HostArguments::new([HostValue::from(7)]),
        )
        .unwrap_err();
    assert_eq!(error.message(), "tab 7 is already closed");
}

#[test]
fn a_mistyped_argument_names_its_position_and_what_arrived() {
    let error = registry()
        .call(
            "workspace",
            "close",
            &HostArguments::new([HostValue::from("seven")]),
        )
        .unwrap_err();
    assert_eq!(error.message(), "argument 1 must be a number, got a string");
}

#[test]
fn a_nested_value_round_trips_through_the_boundary_type() {
    let value: HostValue = HostObject::new()
        .field("name", "release")
        .field("done", true)
        .field("progress", 0.5)
        .field("owner", None::<String>)
        .field(
            "steps",
            vec![
                HostValue::from(HostObject::new().field("id", 1).field("title", "Tag")),
                HostValue::from(HostObject::new().field("id", 2).field("title", "Ship")),
            ],
        )
        .into();

    let returned = registry()
        .call("workspace", "echo", &HostArguments::new([value.clone()]))
        .unwrap();

    assert_eq!(returned, value);
    assert_eq!(
        returned.get("name").and_then(HostValue::as_str),
        Some("release")
    );
    assert!(returned.get("owner").is_some_and(HostValue::is_null));
    assert_eq!(
        returned
            .get("steps")
            .and_then(HostValue::as_array)
            .and_then(|steps| steps[1].get("title"))
            .and_then(HostValue::as_str),
        Some("Ship")
    );
}

#[test]
fn a_repeated_field_replaces_the_earlier_value_in_place() {
    let value: HostValue = HostObject::new()
        .field("id", 1)
        .field("title", "Tag")
        .field("id", 2)
        .into();

    assert_eq!(
        value,
        HostValue::Object(vec![
            ("id".into(), HostValue::Number(2.)),
            ("title".into(), HostValue::Str("Tag".into())),
        ])
    );
}

#[test]
fn registration_checks_both_the_import_name_and_its_value_declarations() {
    for name in ["path", "console"] {
        let error = crate::Policy::new()
            .with_host_module(HostModule::new(name))
            .err()
            .unwrap();
        assert!(error.message().contains("the runtime's own module names"));
        assert!(error.message().contains("websocket"));
    }
    for name in [
        "",
        "./file",
        "/file",
        "broken\"name",
        "invalid\nname",
        "back\\slash",
    ] {
        assert!(
            crate::Policy::new()
                .with_host_module(HostModule::new(name))
                .is_err(),
            "{name:?}"
        );
    }
    let builder = HostModule::new("market")
        .function("quotes", |_| Ok(HostValue::Null))
        .function("_watch", |_| Ok(HostValue::Null))
        .function("$0", |_| Ok(HostValue::Null));
    let valid = builder.clone().declarations(
        "// export function commented(): void;\n\
         export interface Quote { symbol: string }\n\
         type Row = Quote;\n\
         export function quotes(): Row[];\n\
         export declare function _watch(symbol: string): boolean;\n\
         export const $0: () => void;\n",
    );
    crate::Policy::new().with_host_module(valid).unwrap();

    let drift = builder.declarations("export function prices(): unknown[];\n");
    let error = crate::Policy::new().with_host_module(drift).err().unwrap();
    assert!(
        error
            .message()
            .contains("registered but not declared: $0, _watch, quotes"),
        "{error}"
    );
    assert!(
        error
            .message()
            .contains("declared but not registered: prices"),
        "{error}"
    );
}

#[test]
fn replacing_a_module_or_export_replaces_its_entire_contract() {
    let mut modules = registry();
    let replacement = HostModule::new("workspace")
        .cancellable_async_function("read", HostValue::Bool(false), |_| {
            Ok(async { Ok(HostValue::Null) })
        })
        .async_function("read", |_| Ok(async { Ok(HostValue::Null) }));
    modules.insert(replacement).unwrap();
    let found = modules.get("workspace").unwrap();
    assert_eq!(
        found.exports().collect::<Vec<_>>(),
        [("read", ExportKind::Async)]
    );
    let key = found.surface_key().to_string();
    let args = HostArguments::default();
    let (_work, cancelled) = modules.begin("workspace", "read", &args).unwrap();
    assert_eq!(cancelled, None);
    modules
        .insert(HostModule::new("workspace").function("read", |_| Ok(HostValue::Bool(true))))
        .unwrap();
    assert_ne!(modules.get("workspace").unwrap().surface_key(), key);
    assert!(modules.begin("workspace", "read", &args).is_err());
    assert_eq!(
        modules.call("workspace", "read", &args).unwrap(),
        HostValue::Bool(true)
    );
}

#[test]
fn a_host_function_cannot_reenter_through_a_different_mount() {
    let mut modules = HostModules::default();
    modules
        .insert(
            HostModule::new("loop")
                .function("outer", |args| {
                    registry().call("workspace", "project_name", args)
                })
                .function("inner", |_| Ok(HostValue::Null)),
        )
        .unwrap();
    let args = HostArguments::default();
    let error = modules.call("loop", "outer", &args).unwrap_err();
    assert!(
        error
            .message()
            .contains("may not call back into the script engine"),
        "{error}"
    );
    assert_eq!(
        modules.call("loop", "inner", &args).unwrap(),
        HostValue::Null
    );
}

#[test]
fn host_integer_arguments_reject_lossy_ids_and_counts() {
    for n in [
        1.01,
        f64::INFINITY,
        f64::NAN,
        9_007_199_254_740_992.,
        -1e100,
        1e100,
    ] {
        assert!(
            HostArguments::new([HostValue::Number(n)])
                .integer(0)
                .is_err(),
            "accepted {n}"
        );
    }
    let max = 9_007_199_254_740_991_i64;
    for n in [0, -1, max, -max] {
        assert_eq!(
            HostArguments::new([HostValue::Number(n as f64)])
                .integer(0)
                .unwrap(),
            n
        );
    }
}

#[test]
fn registration_rejects_an_unexportable_name_before_installation() {
    for name in [
        "",
        "2fast",
        "bad-name",
        "a.b",
        "has space",
        "class",
        "arguments",
        "await",
    ] {
        let module = HostModule::new("market").function(name, |_| Ok(HostValue::Null));
        assert!(
            crate::Policy::new().with_host_module(module).is_err(),
            "installed {name:?}"
        );
    }
}
