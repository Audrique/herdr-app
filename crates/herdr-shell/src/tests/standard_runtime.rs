use crate::{Policy, ShellRuntime, tests::window::Probe};
use gpui::TestAppContext;

const PURE_MODULES: &str = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";
import { Buffer } from "buffer";
import path from "path";
import { URL } from "url";
import { deflateSync, inflateSync } from "zlib";
import { createHash } from "crypto";

export default class Probe extends View {
  render(cx) {
    const input = Buffer.from("shell", "utf8");
    const compressed = deflateSync(input);
    const inflated = inflateSync(compressed).toString("utf8");
    const digest = createHash("sha256").update(input).digest("hex");
    const url = new URL("https://example.com/a?b=1");
    return v_flex().child([
      input.toString("hex"),
      path.join("a", "b"),
      url.hostname,
      inflated,
      digest,
    ].join("|"));
  }
}
"#;

#[gpui::test]
fn llrt_pure_modules_execute_inside_the_shell_runtime(cx: &mut TestAppContext) {
    let rendered = Probe::new(cx, "standard-runtime.js", PURE_MODULES, Policy::new()).draw();
    let joined_path = format!("a{}b", std::path::MAIN_SEPARATOR);
    let expected = format!(
        "7368656c6c|{joined_path}|example.com|shell|\
         ce635c4eabff5e4f56dba8fb1e39ca235530aa2b6b18533eef1af3862016c577"
    );
    assert!(
        rendered.contains(&expected),
        "unexpected Standard Runtime result: {rendered}"
    );
}

#[test]
fn standard_modules_keep_their_own_import_paths() {
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    for (name, source, reason) in [
        (
            "node-prefix.js",
            r#"import { Buffer } from "node:buffer"; export default Buffer;"#,
            "node:buffer",
        ),
        (
            "callback-fs.js",
            r#"import fs from "fs"; export default fs;"#,
            "fs",
        ),
        (
            "old-host-exports.js",
            r#"import { div, fs, process } from "gpui-kit"; export default fs || process;"#,
            "not find",
        ),
    ] {
        let error = runtime
            .load_source(name, source)
            .expect_err("unsupported import");
        assert!(
            error.to_string().to_ascii_lowercase().contains(reason),
            "{name}: {error:#}"
        );
    }
}

#[gpui::test]
fn safe_host_standard_modules_replace_the_old_gpui_exports(cx: &mut TestAppContext) {
    let source = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";
import console from "console";
import fs, { readFile } from "fs/promises";
import net, { connect } from "net";
import os, { arch } from "os";
import process, { nextTick } from "process";

export default class Probe extends View {
  render(cx) {
    console.log("standard runtime", os.platform());
    return v_flex().child([
      fs.readFile === readFile && net.connect === connect &&
        os.arch === arch && process.nextTick === nextTick,
      typeof process.run,
      typeof process.cwd,
      typeof process.env,
      typeof os.homedir,
      typeof os.tmpdir,
    ].join("|"));
  }
}

"#;
    let rendered = Probe::new(cx, "host-standard.js", source, Policy::new()).draw();
    assert!(
        rendered.contains("true|function|undefined|undefined|undefined|undefined"),
        "{rendered}"
    );
}

#[gpui::test]
fn oversized_native_arguments_fail_before_reading_any_elements(cx: &mut TestAppContext) {
    let source = r#"
import { div, View } from "gpui-kit";
export default class Probe extends View {
  init(_, cx) {
    const keys = new Array(10001);
    Object.defineProperty(keys, "0", { get() { throw new Error("read key"); } });
    try { cx.bind_keys(keys); } catch (error) { this.error = error.message; }
  }
  render() { return div().child(this.error); }
}
"#;
    let rendered = Probe::new(cx, "oversized-keys.js", source, Policy::new()).draw();
    assert!(rendered.contains("10000-item bridge limit"), "{rendered}");
}

#[gpui::test]
fn synchronous_unawaited_host_calls_hit_the_runtime_task_limit(cx: &mut TestAppContext) {
    let source = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Probe extends View {
  init(_props, cx) {
    this.state = "unlimited";
    for (let index = 0; index < 2000; index += 1) {
      try {
        cx.sleep(60000);
      } catch (error) {
        this.state = `limited:${error.message}`;
        break;
      }
    }
  }
  render(cx) { return v_flex().child(this.state); }
}
"#;
    let rendered = Probe::new(cx, "host-task-limit.js", source, Policy::new()).draw();
    assert!(
        rendered.contains("limited:") && rendered.contains("outstanding host task limit"),
        "synchronous calls must be stopped by a per-runtime hard limit: {rendered}"
    );
}
