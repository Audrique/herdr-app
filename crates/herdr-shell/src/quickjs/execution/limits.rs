//! The VM has fixed memory caps. Each outer call gets its own interrupt budget.
use crate::runtime::scope::{self, ScopePhase};
use rquickjs_jit::JitRuntime;
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

pub(in crate::quickjs) const HEAP_BYTES: usize = 256 * 1024 * 1024;
const STACK_BYTES: usize = 1024 * 1024;

pub(in crate::quickjs) fn apply(runtime: &JitRuntime) {
    runtime.set_memory_limit(HEAP_BYTES);
    runtime.set_max_stack_size(STACK_BYTES);
    runtime.set_interrupt_handler(Some(Box::new(deadline(Budgets::default()))));
}

#[derive(Clone, Copy)]
struct Budgets {
    /// Render and layout run inside GPUI's frame; overrunning here is visible
    /// as a dropped frame, so the budget is the tight one.
    render: Duration,
    /// An event handler may legitimately do real work before it returns.
    event: Duration,
    /// Module evaluation at startup, which happens outside any call scope.
    detached: Duration,
}

impl Default for Budgets {
    fn default() -> Self {
        Self {
            render: Duration::from_millis(50),
            event: Duration::from_millis(500),
            detached: Duration::from_secs(5),
        }
    }
}

thread_local! {
    /// Monotonic identity for host-initiated evaluations that have no GPUI call
    /// scope. Scoped calls already carry their own generation in `scope`.
    static DETACHED_EXECUTION: Cell<u64> = const { Cell::new(0) };
}

// Detached module evaluation and prelude calls have no GPUI scope generation.
// Nested calls in a frame must never refresh the frame's tighter budget.
pub(in crate::quickjs) fn begin_host_execution() {
    DETACHED_EXECUTION.with(|epoch| {
        epoch.set(
            epoch
                .get()
                .checked_add(1)
                .expect("gpui-shell exhausted detached execution epochs"),
        );
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExecutionWindow {
    Scoped(u64),
    Detached(u64),
}

fn deadline(budgets: Budgets) -> impl FnMut() -> bool + 'static {
    let mut window = None;
    let mut started = Instant::now();

    move || {
        if scope::current_application_generation()
            .and_then(|application| application.close_deadline.get())
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            return true;
        }
        let current = match scope::current_generation() {
            Some(generation) => ExecutionWindow::Scoped(generation),
            None => DETACHED_EXECUTION.with(|epoch| ExecutionWindow::Detached(epoch.get())),
        };
        if window != Some(current) {
            window = Some(current);
            started = Instant::now();
        }

        let budget = match scope::current_phase() {
            Some(ScopePhase::Render | ScopePhase::Layout) => budgets.render,
            Some(ScopePhase::Event | ScopePhase::Task) => budgets.event,
            None => budgets.detached,
        };

        started.elapsed() > budget
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rquickjs::{Context as JsContext, Runtime as JsRuntime, Value};

    fn interrupting_runtime(budget: Duration) -> JsRuntime {
        let runtime = JsRuntime::new().unwrap();
        runtime.set_interrupt_handler(Some(Box::new(deadline(Budgets {
            render: budget,
            event: budget,
            detached: budget,
        }))));
        runtime
    }

    #[test]
    fn the_interrupt_handler_stops_an_infinite_loop() {
        let runtime = interrupting_runtime(Duration::from_millis(20));
        let context = JsContext::full(&runtime).unwrap();

        let started = Instant::now();
        let interrupted = context.with(|ctx| ctx.eval::<Value, _>("while (true) {}").is_err());

        assert!(interrupted, "a bare infinite loop must be cut off");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "and it must be cut off promptly"
        );
    }

    #[test]
    fn detached_host_executions_receive_independent_budgets() {
        let budget = Duration::from_millis(200);
        let runtime = interrupting_runtime(budget);
        let context = JsContext::full(&runtime).unwrap();

        for _ in 0..2 {
            begin_host_execution();
            context
                .with(|ctx| {
                    ctx.eval::<(), _>(
                        "{ const until = Date.now() + 120; while (Date.now() < until) {} }",
                    )
                })
                .expect("each detached evaluation should receive a fresh budget");
        }
    }

    #[test]
    fn an_interrupt_cannot_be_swallowed_by_a_catch_block() {
        let runtime = interrupting_runtime(Duration::from_millis(20));
        let context = JsContext::full(&runtime).unwrap();

        let started = Instant::now();
        let escaped = context.with(|ctx| {
            ctx.eval::<Value, _>("try { while (true) {} } catch (error) { 'swallowed' }")
                .is_ok()
        });

        assert!(!escaped, "an interrupt must not be catchable from script");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn the_render_budget_is_tighter_than_the_event_budget() {
        let budgets = Budgets::default();
        assert!(budgets.render < budgets.event);
        assert!(budgets.event < budgets.detached);
    }
}
