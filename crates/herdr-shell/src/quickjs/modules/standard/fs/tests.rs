use super::{super::Namespace, Files};
use crate::{Capabilities, Policy, host::policy::test_scope, tests::TempTree};

#[test]
fn denied_reads_name_the_missing_manifest_grant() {
    let directory = TempTree::new("host");
    for (grants, path, reason) in [
        (Capabilities::new(), "items.json", "is not granted"),
        (
            Capabilities::new().read_roots([directory.path().to_path_buf()]),
            "../outside.json",
            "outside every granted read root",
        ),
    ] {
        let _scope = test_scope(Policy::new().with_capabilities(grants));
        let runtime = crate::ShellRuntime::new_isolated().unwrap();
        let error = runtime
            .with_js(|ctx| {
                ctx.globals().set("fs", Files::object(ctx)?)?;
                ctx.eval::<(), _>(format!("fs.readFile('{path}')"))
            })
            .unwrap_err()
            .to_string();
        assert!(
            error.contains(reason) && error.contains("capabilities.fs.read"),
            "{error}"
        );
    }
}

#[test]
fn misspelled_options_are_rejected_before_io() {
    let runtime = crate::ShellRuntime::new_isolated().unwrap();
    runtime
        .with_js(|ctx| ctx.globals().set("fs", Files::object(ctx)?))
        .unwrap();
    for (method, option) in [
        ("mkdir", "recursive"),
        ("readdir", "withFileTypes"),
        ("readFile", "encoding"),
    ] {
        let script = format!("fs.{method}('.', {{unknown:true}})");
        let message = runtime
            .with_js(|ctx| ctx.eval::<(), _>(script))
            .unwrap_err()
            .to_string();
        assert!(
            message.contains("unknown") && message.contains(option),
            "{message}"
        );
    }
}
