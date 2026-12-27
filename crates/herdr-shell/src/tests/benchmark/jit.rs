use super::{
    JIT_WARMUP_RENDERS,
    panel::{Engine, Panel},
    workloads::{COMPUTE_TEMPLATE, MIXED_MARKET_TEMPLATE},
};
use crate::RenderSnapshot;
use gpui::TestAppContext;

fn render_until_native(panel: &mut Panel) -> RenderSnapshot {
    for _ in 0..1_000 {
        let snapshot = panel.build();
        if panel.runtime.jit_metrics_for_benchmark().native_entries > 0 {
            return snapshot;
        }
    }
    panic!(
        "no native entry after 1,000 renders: {:?}",
        panel.runtime.jit_metrics_for_benchmark()
    )
}

#[gpui::test]
fn numeric_layout_installs_and_enters_native_code(cx: &mut TestAppContext) {
    let mut panel = Panel::load(cx, COMPUTE_TEMPLATE, Engine::Automatic);
    let tree = render_until_native(&mut panel).debug_tree();
    panel.compare_interpreter(cx, COMPUTE_TEMPLATE, &tree);
    let jit = panel.runtime.jit_metrics_for_benchmark();
    println!("\n[N/JIT] {jit:#?}");
    assert!(tree.contains("layout:165580141"), "{tree}");
    assert!(
        jit.installed > 0,
        "numeric layout installed no artifact: {jit:?}"
    );
}

#[gpui::test]
fn mixed_market_panel_matches_interpreter_and_enters_native_code(cx: &mut TestAppContext) {
    let expected = Panel::load(cx, MIXED_MARKET_TEMPLATE, Engine::Interpreter)
        .build()
        .debug_tree();
    let mut panel = Panel::load(cx, MIXED_MARKET_TEMPLATE, Engine::Automatic);
    for _ in 0..JIT_WARMUP_RENDERS {
        assert_eq!(panel.build().debug_tree(), expected);
        cx.run_until_parked();
    }
    let metrics = panel.runtime.jit_metrics_for_benchmark();
    assert!(metrics.native_entries > 0, "{metrics:?}");
    assert_eq!(metrics.native_fallbacks, 0, "{metrics:?}");
    assert_eq!(metrics.deopts, 0, "{metrics:?}");
}

#[gpui::test]
fn first_render_defers_jit_profiling_until_the_view_is_warm(cx: &mut TestAppContext) {
    let mut panel = Panel::load(cx, COMPUTE_TEMPLATE, Engine::Automatic);
    panel.build();
    let first = panel.runtime.jit_metrics_for_benchmark();
    assert_eq!(first.snapshot_requests, 0, "{first:?}");
    render_until_native(&mut panel);
    let warm = panel.runtime.jit_metrics_for_benchmark();
    assert!(warm.snapshot_requests > 0, "{warm:?}");
}
