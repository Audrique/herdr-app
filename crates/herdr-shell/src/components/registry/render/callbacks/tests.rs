use super::*;

#[gpui::test]
fn component_callback_reports_a_released_runtime(cx: &mut gpui::TestAppContext) {
    use gpui::{Empty, VisualTestContext};
    use std::ops::Deref;

    let callback = ComponentCallback {
        runtime: Weak::new(),
        id: 0,
    };
    let window = cx.add_window(|_, _| Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let error = context
        .update(|window, cx| callback.invoke_value_with(&[], window, cx))
        .unwrap_err();
    assert!(error.to_string().contains("runtime has been released"));
}
