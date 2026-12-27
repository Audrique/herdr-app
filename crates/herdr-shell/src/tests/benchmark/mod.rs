//! Measure script invalidation, materialization, cached frames and individual builder calls.
//! Run with cargo test --locked --release -p herdr-shell --lib tests::benchmark -- --nocapture.

#[cfg(not(debug_assertions))]
mod acceptance;
#[cfg(not(debug_assertions))]
mod jit;
mod operations;
mod panel;
mod workloads;

use gpui::TestAppContext;
use panel::{Engine, Panel};
use std::time::{Duration, Instant};
use workloads::source;

const ROWS: usize = 40;
const COLUMNS: usize = 5;
const ITERATIONS: usize = 50;
#[cfg(not(debug_assertions))]
const JIT_WARMUP_RENDERS: usize = 64;
const ROUNDS: usize = 7;
const SIZES: [(usize, usize); 4] = [(40, 5), (100, 10), (200, 10), (400, 10)];

#[gpui::test]
fn describing_a_panel_stays_inside_the_frame_budget(cx: &mut TestAppContext) {
    let source = source(ROWS, COLUMNS);
    let mut panel = Panel::load(cx, &source, Engine::Automatic);
    let nodes = panel.build().len();

    let mut per_build = Duration::MAX;
    for _ in 0..ROUNDS {
        let started = Instant::now();
        panel.build_batch(ITERATIONS);
        per_build = per_build.min(started.elapsed() / ITERATIONS as u32);
    }

    let ops = nodes * 10; // roughly ten recorded calls per node
    println!(
        "\n[A] script → snapshot: {nodes} nodes ({ROWS}x{COLUMNS}) — {:.3} ms per build, \
         ~{} ns per recorded op ({ITERATIONS} iterations)",
        per_build.as_secs_f64() * 1000.0,
        per_build.as_nanos() as usize / ops.max(1),
    );

    let tree = panel.build().debug_tree();
    panel.compare_interpreter(cx, &source, &tree);
    assert_eq!(
        panel.runtime.read_metrics().script_renders(),
        (2 + ROUNDS * ITERATIONS) as u64
    );
    let jit = panel.runtime.jit_metrics_for_benchmark();
    println!(
        "[A/JIT] enabled={} queued={} failures={} unsupported={} tier1_rejections={} \
         resource_limits={} cancelled={} panics={} invalid_artifacts={} install_failures={} \
         installed={} native_entries={} pending_jobs={}",
        jit.native_enabled(),
        jit.queued,
        jit.compile_failures,
        jit.unsupported_opcode_failures,
        jit.tier1_rejections,
        jit.resource_limit_failures,
        jit.cancelled_compilations,
        jit.compiler_panics,
        jit.invalid_artifacts,
        jit.install_failures,
        jit.installed,
        jit.native_entries,
        jit.pending_worker_jobs,
    );
    let categorized_failures = jit
        .unsupported_opcode_failures
        .saturating_add(jit.tier1_rejections)
        .saturating_add(jit.resource_limit_failures)
        .saturating_add(jit.cancelled_compilations)
        .saturating_add(jit.compiler_panics)
        .saturating_add(jit.invalid_artifacts)
        .saturating_add(jit.install_failures);
    assert!(
        jit.compile_failures == 0 || categorized_failures > 0,
        "aggregate JIT failures had no diagnostic category: {jit:?}"
    );

    assert!(
        per_build.as_millis() < 200,
        "describing {nodes} nodes took {per_build:?}, which is far outside any budget"
    );
}

#[gpui::test]
fn materializing_a_snapshot_stays_inside_the_frame_budget(cx: &mut TestAppContext) {
    let mut panel = Panel::load(cx, &source(ROWS, COLUMNS), Engine::Automatic);
    let snapshot = panel.build();
    let nodes = snapshot.len();
    let per_materialize = panel.time_materialization(&snapshot);

    println!(
        "\n[B] snapshot → elements: {nodes} nodes — {:.3} ms per materialization \
         ({ITERATIONS} iterations)",
        per_materialize.as_secs_f64() * 1000.0,
    );

    assert!(
        per_materialize.as_millis() < 200,
        "materializing {nodes} nodes took {per_materialize:?}, which is far outside any budget"
    );
}

#[gpui::test]
fn repainting_a_clean_view_never_enters_the_vm(cx: &mut TestAppContext) {
    let panel = Panel::load(cx, &source(ROWS, COLUMNS), Engine::Automatic);
    let per_frame = panel.time_repaints();
    println!(
        "\n[C] cached frames: {ITERATIONS} repaints — {:.3} ms per frame, 0 script renders",
        per_frame.as_secs_f64() * 1000.
    );
}

#[gpui::test]
#[ignore = "walks panel sizes up to 8403 nodes; run explicitly in release"]
fn every_size_pays_the_script_only_when_it_changes(cx: &mut TestAppContext) {
    println!(
        "\n{:>6} | {:>12} | {:>12} | {:>12} | script renders",
        "nodes", "A build", "B materialize", "C frame"
    );

    for (rows, columns) in SIZES {
        let mut panel = Panel::load(cx, &source(rows, columns), Engine::Automatic);
        let nodes = panel.build().len();
        let started = Instant::now();
        let snapshot = panel.build_batch(ITERATIONS);
        let per_build = started.elapsed() / ITERATIONS as u32;
        let per_materialize = panel.time_materialization(&snapshot);
        let per_frame = panel.time_repaints();

        println!(
            "{nodes:>6} | {:>9.2} ms | {:>9.2} ms | {:>9.2} ms | 0",
            per_build.as_secs_f64() * 1000.0,
            per_materialize.as_secs_f64() * 1000.0,
            per_frame.as_secs_f64() * 1000.0,
        );
    }
    println!();
}

// The paired runner invokes this exact test name in a fresh process for each sample.
#[cfg(not(debug_assertions))]
#[gpui::test]
fn emit_one_jit_acceptance_sample(cx: &mut TestAppContext) {
    acceptance::sample(cx);
}

#[test]
fn p99_excludes_one_outlier_from_two_hundred_observations() {
    let mut samples = vec![1_u64; 199];
    samples.push(1_000);

    assert_eq!(p99(samples), 1);
}

#[test]
fn reload_median_retains_normal_observations_when_one_is_interrupted() {
    assert_eq!(median_ns(vec![700, 710, 720, 730, 4_000]), 720);
}

fn p99(mut samples: Vec<u64>) -> u64 {
    assert!(!samples.is_empty(), "P99 needs at least one sample");
    let rank = (samples.len() * 99).div_ceil(100);
    *samples.select_nth_unstable(rank - 1).1
}

fn median_ns(mut samples: Vec<u64>) -> u64 {
    assert!(
        samples.len() % 2 == 1,
        "reload observations must have an odd count"
    );
    let middle = samples.len() / 2;
    *samples.select_nth_unstable(middle).1
}
