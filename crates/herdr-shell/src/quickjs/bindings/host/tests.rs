use crate::{Capabilities, Policy, ShellRuntime, host::policy::test_scope, tests::TempTree};
use rquickjs::Value;

#[test]
fn web_storage_preserves_string_values_and_key_order() {
    let directory = TempTree::new("web-storage");
    let runtime = ShellRuntime::new_isolated().unwrap();
    let _scope = test_scope(
        Policy::new()
            .with_capabilities(Capabilities::new().storage(true))
            .with_storage_path(directory.path().join("store.json")),
    );
    runtime
        .with_js(|ctx| {
            ctx.eval::<(), _>(
                r#"
                localStorage.setItem("window", JSON.stringify({ title: "Notes" }));
                localStorage.setItem("b", 2);
                localStorage.setItem("a", 1);
                sessionStorage.setItem("b", "session");
            "#,
            )?;
            assert_eq!(
                ctx.eval::<String, _>("JSON.parse(localStorage.getItem('window')).title")?,
                "Notes"
            );
            assert_eq!(ctx.eval::<String, _>("localStorage.getItem('b')")?, "2");
            assert_eq!(ctx.eval::<u32, _>("localStorage.length")?, 3);
            assert!(
                ctx.eval::<Option<String>, _>("localStorage.getItem('missing')")?
                    .is_none()
            );
            ctx.eval::<(), _>("localStorage.removeItem('window')")?;
            assert_eq!(ctx.eval::<String, _>("localStorage.key(0)")?, "b");
            assert_eq!(ctx.eval::<String, _>("localStorage.key(1)")?, "a");
            assert!(
                ctx.eval::<Option<String>, _>("localStorage.key(2)")?
                    .is_none()
            );
            ctx.eval::<(), _>("localStorage.clear()")?;
            assert_eq!(ctx.eval::<u32, _>("localStorage.length")?, 0);
            assert_eq!(
                ctx.eval::<String, _>("sessionStorage.getItem('b')")?,
                "session"
            );
            Ok(())
        })
        .unwrap();
}

#[test]
fn grants_are_checked_separately_from_live_window_access() {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let failure = |script: &str| {
        runtime
            .with_js(|ctx| ctx.eval::<Value, _>(script).map(drop))
            .unwrap_err()
            .to_string()
    };
    let directory = TempTree::new("host");
    let _scope = test_scope(
        Policy::new()
            .with_storage_path(directory.path().join("store.json"))
            .with_capabilities(Capabilities::new().clipboard_read(true)),
    );
    for (script, expected) in [
        ("localStorage.getItem('theme')", "capabilities.storage"),
        ("localStorage.flush()", "capabilities.storage"),
        ("__clipboard_read_text()", "needs a live host call"),
        (
            "__clipboard_write_text('x')",
            "capabilities.clipboard.write",
        ),
        (
            "__open_url('https://example.com/x')",
            "needs a live host call",
        ),
    ] {
        let error = failure(script);
        assert!(error.contains(expected), "{script}: {error}");
    }
    assert!(
        runtime
            .with_js(|ctx| ctx.eval::<(), _>("sessionStorage.setItem('key',1)"))
            .is_ok()
    );
}

#[test]
fn nothing_this_module_installs_is_a_named_export() {
    for name in [
        "store",
        "log",
        "clipboard",
        "open_url",
        "read_from_clipboard",
        "write_to_clipboard",
        "localStorage",
        "sessionStorage",
    ] {
        assert_eq!(
            crate::quickjs::modules::builtins::module_exporting(name),
            None,
            "`{name}` no longer lives on a module; an export of it resolves to nothing"
        );
    }
}
