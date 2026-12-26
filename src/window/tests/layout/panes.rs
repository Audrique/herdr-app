use crate::window::tests::*;

#[gpui::test]
fn pane_ring_follows_keyboard_focus(cx: &mut gpui::TestAppContext) {
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "unused",
        "",
        serde_json::json!({
            "id": "pane", "type": "block", "content": { "terminal": "t1" }
        }),
    );
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.focused_pane = Some("pane".into());
            let pane = this.pane_focus("pane", cx).unwrap();
            pane.focus(window, cx);
            assert!(this.focused_path(window, cx).contains("pane"));
            let input = cx.focus_handle();
            input.focus(window, cx);
            assert!(this.focused_path(window, cx).is_empty());
            assert_eq!(this.focused_pane.as_deref(), Some("pane"));
            pane.focus(window, cx);
            assert!(this.focused_path(window, cx).contains("pane"));
        })
    });
    cx.deactivate_window();
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            assert!(this.focused_path(window, cx).contains("pane"));
        })
    });
}

/// A frame's `veil` fades every pane but the tab's selected one. It
/// follows the selection, not the keyboard: a dialog or input taking the
/// keyboard veils nothing more. A zoomed tab shows one pane, unveiled.
#[gpui::test]
fn the_veil_covers_the_panes_that_are_not_selected(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "unused",
        "",
        json!({
            "id": "main", "type": "block", "content": { "tab": "active", "pane": { "veil": 0.5 } }
        }),
    );
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.model.add_space(
                "s1",
                "one",
                "",
                crate::model::Tab::new("a", "a", "pa", "t1"),
            );
            assert!(this.model.split("pa", crate::layout::Axis::Row, "pb", "t2"));
            this.model.select_tab("a");
            assert!(this.model.focus_pane("pa"));
            this.sync_views(window, cx);
            let veils = |this: &crate::window::AppWindow| {
                let v = this.pane_frame().and_then(|f| f.style.veil);
                (this.veil(v, "pa"), this.veil(v, "pb"))
            };
            assert_eq!(veils(this), (None, Some(0.5)));
            let input = cx.focus_handle();
            input.focus(window, cx);
            assert_eq!(
                veils(this),
                (None, Some(0.5)),
                "the keyboard elsewhere veils nothing more"
            );
            assert!(this.model.focus_pane("pb"));
            this.sync_views(window, cx);
            assert_eq!(veils(this), (Some(0.5), None));
        })
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let veiled = cx
        .update(|_, cx| view.read_with(cx, |this, _| this.bounds.borrow().get("pa").copied()))
        .expect("pa was painted");
    cx.simulate_click(veiled.center(), Default::default());
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            assert_eq!(
                this.model.focused_pane().as_deref(),
                Some("pa"),
                "a click goes through the veil"
            );
            assert_eq!(
                (this.veil(Some(0.5), "pa"), this.veil(Some(0.5), "pb")),
                (None, Some(0.5))
            );
            // Zooming the other pane selects it: it's the one drawn.
            this.run("pane.zoom", json!({ "pane": "pb" }), window, cx);
            assert_eq!(this.model.focused_pane().as_deref(), Some("pb"));
            assert_eq!(
                (this.veil(Some(0.5), "pa"), this.veil(Some(0.5), "pb")),
                (None, None),
                "a zoomed tab isn't veiled"
            );
        })
    });
}

#[gpui::test]
fn terminal_viewports_track_visible_splits(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "unused",
        "",
        json!({
            "id": "main", "type": "block", "content": { "tab": "active" }
        }),
    );
    let (left, right) = cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.model.add_space(
                "s1",
                "one",
                "",
                crate::model::Tab::new("a", "a", "pa", "t1"),
            );
            assert!(this.model.split("pa", crate::layout::Axis::Row, "pb", "t2"));
            for addr in ["t1", "t2"] {
                this.inventory
                    .live
                    .insert(addr.into(), json!({"address": addr}));
            }
            this.sync_views(window, cx);
            (this.terms["pa"].view.clone(), this.terms["pb"].view.clone())
        })
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        let a = left.read(cx).viewport().unwrap();
        let b = right.read(cx).viewport().unwrap();
        assert!(a.right() <= b.left());
        view.update(cx, |this, cx| {
            this.run("pane.zoom", json!({ "pane": "pa" }), window, cx);
        });
        window.draw(cx).clear(cx);
        assert!(left.read(cx).viewport().unwrap().right() > a.right());
        assert!(right.read(cx).viewport().is_none());
    });
}

#[gpui::test]
fn pane_background_tracks_the_drawable_alternate_screen(cx: &mut gpui::TestAppContext) {
    use crate::layout::{Content, Kind};
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let probe = r#"
import { View, div } from "gpui-kit";
import { panes, props, setShared } from "herdr";
export default class Probe extends View {
  render() {
    setShared("probe.color", panes().find(p => p.pane === props().pane).program_background);
    return div().size_full();
  }
}
"#;
    let (view, cx) = open_window(
        cx,
        "probe",
        probe,
        json!({
            "id": "main", "type": "block", "content": {
                "tab": "active",
                "pane": {"lone": true, "radius": 0, "header": {
                    "content": {"mod": "probe"}, "program_background": true
                }}
            }
        }),
    );
    let term = cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.model.add_space(
                "s1",
                "one",
                "",
                crate::model::Tab::new("a", "a", "pa", "t1"),
            );
            this.inventory
                .live
                .insert("t1".into(), json!({"address": "t1"}));
            this.sync_views(window, cx);
            this.terms["pa"].view.clone()
        })
    });
    let draw = |cx: &mut gpui::VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    };
    draw(cx);
    assert_eq!(crate::mods::shared("probe.color"), Some(json!(null)));

    let fill = |rows, rgb| {
        (1..=rows)
            .map(|row| format!("\x1b[{row};1H\x1b[48;2;{rgb}m\x1b[2K"))
            .collect::<String>()
    };
    let output = |cx: &mut gpui::VisualTestContext, bytes: &[u8]| {
        term.update(cx, |t, cx| t.ingest_test_output(bytes, cx));
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(34));
        draw(cx);
    };
    let rows = term.update(cx, |t, _| t.dimensions().1);
    let blue = fill(rows, "24;87;149");
    let red = fill(rows, "173;55;79");
    output(cx, format!("\x1b[?1049h{blue}\x1b[?2026h{red}").as_bytes());
    assert_eq!(crate::mods::shared("probe.color"), Some(json!("#185795")));
    output(cx, b"\x1b[?2026l");
    assert_eq!(crate::mods::shared("probe.color"), Some(json!("#ad374f")));
    output(cx, b"\x1b[?2026h\x1b[?1049l");
    assert_eq!(crate::mods::shared("probe.color"), Some(json!("#ad374f")));
    output(cx, b"\x1b[?2026l");
    assert_eq!(crate::mods::shared("probe.color"), Some(json!(null)));

    term.update(cx, |t, cx| {
        t.ingest_test_output(format!("\x1b[?1049h{blue}").as_bytes(), cx);
        t.ingest_test_output(b"\x1b[?1049l", cx);
    });
    draw(cx);
    assert_eq!(crate::mods::shared("probe.color"), Some(json!(null)));

    // A picker covers most cells but leaves the surrounding program visible.
    output(cx, format!("\x1b[?1049h{blue}").as_bytes());
    let (cols, rows) = term.update(cx, |t, _| t.dimensions());
    let fill_popup = " ".repeat(usize::from(cols - 4));
    let popup: String = (3..rows - 1)
        .map(|row| format!("\x1b[{row};3H\x1b[48;2;173;55;79m{fill_popup}"))
        .collect();
    output(cx, popup.as_bytes());
    assert_eq!(crate::mods::shared("probe.color"), Some(json!("#185795")));

    // Shrinking truncates the blue part of this screen without any program output.
    let red_strip = " ".repeat(10);
    let strip: String = (1..=rows)
        .map(|row| format!("\x1b[{row};1H\x1b[48;2;173;55;79m{red_strip}"))
        .collect();
    output(cx, format!("{blue}{strip}").as_bytes());
    assert_eq!(crate::mods::shared("probe.color"), Some(json!("#185795")));
    let height = cx.update(|window, _| window.viewport_size().height);
    cx.simulate_resize(gpui::size(gpui::px(88.), height));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(term.update(cx, |t, _| t.dimensions().0) <= 10);
    assert_eq!(
        term.update(cx, |t, _| t.program_background()),
        Some(crate::terminal::vt::Rgb(173, 55, 79))
    );
    assert_eq!(crate::mods::shared("probe.color"), Some(json!("#ad374f")));

    // Ghostty releases the hold during resize. The first resized draw is normal.
    output(cx, b"\x1b[?2026h\x1b[?1049l");
    assert_eq!(crate::mods::shared("probe.color"), Some(json!("#ad374f")));
    cx.simulate_resize(gpui::size(gpui::px(184.), height));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert_eq!(term.update(cx, |t, _| t.program_background()), None);
    assert_eq!(crate::mods::shared("probe.color"), Some(json!(null)));

    let rows = term.update(cx, |t, _| t.dimensions().1);
    let mixed: String = (1..=rows)
        .map(|row| {
            let rgb = if row <= rows * 3 / 5 {
                "173;55;79"
            } else {
                "24;87;149"
            };
            format!("\x1b[{row};1H\x1b[48;2;{rgb}m\x1b[2K")
        })
        .collect();
    output(
        cx,
        format!("\x1b[?1049h\x1b]11;#234567\x07{mixed}").as_bytes(),
    );
    assert_eq!(crate::mods::shared("probe.color"), Some(json!(null)));
    output(cx, b"\x1b[49m\x1b[2J");
    assert_eq!(crate::mods::shared("probe.color"), Some(json!("#234567")));
    output(cx, mixed.as_bytes());
    assert_eq!(crate::mods::shared("probe.color"), Some(json!(null)));
    output(cx, b"\x1b]111\x07");
    output(
        cx,
        format!("\x1b[?1049h{}", fill(rows, "24;87;149")).as_bytes(),
    );
    assert_eq!(crate::mods::shared("probe.color"), Some(json!("#185795")));
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            let Kind::Block {
                content: Content::Tab {
                    pane: Some(frame), ..
                },
            } = &mut this.chrome.kind
            else {
                panic!("expected a pane frame")
            };
            frame.header.as_mut().unwrap().program_background = false;
            this.sync_views(window, cx);
        })
    });
    draw(cx);
    assert_eq!(crate::mods::shared("probe.color"), Some(json!(null)));
}
