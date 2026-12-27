use super::*;
use crate::ComponentMaterializer;

#[test]
fn typed_child_failure_keeps_the_token_retryable_and_unread() {
    let runtime = crate::ShellRuntime::new_isolated().unwrap();
    let payload = ComponentPayload::new(());
    let attempts = std::cell::Cell::new(0);
    let mut resolve_element = |_, _: Option<&mut Window>, _: Option<&mut App>| {
        attempts.set(attempts.get() + 1);
        if attempts.get() == 1 {
            anyhow::bail!("candidate failed")
        }
        Ok(div().into_any_element())
    };
    let mut request = MaterializeRequest::new(MaterializeRequestInit {
        component_name: "Parent",
        child_specs: smallvec::smallvec![(7, Some("RegisteredChild"))],
        ..inputs(&runtime, &payload, &mut resolve_element)
    });

    let mut child = request.take_typed_children().unwrap().pop().unwrap();
    assert_eq!(child.component_name(), Some("RegisteredChild"));
    assert!(request.materialize_child(&mut child).is_err());
    assert_eq!(request.unread_parts().1, 1);
    assert!(request.materialize_child(&mut child).is_ok());
    assert_eq!(request.unread_parts().1, 0);
    assert!(request.materialize_child(&mut child).is_err());
}

#[test]
fn repeated_child_spec_ids_receive_independent_exactly_once_tokens() {
    let runtime = crate::ShellRuntime::new_isolated().unwrap();
    let payload = ComponentPayload::new(());
    let resolutions = std::cell::Cell::new(0);
    let mut resolve_element = |_, _: Option<&mut Window>, _: Option<&mut App>| {
        resolutions.set(resolutions.get() + 1);
        Ok(div().into_any_element())
    };
    let mut request = MaterializeRequest::new(MaterializeRequestInit {
        component_name: "RepeatedParent",
        child_specs: smallvec::smallvec![(7, Some("RepeatedChild")), (7, Some("RepeatedChild"))],
        ..inputs(&runtime, &payload, &mut resolve_element)
    });

    let mut children = request.take_typed_children().unwrap();
    let mut first = children.pop().unwrap();
    let mut second = children.pop().unwrap();
    assert!(request.materialize_child(&mut first).is_ok());
    assert!(request.materialize_child(&mut first).is_err());
    assert!(request.materialize_child(&mut second).is_ok());
    assert_eq!(resolutions.get(), 2);
    assert_eq!(request.unread_parts().1, 0);
}

#[test]
fn child_lane_stays_exclusive_after_either_lane_is_drained() {
    let runtime = crate::ShellRuntime::new_isolated().unwrap();
    let payload = ComponentPayload::new(());

    let mut ordinary_resolver =
        |_, _: Option<&mut Window>, _: Option<&mut App>| Ok(div().into_any_element());
    let mut ordinary = MaterializeRequest::new(MaterializeRequestInit {
        component_name: "Ordinary",
        child_specs: smallvec::smallvec![(1, None)],
        ..inputs(&runtime, &payload, &mut ordinary_resolver)
    });
    assert_eq!(ordinary.take_children().unwrap().len(), 1);
    assert!(
        ordinary.take_typed_children().is_err(),
        "the typed lane must report the conflict, not answer with no children"
    );
    assert_eq!(ordinary.child_lane, ChildLane::Ordinary);

    let mut typed_resolver =
        |_, _: Option<&mut Window>, _: Option<&mut App>| Ok(div().into_any_element());
    let mut typed = MaterializeRequest::new(MaterializeRequestInit {
        component_name: "Typed",
        child_specs: smallvec::smallvec![(2, None)],
        ..inputs(&runtime, &payload, &mut typed_resolver)
    });
    let mut child = typed.take_typed_children().unwrap().pop().unwrap();
    assert_eq!(child.component_name(), None, "built-ins stay opaque");
    assert!(typed.materialize_child(&mut child).is_ok());
    assert!(
        typed.take_children().is_err(),
        "the ordinary lane must report the conflict too"
    );
    assert_eq!(typed.child_lane, ChildLane::Typed);
}

#[test]
fn ordinary_child_failure_propagates_through_the_materializer_boundary() {
    struct FinishingMaterializer;

    impl ComponentMaterializer for FinishingMaterializer {
        fn materialize(&self, request: MaterializeRequest<'_>) -> anyhow::Result<AnyElement> {
            request.finish(div())
        }
    }

    let runtime = crate::ShellRuntime::new_isolated().unwrap();
    let payload = ComponentPayload::new(());
    let mut resolve_element =
        |_, _: Option<&mut Window>, _: Option<&mut App>| anyhow::bail!("child adapter failed");
    let request = MaterializeRequest::new(MaterializeRequestInit {
        component_name: "Parent",
        child_specs: smallvec::smallvec![(9, Some("FailingChild"))],
        ..inputs(&runtime, &payload, &mut resolve_element)
    });

    let error = FinishingMaterializer
        .materialize(request)
        .err()
        .expect("a failed child must fail its parent materializer");
    assert_eq!(error.to_string(), "child adapter failed");
}

#[test]
fn typed_child_rejects_a_different_runtime_and_request() {
    let runtime_a = crate::ShellRuntime::new_isolated().unwrap();
    let runtime_b = crate::ShellRuntime::new_isolated().unwrap();
    let payload = ComponentPayload::new(());
    let mut resolver_a =
        |_, _: Option<&mut Window>, _: Option<&mut App>| Ok(div().into_any_element());
    let mut resolver_b =
        |_, _: Option<&mut Window>, _: Option<&mut App>| Ok(div().into_any_element());
    let mut resolver_c =
        |_, _: Option<&mut Window>, _: Option<&mut App>| Ok(div().into_any_element());
    let mut request_a = MaterializeRequest::new(MaterializeRequestInit {
        component_name: "A",
        child_specs: smallvec::smallvec![(3, Some("Child"))],
        ..inputs(&runtime_a, &payload, &mut resolver_a)
    });
    let mut request_b = MaterializeRequest::new(MaterializeRequestInit {
        component_name: "B",
        child_specs: smallvec::smallvec![(3, Some("Child"))],
        ..inputs(&runtime_b, &payload, &mut resolver_b)
    });
    let mut request_c = MaterializeRequest::new(MaterializeRequestInit {
        component_name: "C",
        child_specs: smallvec::smallvec![(3, Some("Child"))],
        ..inputs(&runtime_a, &payload, &mut resolver_c)
    });

    let mut child = request_a.take_typed_children().unwrap().pop().unwrap();
    let error = request_b
        .materialize_child(&mut child)
        .err()
        .expect("foreign child must fail");
    assert!(
        error
            .to_string()
            .contains("different runtime or materialization request")
    );
    let error = request_c
        .materialize_child(&mut child)
        .err()
        .expect("foreign request in the same runtime must fail");
    assert!(
        error
            .to_string()
            .contains("different runtime or materialization request")
    );
    assert_eq!(request_a.unread_parts().1, 1);
}

#[test]
fn out_of_order_children_keep_their_own_ids_and_dropped_tokens_stay_unread() {
    let runtime = crate::ShellRuntime::new_isolated().unwrap();
    let payload = ComponentPayload::new(());
    let resolved = std::cell::RefCell::new(Vec::new());
    let mut resolve_element = |id, _: Option<&mut Window>, _: Option<&mut App>| {
        resolved.borrow_mut().push(id);
        Ok(div().into_any_element())
    };
    let mut request = MaterializeRequest::new(MaterializeRequestInit {
        child_specs: (0..32).map(|id| (id, None)).collect(),
        ..inputs(&runtime, &payload, &mut resolve_element)
    });
    let mut children = request.take_typed_children().unwrap();
    assert!(request.take_typed_children().unwrap().is_empty());
    assert_eq!(request.children_len(), 32);
    for id in [31, 0, 8, 24] {
        assert!(request.materialize_child(&mut children[id]).is_ok());
    }
    drop(children);
    assert_eq!(*resolved.borrow(), [31, 0, 8, 24]);
    assert_eq!(request.unread_parts().1, 28);
}
