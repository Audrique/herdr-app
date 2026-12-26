use gpui::TestAppContext;

#[gpui::test]
fn shell_init_installs_the_base_globals_without_a_component_catalog(cx: &mut TestAppContext) {
    cx.update(super::init);

    cx.read(|cx| assert!(cx.has_global::<gpui_base::Theme>()));
}

/// A host that only holds a frozen catalog — the shipped command — has no
/// other way to install what that catalog's components need at run time.
#[gpui::test]
fn init_with_components_runs_the_catalog_initializer(cx: &mut TestAppContext) {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn record(_: &mut gpui::App) {
        CALLS.fetch_add(1, Ordering::SeqCst);
    }

    let components = crate::ComponentRegistry::new(
        crate::COMPONENT_REGISTRY_API_VERSION,
        crate::DEFAULT_COMPONENT_MODULE,
    )
    .unwrap()
    .with_initializer(record)
    .freeze()
    .unwrap();

    cx.update(|cx| crate::init_with_components(cx, &components));

    assert_eq!(CALLS.load(Ordering::SeqCst), 1);
    cx.read(|cx| assert!(cx.has_global::<gpui_base::Theme>()));
}

#[gpui::test]
fn init_with_components_matches_init_for_a_catalog_without_one(cx: &mut TestAppContext) {
    let components = crate::FrozenComponentRegistry::default();
    assert!(components.initializer().is_none());

    cx.update(|cx| crate::init_with_components(cx, &components));

    cx.read(|cx| assert!(cx.has_global::<gpui_base::Theme>()));
}

#[gpui::test]
fn shell_init_pins_layout_direction_to_ltr_for_sliders_and_inputs(cx: &mut TestAppContext) {
    use gpui::{
        AppContext as _, Axis, Bounds, Context, Entity, Focusable as _, IntoElement,
        ParentElement as _, Render, Window, div, point, px, size,
    };
    use gpui_base::{
        LayoutDirection,
        input::{Input, InputState},
        slider::{SliderState, SliderValue},
    };

    struct InputHost {
        input: Entity<InputState>,
    }
    impl Render for InputHost {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().child(Input::new(&self.input))
        }
    }

    // Simulate a system locale that resolved to RTL before shell init runs.
    cx.update(|cx| {
        LayoutDirection::Rtl.set_global(cx);
        assert_eq!(LayoutDirection::global(cx), LayoutDirection::Rtl);
        super::init(cx);
        assert_eq!(LayoutDirection::global(cx), LayoutDirection::Ltr);
    });

    let (host, vcx) = cx.add_window_view(|window, cx| InputHost {
        input: cx.new(|cx| InputState::new(window, cx).default_value("abcd")),
    });

    // Slider drag at x=0 must match master (5.0 / 0.0), not mirrored RTL (105.0 / 1.0).
    let (value, percentage) = vcx.update(|window, cx| {
        let slider = cx.new(|_| SliderState::new().min(3.).max(103.).step(5.));
        slider.update(cx, |state, cx| {
            state.set_bounds(Bounds::new(point(px(0.), px(0.)), size(px(100.), px(10.))));
            state.update_value_by_position(
                Axis::Horizontal,
                point(px(0.), px(0.)),
                false,
                window,
                cx,
            );
        });
        let state = slider.read(cx);
        (state.value(), state.percentage())
    });
    assert_eq!(value, SliderValue::Single(5.));
    assert_eq!(percentage, 0.0..0.0);

    // Left arrow in "abcd" at byte 2 must move to byte 1, not mirrored RTL byte 3.
    let input = vcx.update(|window, cx| {
        let input = host.read(cx).input.clone();
        let focus = input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        input.update(cx, |state, cx| state.set_selected_range(2..2, cx));
        window.draw(cx).clear(cx);
        input
    });
    vcx.simulate_keystrokes("left");
    let cursor = vcx.update(|_, cx| input.read(cx).cursor());
    assert_eq!(cursor, 1);
}
