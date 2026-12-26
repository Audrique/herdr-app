use super::*;

#[test]
fn materialize_request_keeps_named_slots_separate_until_the_adapter_takes_them() {
    let runtime = crate::ShellRuntime::new_isolated().unwrap();
    let payload = ComponentPayload::new(());
    let mut resolve_element = |_, _: Option<&mut Window>, _: Option<&mut App>| {
        anyhow::bail!("no element argument expected")
    };
    let mut request = MaterializeRequest::new(MaterializeRequestInit {
        component_name: "Slotted",
        children: smallvec::smallvec![div().into_any_element()],
        slots: smallvec::smallvec![("trigger", div().into_any_element())],
        slot_factory_specs: smallvec::smallvec![("trigger", 0)],
        ..inputs(&runtime, &payload, &mut resolve_element)
    });

    let error = request
        .with_window_app(|_, _| Ok::<(), anyhow::Error>(()))
        .expect_err("a request outside render has no Window/App authority");
    assert_eq!(error.to_string(), "render Window authority is unavailable");
    assert_eq!(request.unread_parts(), (true, 1, vec!["trigger"]));
    assert!(request.take_slot("content").unwrap().is_none());
    assert!(request.take_slot("trigger").unwrap().is_some());
    assert!(request.take_slot_factory("trigger").is_none());
    assert_eq!(request.take_children().unwrap().len(), 1);
    let _ = request.take_style();
    assert_eq!(request.unread_parts(), (false, 0, Vec::new()));
}

#[test]
fn materialize_request_takes_every_repeated_named_slot_in_order() {
    let runtime = crate::ShellRuntime::new_isolated().unwrap();
    let payload = ComponentPayload::new(());
    let mut resolve_element = |_, _: Option<&mut Window>, _: Option<&mut App>| {
        anyhow::bail!("no element argument expected")
    };
    let mut request = MaterializeRequest::new(MaterializeRequestInit {
        component_name: "Slotted",
        slots: smallvec::smallvec![
            ("content", div().into_any_element()),
            ("content", div().into_any_element()),
            ("trigger", div().into_any_element()),
        ],
        slot_factory_specs: smallvec::smallvec![("content", 0), ("content", 1), ("content", 2)],
        ..inputs(&runtime, &payload, &mut resolve_element)
    });

    assert_eq!(request.take_slots("content").len(), 2);
    assert_eq!(request.take_slot_factories("content").len(), 1);
    assert!(request.take_slot("content").unwrap().is_none());
    assert!(request.take_slot("trigger").unwrap().is_some());
    let _ = request.take_style();
    assert_eq!(request.unread_parts(), (false, 0, Vec::new()));
}
