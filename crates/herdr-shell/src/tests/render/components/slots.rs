use crate::ShellRuntime;
use crate::tests::window::{BlankWindow, blank_window};
use gpui::{TestAppContext, VisualTestContext, px};
use std::cell::Cell;
use std::ops::Deref;
use std::rc::Rc;

#[gpui::test]
fn nested_typed_panels_replay_on_the_default_test_thread_stack(cx: &mut TestAppContext) {
    use crate::{
        view::snapshot::RenderSnapshot,
        view::spec::{Component, SpecArena},
    };

    cx.update(crate::init);
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let mut arena = SpecArena::new();
    let mut root = arena.push(Component::Text("deepest pane".into()));
    for index in 0..4 {
        for wrapper in [Component::Div, Component::HFlex, Component::VFlex] {
            let outer = arena.push(wrapper);
            arena.attach(outer, root).unwrap();
            root = outer;
        }
        let panel = arena.push(Component::ResizablePanel);
        arena.attach(panel, root).unwrap();
        root = arena.push(Component::Resizable(
            format!("group-{index}"),
            gpui::Axis::Horizontal,
        ));
        arena.attach(root, panel).unwrap();
    }
    let snapshot = RenderSnapshot::new(&runtime, 0, root, arena, None, None);
    let expected = snapshot.debug_tree();
    let mut context = blank_window(cx);
    context.update(|window, cx| {
        for _ in 0..2 {
            drop(crate::materialize::materialize(
                &runtime, &snapshot, window, cx,
            ));
        }
    });
    assert_eq!(snapshot.debug_tree(), expected);
}

#[gpui::test]
fn a_registered_component_payload_reaches_its_materializer(cx: &mut TestAppContext) {
    use gpui::{AnyElement, IntoElement as _, ParentElement as _, div};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use crate::{
        COMPONENT_REGISTRY_API_VERSION, ComponentDescriptor, ComponentMaterializer,
        ComponentPayload, ComponentRegistry, ConstructorDescriptor, MaterializeRequest,
        view::snapshot::RenderSnapshot,
        view::spec::{Component, RegisteredComponentSpec, SpecArena},
    };

    struct TestBoxMaterializer(Arc<AtomicUsize>);

    impl ComponentMaterializer for TestBoxMaterializer {
        fn materialize(&self, mut request: MaterializeRequest<'_>) -> anyhow::Result<AnyElement> {
            assert_eq!(request.payload().downcast_ref::<String>().unwrap(), "alpha");
            let error = request
                .with_window_app(|_, _| Err::<(), _>(anyhow::anyhow!("synthetic overlay failed")))
                .expect_err("a scoped overlay error must cross the service seam");
            assert_eq!(error.to_string(), "synthetic overlay failed");
            let has_window = request.with_window_app(|window, cx| {
                Ok(cx.has_global::<gpui_base::Theme>() && window.bounds().size.width > px(0.))
            })?;
            assert!(
                has_window,
                "registered overlays receive the active render window"
            );
            self.0.fetch_add(1, Ordering::SeqCst);
            let children = request.take_children()?;
            Ok(div()
                .child("synthetic overlay")
                .children(children)
                .into_any_element())
        }
    }

    cx.update(crate::init);
    let calls = Arc::new(AtomicUsize::new(0));
    let mut registry = ComponentRegistry::new(
        COMPONENT_REGISTRY_API_VERSION,
        crate::DEFAULT_COMPONENT_MODULE,
    )
    .unwrap();
    let id = registry
        .register(
            ComponentDescriptor::new("TestBox", Arc::new(TestBoxMaterializer(calls.clone())))
                .with_constructors(vec![ConstructorDescriptor::new(
                    "TestBox",
                    Vec::new(),
                    |_| Ok(ComponentPayload::new(())),
                )])
                .with_methods(Vec::new()),
        )
        .unwrap();
    let runtime = ShellRuntime::new_isolated_with_components(registry.freeze().unwrap()).unwrap();

    let mut arena = SpecArena::new();
    let child = arena.push(Component::Registered(RegisteredComponentSpec::new(
        id,
        "TestBox",
        ComponentPayload::new(String::from("alpha")),
    )));
    let root = arena.push(Component::Registered(RegisteredComponentSpec::new(
        id,
        "TestBox",
        ComponentPayload::new(String::from("alpha")),
    )));
    arena.attach(root, child).unwrap();
    let snapshot = RenderSnapshot::new(&runtime, 0, root, arena, None, None);
    let window = cx.add_window(|_, _| BlankWindow);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);

    context.update(|window, cx| {
        drop(crate::materialize::materialize(
            &runtime, &snapshot, window, cx,
        ));
    });

    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(snapshot.debug_tree(), "TestBox\n  TestBox\n");
}

#[gpui::test]
fn a_registered_slot_factory_rebuilds_after_its_request_and_snapshot_owner_return(
    cx: &mut TestAppContext,
) {
    use std::cell::RefCell;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use gpui::{AnyElement, IntoElement as _, div};

    use crate::{
        COMPONENT_REGISTRY_API_VERSION, ComponentDescriptor, ComponentElementFactory,
        ComponentMaterializer, ComponentPayload, ComponentRegistry, ConstructorDescriptor,
        MaterializeRequest,
        view::snapshot::RenderSnapshot,
        view::spec::{Component, RegisteredComponentSpec, SpecArena, SpecOp},
    };

    thread_local! {
        static DELAYED_FACTORY: RefCell<Option<ComponentElementFactory>> = const { RefCell::new(None) };
        static FAILING_FACTORY: RefCell<Option<ComponentElementFactory>> = const { RefCell::new(None) };
        static NESTED_FACTORY: RefCell<Option<ComponentElementFactory>> = const { RefCell::new(None) };
        static SELF_FACTORY: RefCell<Option<ComponentElementFactory>> = const { RefCell::new(None) };
    }

    struct DelayedOverlay;
    impl ComponentMaterializer for DelayedOverlay {
        fn materialize(&self, mut request: MaterializeRequest<'_>) -> anyhow::Result<AnyElement> {
            let factory = request
                .take_slot_factory("content")
                .ok_or_else(|| anyhow::anyhow!("missing content factory"))?;
            assert!(request.take_slot("content").unwrap().is_none());
            DELAYED_FACTORY.with(|held| *held.borrow_mut() = Some(factory));
            let failing = request
                .take_slot_factory("failing")
                .ok_or_else(|| anyhow::anyhow!("missing failing factory"))?;
            FAILING_FACTORY.with(|held| *held.borrow_mut() = Some(failing));
            let nested = request
                .take_slot_factory("nested")
                .ok_or_else(|| anyhow::anyhow!("missing nested factory"))?;
            NESTED_FACTORY.with(|held| *held.borrow_mut() = Some(nested));
            request.finish(div())
        }
    }

    struct FailingSlot(Arc<AtomicUsize>);
    impl ComponentMaterializer for FailingSlot {
        fn materialize(&self, _request: MaterializeRequest<'_>) -> anyhow::Result<AnyElement> {
            self.0.fetch_add(1, Ordering::SeqCst);
            anyhow::bail!("nested slot failed")
        }
    }

    struct NestedFactorySlot;
    impl ComponentMaterializer for NestedFactorySlot {
        fn materialize(&self, mut request: MaterializeRequest<'_>) -> anyhow::Result<AnyElement> {
            request.with_window_app(|window, cx| {
                FAILING_FACTORY.with(|held| {
                    held.borrow()
                        .as_ref()
                        .expect("inner factory")
                        .build(window, cx)
                        .map(drop)
                })
            })?;
            request.finish(div())
        }
    }

    cx.update(crate::init);
    let mut registry = ComponentRegistry::new(
        COMPONENT_REGISTRY_API_VERSION,
        crate::DEFAULT_COMPONENT_MODULE,
    )
    .unwrap();
    let id = registry
        .register(
            ComponentDescriptor::new("DelayedOverlay", Arc::new(DelayedOverlay))
                .with_constructors(vec![ConstructorDescriptor::new(
                    "DelayedOverlay",
                    Vec::new(),
                    |_| Ok(ComponentPayload::new(())),
                )])
                .with_methods(Vec::new()),
        )
        .unwrap();
    let failing_calls = Arc::new(AtomicUsize::new(0));
    let failing_id = registry
        .register(
            ComponentDescriptor::new("FailingSlot", Arc::new(FailingSlot(failing_calls.clone())))
                .with_constructors(vec![ConstructorDescriptor::new(
                    "FailingSlot",
                    Vec::new(),
                    |_| Ok(ComponentPayload::new(())),
                )])
                .with_methods(Vec::new()),
        )
        .unwrap();
    let nested_id = registry
        .register(
            ComponentDescriptor::new("NestedFactorySlot", Arc::new(NestedFactorySlot))
                .with_constructors(vec![ConstructorDescriptor::new(
                    "NestedFactorySlot",
                    Vec::new(),
                    |_| Ok(ComponentPayload::new(())),
                )])
                .with_methods(Vec::new()),
        )
        .unwrap();
    let runtime = ShellRuntime::new_isolated_with_components(registry.freeze().unwrap()).unwrap();
    let mut arena = SpecArena::new();
    let content = arena.push(Component::Div);
    let failing = arena.push(Component::Registered(RegisteredComponentSpec::new(
        failing_id,
        "FailingSlot",
        ComponentPayload::new(()),
    )));
    let nested = arena.push(Component::Registered(RegisteredComponentSpec::new(
        nested_id,
        "NestedFactorySlot",
        ComponentPayload::new(()),
    )));
    let root = arena.push(Component::Registered(RegisteredComponentSpec::new(
        id,
        "DelayedOverlay",
        ComponentPayload::new(()),
    )));
    arena
        .push_op(root, SpecOp::Slot("content", content))
        .unwrap();
    arena
        .push_op(root, SpecOp::Slot("failing", failing))
        .unwrap();
    arena.push_op(root, SpecOp::Slot("nested", nested)).unwrap();
    let snapshot = RenderSnapshot::new(&runtime, 7, root, arena, None, None);
    let mut context = blank_window(cx);

    context.update(|window, cx| {
        drop(crate::materialize::materialize(
            &runtime, &snapshot, window, cx,
        ))
    });
    assert_eq!(
        failing_calls.load(Ordering::SeqCst),
        0,
        "slot factory must be lazy"
    );
    drop(snapshot);
    context.update(|window, cx| {
        DELAYED_FACTORY.with(|held| {
            let factory = held.borrow().clone().expect("factory escaped request");
            drop(factory.build(window, cx).expect("first delayed build"));
            drop(factory.build(window, cx).expect("second delayed build"));
        });
        FAILING_FACTORY.with(|held| {
            let factory = held
                .borrow()
                .clone()
                .expect("failing factory escaped request");
            for _ in 0..2 {
                let error = match factory.build(window, cx) {
                    Ok(_) => panic!("nested materializer failure must propagate"),
                    Err(error) => error,
                };
                assert!(
                    format!("{error:#}").contains("nested slot failed"),
                    "{error:#}"
                );
            }
        });
        NESTED_FACTORY.with(|held| {
            let error = match held.borrow().as_ref().unwrap().build(window, cx) {
                Ok(_) => panic!("nested factory failure must cross both frames"),
                Err(error) => error,
            };
            let chain = format!("{error:#}");
            assert!(chain.contains("NestedFactorySlot"), "{chain}");
            assert!(chain.contains("nested slot failed"), "{chain}");
        });
        let self_factory = ComponentElementFactory::new(|window, cx| {
            SELF_FACTORY.with(|held| held.borrow().as_ref().unwrap().build(window, cx))
        });
        SELF_FACTORY.with(|held| *held.borrow_mut() = Some(self_factory.clone()));
        for _ in 0..2 {
            let error = match self_factory.build(window, cx) {
                Ok(_) => panic!("self-recursive factory must fail"),
                Err(error) => error,
            };
            assert_eq!(
                error.to_string(),
                "component element factory is already building"
            );
        }
        SELF_FACTORY.with(|held| held.borrow_mut().take());

        let panics = Rc::new(Cell::new(true));
        let panic_flag = panics.clone();
        let panic_factory = ComponentElementFactory::new(move |_, _| {
            if panic_flag.replace(false) {
                panic!("synthetic factory panic");
            }
            Ok(div().into_any_element())
        });
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _ = panic_factory.build(window, cx);
            }))
            .is_err()
        );
        drop(
            panic_factory
                .build(window, cx)
                .expect("guard resets after panic"),
        );
    });
    assert_eq!(failing_calls.load(Ordering::SeqCst), 3);
    drop(runtime);
    context.update(|window, cx| {
        DELAYED_FACTORY.with(|held| {
            let error = match held.borrow().as_ref().unwrap().build(window, cx) {
                Ok(_) => panic!("released runtime must invalidate the factory"),
                Err(error) => error,
            };
            assert_eq!(
                error.to_string(),
                "component element factory runtime has been released"
            );
            held.borrow_mut().take();
        });
        FAILING_FACTORY.with(|held| {
            held.borrow_mut().take();
        });
        NESTED_FACTORY.with(|held| {
            held.borrow_mut().take();
        });
    });
}
