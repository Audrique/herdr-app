use super::*;
use gpui::{TestAppContext, VisualTestContext};

impl EntityStore {
    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn matching<T>(&self, get: fn(&Self, EntityHandle) -> Option<T>) -> impl Iterator<Item = T> {
        let mut ids: Vec<_> = self.records.keys().copied().collect();
        ids.sort_unstable();
        ids.into_iter()
            .filter_map(move |id| get(self, self.handle(id)))
    }

    pub(crate) fn focus_handles(&self) -> Vec<FocusHandle> {
        self.matching(Self::focus).collect()
    }

    pub(crate) fn first_slider(&self) -> Option<Entity<SliderState>> {
        self.matching(Self::slider).next()
    }
    pub(crate) fn first_otp(&self) -> Option<Entity<OtpState>> {
        self.matching(Self::otp).next()
    }
    pub(crate) fn first_calendar(&self) -> Option<Entity<CalendarState>> {
        self.matching(Self::calendar).next()
    }
    pub(crate) fn first_editor(&self) -> Option<Entity<EditorState>> {
        self.matching(Self::editor).next()
    }
    pub(crate) fn first_input(&self) -> Option<Entity<InputState>> {
        self.matching(Self::input).next()
    }
}

#[test]
fn an_unissued_handle_never_resolves() {
    let mut store = EntityStore::try_new().expect("store id");
    let unissued = store.handle(0);
    assert!(store.input(unissued).is_none());
    assert!(!store.release(unissued));
}

#[test]
fn live_entity_limit_is_enforced_by_the_store() {
    let mut store = EntityStore::try_new().expect("store id");
    for _ in 0..MAX_LIVE_ENTITIES {
        store
            .create_virtual_scroll(None)
            .expect("the advertised live-entity capacity");
    }

    let overflow = store.retain(None, || panic!("a full store must not allocate GPUI state"));
    assert_eq!(overflow, Err(EntityLimitError));
    assert_eq!(store.len(), MAX_LIVE_ENTITIES);
}

#[test]
fn a_handle_from_another_store_does_not_resolve() {
    let first = EntityStore::try_new().expect("first store id");
    let second = EntityStore::try_new().expect("second store id");
    assert_ne!(first.id, second.id, "stores must not share an id");

    // Slot 0 of the other store. Without the store bits this would be a
    // valid index here, which is exactly the confusion the bits prevent.
    let foreign = second.handle(0);
    assert!(first.entity_id(foreign).is_none());
}

#[gpui::test]
fn released_and_cleared_handles_are_never_reissued(cx: &mut TestAppContext) {
    let mut store = EntityStore::try_new().expect("store id");
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window, cx);

    let first = context
        .update(|window, cx| store.create_input(None, None, None, window, cx))
        .expect("room");
    assert!(store.release(first));
    let second = context
        .update(|window, cx| store.create_input(None, None, None, window, cx))
        .expect("room");
    assert_ne!(first, second);
    assert!(store.input(first).is_none());
    assert!(store.input(second).is_some());

    store.clear();
    let third = context
        .update(|window, cx| store.create_input(None, None, None, window, cx))
        .expect("room");
    assert_ne!(second, third);
    assert!(store.input(second).is_none());
    assert!(store.input(third).is_some());
}

/// A focus handle is retained state like any other: released by handle,
/// released with its application, and never confused with an input.
#[gpui::test]
fn a_focus_handle_is_retained_and_released_like_any_other_entity(cx: &mut TestAppContext) {
    let mut store = EntityStore::try_new().expect("store id");
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window, cx);

    let focus = context
        .update(|_, cx| store.create_focus(None, cx))
        .expect("room");
    let input = context
        .update(|window, cx| store.create_input(None, None, None, window, cx))
        .expect("room");

    // The two kinds do not answer for each other, which is what stops a
    // script from rendering an input where it asked for a focus target.
    assert!(store.focus(focus).is_some());
    assert!(store.input(focus).is_none());
    assert!(store.focus(input).is_none());

    assert!(store.release(focus));
    assert!(store.focus(focus).is_none());
    assert!(store.input(input).is_some());
}

/// Single-line and multi-line state are two Rust types, and `Textarea::new`
/// will not take an `InputState`. A handle that resolved as either would
/// therefore be a crash waiting to be materialized, so the store keeps them
/// apart even though everything else about them is shared.
#[gpui::test]
fn a_textarea_handle_is_never_mistaken_for_an_input(cx: &mut TestAppContext) {
    let mut store = EntityStore::try_new().expect("store id");
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window, cx);

    let input = context
        .update(|window, cx| store.create_input(None, None, None, window, cx))
        .expect("room");
    let textarea = context
        .update(|window, cx| store.create_textarea(None, None, Some(4), None, window, cx))
        .expect("room");

    assert!(store.textarea(input).is_none());
    assert!(store.input(textarea).is_none());
    assert!(store.textarea(textarea).is_some());

    // Subscribing reaches both through the one method, which is the part
    // that would silently stop working if a variant were forgotten there.
    assert!(context.update(|window, cx| store.subscribe_input(
        textarea,
        InputEventName::Change,
        window,
        cx,
        |_, _, _| {}
    )));

    assert!(store.release(textarea));
    assert!(store.textarea(textarea).is_none());
    assert!(store.input(input).is_some());
}

#[gpui::test]
fn releasing_an_application_drops_only_its_entities(cx: &mut TestAppContext) {
    let mut store = EntityStore::try_new().expect("store id");
    let first_application = ApplicationGeneration::new(1);
    let second_application = ApplicationGeneration::new(2);
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window, cx);

    let first = context
        .update(|window, cx| {
            store.create_input(None, None, Some(first_application.clone()), window, cx)
        })
        .expect("room");
    let second = context
        .update(|window, cx| {
            store.create_input(None, None, Some(second_application.clone()), window, cx)
        })
        .expect("room");
    let focus = context
        .update(|_, cx| store.create_focus(Some(first_application.clone()), cx))
        .expect("room");

    store.release_application(&first_application).retire(cx);

    assert!(store.input(first).is_none());
    assert!(store.focus(focus).is_none());
    assert!(store.input(second).is_some());
}

#[test]
fn store_ids_stop_before_the_javascript_safe_namespace_would_wrap() {
    assert_eq!(
        allocate_store_id(MAX_STORE_ID),
        Some((MAX_STORE_ID, MAX_STORE_ID + 1))
    );
    assert_eq!(allocate_store_id(MAX_STORE_ID + 1), None);
}
