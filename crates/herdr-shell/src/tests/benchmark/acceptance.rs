use super::{
    COLUMNS, JIT_WARMUP_RENDERS, ROWS, median_ns, p99,
    panel::{Engine, Panel},
    workloads::{COMPUTE_TEMPLATE, MIXED_MARKET_TEMPLATE, source},
};
use gpui::TestAppContext;
use sha2::{Digest as _, Sha256};
use std::time::Instant;

const ACCEPTANCE_ITERATIONS: usize = 200;
const RELOAD_OBSERVATIONS: usize = 5;

pub(super) fn sample(cx: &mut TestAppContext) {
    let Ok(path) = std::env::var("GPUI_SHELL_JIT_SAMPLE") else {
        return;
    };
    let engine = match std::env::var("GPUI_SHELL_JIT_MODE").as_deref() {
        Ok("interpreter") => Engine::Interpreter,
        Ok("automatic") => Engine::Automatic,
        _ => panic!("GPUI_SHELL_JIT_MODE must be interpreter or automatic"),
    };
    let pair_index: usize = std::env::var("GPUI_SHELL_JIT_PAIR")
        .expect("GPUI_SHELL_JIT_PAIR")
        .parse()
        .expect("numeric pair index");
    let workload = std::env::var("GPUI_SHELL_JIT_WORKLOAD").unwrap_or_else(|_| "panel".into());
    let benchmark_source = match workload.as_str() {
        "panel" => source(ROWS, COLUMNS),
        "compute" => COMPUTE_TEMPLATE.to_owned(),
        "mixed" => MIXED_MARKET_TEMPLATE.to_owned(),
        _ => panic!("GPUI_SHELL_JIT_WORKLOAD must be panel, compute, or mixed"),
    };

    let first_started = Instant::now();
    let mut panel = Panel::load(cx, &benchmark_source, engine);
    let first = panel.build();
    let first_window_ns = first_started.elapsed().as_nanos() as u64;
    let expected_tree = first.debug_tree();
    cx.run_until_parked();

    for _ in 0..JIT_WARMUP_RENDERS {
        assert_eq!(panel.build().debug_tree(), expected_tree);
    }

    let mut render_ns = Vec::with_capacity(ACCEPTANCE_ITERATIONS);
    let steady_started = Instant::now();
    for _ in 0..ACCEPTANCE_ITERATIONS {
        let started = Instant::now();
        let snapshot = panel.build();
        assert_eq!(snapshot.debug_tree(), expected_tree);
        render_ns.push(started.elapsed().as_nanos() as u64);
    }
    let steady_state_ns = steady_started.elapsed().as_nanos() as u64 / ACCEPTANCE_ITERATIONS as u64;
    let p99_script_render_ns = p99(render_ns);

    let runtime = &panel.runtime;
    let context = &mut panel.context;
    let metrics = runtime.jit_metrics_for_benchmark();
    assert_eq!(
        metrics.native_enabled(),
        engine == Engine::Automatic,
        "interpreter samples must not attach a JIT backend: {metrics:?}"
    );

    let mut reload_totals = Vec::with_capacity(RELOAD_OBSERVATIONS);
    let mut reload_observations = Vec::with_capacity(RELOAD_OBSERVATIONS);
    let mut reloaded_len = 0;
    for observation in 0..RELOAD_OBSERVATIONS {
        let reload_started = Instant::now();
        let source_started = Instant::now();
        let reload_type = runtime
            .load_source(
                &format!("benchmark-view-reload-{observation}"),
                &benchmark_source,
            )
            .expect("reload source");
        let source_eval_ns = source_started.elapsed().as_nanos() as u64;
        let instantiate_started = Instant::now();
        let reload_object = context
            .update(|window, cx| runtime.instantiate(&reload_type, window, cx))
            .expect("reload instantiate");
        let instantiate_ns = instantiate_started.elapsed().as_nanos() as u64;
        let render_started = Instant::now();
        let reloaded = context.update(|window, cx| {
            runtime
                .build_snapshot(
                    &reload_object,
                    None,
                    crate::host::policy::default(),
                    window,
                    cx,
                )
                .expect("reload render")
        });
        let render_ns = render_started.elapsed().as_nanos() as u64;
        let total_ns = reload_started.elapsed().as_nanos() as u64;
        assert_eq!(reloaded.debug_tree(), expected_tree);
        reloaded_len = reloaded.len();
        reload_totals.push(total_ns);
        reload_observations.push(serde_json::json!({
            "source_eval_ns": source_eval_ns,
            "instantiate_ns": instantiate_ns,
            "render_ns": render_ns,
            "total_ns": total_ns,
        }));
    }
    let hot_reload_ns = median_ns(reload_totals);

    let digest = format!("{:x}", Sha256::digest(expected_tree.as_bytes()));
    let sample = serde_json::json!({
        "mode": if engine == Engine::Interpreter { "interpreter" } else { "automatic" },
        "workload": workload,
        "pair_index": pair_index,
        "steady_state_ns": steady_state_ns,
        "p99_script_render_ns": p99_script_render_ns,
        "first_window_ns": first_window_ns,
        "hot_reload_ns": hot_reload_ns,
        "checksum": format!("{}:{}", reloaded_len, digest),
        "snapshot_sha256": digest,
        "script_renders": runtime.read_metrics().script_renders(),
        "native_enabled": metrics.native_enabled(),
        "native_entries": metrics.native_entries,
        "fallback_count": metrics.native_fallbacks,
        "installed": metrics.installed,
        "compile_failures": metrics.compile_failures,
        "unsupported_opcode_failures": metrics.unsupported_opcode_failures,
        "tier1_rejections": metrics.tier1_rejections,
        "resource_limit_failures": metrics.resource_limit_failures,
        "cancelled_compilations": metrics.cancelled_compilations,
        "compiler_panics": metrics.compiler_panics,
        "invalid_artifacts": metrics.invalid_artifacts,
        "install_failures": metrics.install_failures,
        "native_exits": metrics.native_exits,
        "osr_entries": metrics.osr_entries,
        "deopts": metrics.deopts,
        "reload_observations": reload_observations,
    });
    std::fs::write(
        path,
        serde_json::to_vec_pretty(&sample).expect("serialize sample"),
    )
    .expect("write sample");
}
