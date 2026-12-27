use super::ROUNDS;
use crate::ShellRuntime;
use gpui::TestAppContext;
use std::time::Instant;

const BENCH_ELEMENTS: usize = 2_000;
const BENCH_PER_ELEMENT: usize = 10;

// Keep the same prototype shape as the production bindings at each stage.
const BENCH_SETUP: &str = r#"
globalThis.__bench = ((nullaryIndex, paramIndex) => {
  const nothing = () => {};
  const method = (body) => {
    const methods = {};
    methods.m = body;
    return methods;
  };
  const generic = (target, name) =>
    method(function (...args) {
      target(this.__id, name, args);
      return this;
    });

  const stages = {
    nullary: {
      js: generic(nothing, "items_center"),
      crossing: generic(__benchId, "items_center"),
      name: generic(__benchName, "items_center"),
      arguments: generic(__benchArgs, "items_center"),
      recorded: generic(__apply, "items_center"),
      shipped: method(function () {
        __applyNullaryStyle(this.__id, nullaryIndex);
        return this;
      }),
    },
    parametric: {
      js: generic(nothing, "bg"),
      crossing: generic(__benchId, "bg"),
      name: generic(__benchName, "bg"),
      arguments: generic(__benchArgs, "bg"),
      recorded: generic(__apply, "bg"),
      shipped: method(function (value) {
        __applyParamStyle(this.__id, paramIndex, value);
        return this;
      }),
    },
  };

  const floor = (elements, per) => {
    for (let e = 0; e < elements; e += 1) {
      const object = Object.create(stages.nullary.js);
      object.__id = __div();
      for (let i = 0; i < per; i += 1) {
      }
    }
  };
  const bare = (methods, elements, per) => {
    for (let e = 0; e < elements; e += 1) {
      const object = Object.create(methods);
      object.__id = __div();
      for (let i = 0; i < per; i += 1) object.m();
    }
  };
  const valued = (methods, elements, per, value) => {
    for (let e = 0; e < elements; e += 1) {
      const object = Object.create(methods);
      object.__id = __div();
      for (let i = 0; i < per; i += 1) object.m(value);
    }
  };

  return { stages, floor, bare, valued };
})
"#;

#[gpui::test]
fn one_recorded_call_is_priced_stage_by_stage(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init(cx);
        crate::runtime::theme_tokens::sync(cx);
    });
    let runtime = ShellRuntime::new().expect("runtime");
    let (_, nullary) = crate::components::style::nullary_styles()
        .into_iter()
        .find(|(name, _)| *name == "items_center")
        .unwrap();
    let parametric = crate::components::style::param_styles()
        .position(|name| name == "bg")
        .unwrap();
    runtime
        .eval_for_benchmark(&format!("{BENCH_SETUP}({nullary}, {parametric})"))
        .expect("setup");

    let calls = BENCH_ELEMENTS * BENCH_PER_ELEMENT;
    let floor = time_stage(
        &runtime,
        &format!("__bench.floor({BENCH_ELEMENTS}, {BENCH_PER_ELEMENT})"),
    );
    let per_call = |elapsed: std::time::Duration| {
        elapsed.saturating_sub(floor).as_nanos() as f64 / calls as f64
    };

    println!(
        "\n[D] one recorded call, {calls} calls per round (best of {ROUNDS})\n\
         {:>11} | {:>12} | {:>12} | what the step adds",
        "stage", "ns per call", "added"
    );

    let mut shipped = Vec::new();
    for (family, argument, label) in [
        ("nullary", None, "items_center()"),
        ("parametric", Some("\"#f8f8f8\""), "bg(\"#f8f8f8\")"),
    ] {
        println!("{label}:");
        let mut previous = floor;
        for (stage, adds) in [
            ("js", "QuickJS interpreting the builder"),
            ("crossing", "the bare crossing into Rust"),
            ("name", "the method name as a Rust String"),
            (
                "arguments",
                "the argument list, in a JS array, as `Bridged`",
            ),
            ("recorded", "dispatch and the arena write"),
            ("shipped", "— what the prelude binds instead"),
        ] {
            let call = match argument {
                None => format!(
                    "__bench.bare(__bench.stages.{family}.{stage}, {BENCH_ELEMENTS}, \
                     {BENCH_PER_ELEMENT})"
                ),
                Some(value) => format!(
                    "__bench.valued(__bench.stages.{family}.{stage}, {BENCH_ELEMENTS}, \
                     {BENCH_PER_ELEMENT}, {value})"
                ),
            };
            let elapsed = time_stage(&runtime, &call);
            println!(
                "{stage:>11} | {:>9.0} ns | {:>9.0} ns | {adds}",
                per_call(elapsed),
                per_call(elapsed) - per_call(previous),
            );
            if stage == "shipped" {
                shipped.push((label, per_call(previous), per_call(elapsed)));
            }
            previous = elapsed;
        }
    }
    println!();

    for (label, generic, shipped) in shipped {
        assert!(
            shipped < generic,
            "`{label}` cost {shipped:.0} ns through its own entry point and {generic:.0} ns \
             through the generic one; the dedicated path has stopped paying for itself"
        );
    }
}

fn time_stage(runtime: &std::rc::Rc<ShellRuntime>, call: &str) -> std::time::Duration {
    runtime.eval_for_benchmark(call).expect("stage");
    runtime.reset_arena_for_benchmark();

    let mut best = std::time::Duration::MAX;
    for _ in 0..ROUNDS {
        let started = Instant::now();
        runtime.eval_for_benchmark(call).expect("stage");
        best = best.min(started.elapsed());
        runtime.reset_arena_for_benchmark();
    }
    best
}
