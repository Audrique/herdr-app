use crate::terminal::input::scroll::{
    ScrollTarget, pages_to_lines, scroll_state_changed, scroll_target,
};
use serde_json::{Value, json};

#[test]
fn scroll_refreshes_only_when_leaving_or_reaching_end_or_alternate_screen() {
    for (previous, current, changed) in [
        (Some(0), Some(10), true),
        (Some(10), Some(0), true),
        (Some(10), Some(20), false),
        (Some(20), Some(10), false),
        (Some(0), Some(0), false),
        (Some(10), Some(10), false),
        (Some(0), None, true),
        (Some(10), None, true),
        (None, Some(0), true),
        (None, Some(10), true),
        (None, None, false),
    ] {
        assert_eq!(
            scroll_state_changed(previous, current),
            changed,
            "{previous:?} -> {current:?}"
        );
    }
}

#[test]
fn the_scroll_thumb_maps_the_viewport_into_its_track() {
    use crate::terminal::input::scroll::scrollbar_thumb as thumb;
    // No scrollback: no thumb.
    assert_eq!(thumb(40, 0, 40, 100.0, 4.0), None);
    // Half the scrollable area visible: a half-height thumb at the top.
    assert_eq!(thumb(80, 0, 40, 100.0, 4.0), Some((0.0, 50.0)));
    // At the bottom it reaches the track's end.
    assert_eq!(thumb(80, 40, 40, 100.0, 4.0), Some((50.0, 50.0)));
    // A huge scrollback still leaves a grabbable thumb.
    assert_eq!(thumb(10_000, 0, 40, 100.0, 4.0), Some((0.0, 4.0)));
}

#[test]
fn scrollbar_lane_survives_zero_and_small_padding_without_resizing() {
    use gpui::{Bounds, point, px, size};
    let bounds = Bounds::new(point(px(20.0), px(30.0)), size(px(400.0), px(200.0)));
    for padding in [0.0, 1.0, 2.0, 14.0] {
        for remainder in [0.0, 0.5, 7.0] {
            let origin = bounds.origin + point(px(padding), px(padding));
            let width = px(400.0 - padding * 2.0 - remainder);
            let lane =
                crate::terminal::input::scroll::scrollbar_lane(bounds, origin, width, px(160.0));
            assert!(lane.size.width >= px(8.0));
            assert_eq!(lane.origin.x + lane.size.width, px(420.0));
            assert_eq!(lane.origin.y, origin.y);
            assert_eq!(lane.size.height, px(160.0));
        }
    }
}

#[test]
fn track_click_centers_the_thumb_and_preserves_a_thumb_grab() {
    use crate::terminal::input::scroll::{
        scrollbar_grab_at as grab, scrollbar_row_at as row_at, scrollbar_thumb as thumb,
    };
    let (top, len) = thumb(1000, 800, 40, 100.0, 4.0).unwrap();
    assert_eq!(grab(top, len, top + 1.0), 1.0);
    let offset = grab(top, len, 50.0);
    assert_eq!(offset, len / 2.0);
    assert_eq!(row_at(1000, 40, 100.0, 4.0, 50.0 - offset), 480);
    assert_eq!(row_at(1000, 40, 100.0, 4.0, -offset), 0);
    assert_eq!(row_at(1000, 40, 100.0, 4.0, 100.0 - offset), 960);
}

#[test]
fn a_scroll_thumb_drag_round_trips_to_a_row() {
    use crate::terminal::input::scroll::{scrollbar_row_at as row_at, scrollbar_thumb as thumb};
    let (track, min) = (100.0, 4.0);
    // The track's ends are the scrollback's ends.
    assert_eq!(row_at(80, 40, track, min, 0.0), 0);
    assert_eq!(row_at(80, 40, track, min, track), 40);
    // A thumb's painted top reads back as its own offset.
    let (top, _) = thumb(80, 25, 40, track, min).unwrap();
    assert_eq!(row_at(80, 40, track, min, top), 25);
}

#[test]
fn scroll_takes_exactly_one_of_lines_pages_or_to() {
    assert_eq!(
        scroll_target(&json!({ "lines": -5 })),
        Ok(ScrollTarget::Lines(-5))
    );
    assert_eq!(
        scroll_target(&json!({ "pages": -0.5 })),
        Ok(ScrollTarget::Pages(-0.5))
    );
    assert_eq!(
        scroll_target(&json!({ "to": "top" })),
        Ok(ScrollTarget::Top)
    );
    assert_eq!(
        scroll_target(&json!({ "to": "bottom", "terminal": "t1" })),
        Ok(ScrollTarget::Bottom)
    );
    assert_eq!(
        scroll_target(&json!({ "lines": null, "to": "top" })),
        Ok(ScrollTarget::Top),
        "null is omitted"
    );
}

#[test]
fn scroll_names_missing_and_repeated_targets() {
    let needs_one = "terminal.scroll needs one of lines, pages, to";
    assert_eq!(scroll_target(&json!({})), Err(needs_one.into()));
    assert_eq!(
        scroll_target(&json!({ "terminal": "t1", "lines": null })),
        Err(needs_one.into())
    );
    assert_eq!(
        scroll_target(&json!({ "lines": 1, "to": "top" })),
        Err("terminal.scroll takes one of lines, pages, to, not lines and to".into())
    );
    assert_eq!(
        scroll_target(&json!({ "lines": 1, "pages": 1, "to": "top" })),
        Err("terminal.scroll takes one of lines, pages, to, not lines and pages and to".into())
    );
}

#[test]
fn scroll_rejects_values_the_target_does_not_take() {
    let error = |args: Value| scroll_target(&args).unwrap_err();
    assert_eq!(
        error(json!({ "lines": 1.5 })),
        "terminal.scroll lines is not a whole number: 1.5"
    );
    assert_eq!(
        error(json!({ "lines": "5" })),
        "terminal.scroll lines is not a whole number: \"5\""
    );
    assert_eq!(
        error(json!({ "pages": "half" })),
        "terminal.scroll pages is not a finite number: \"half\""
    );
    assert_eq!(
        error(json!({ "to": "middle" })),
        "terminal.scroll to is \"top\" or \"bottom\", not \"middle\""
    );
    assert_eq!(
        error(json!({ "to": 5 })),
        "terminal.scroll to is \"top\" or \"bottom\", not 5"
    );
}

#[test]
fn pages_become_whole_lines_of_the_terminals_rows() {
    assert_eq!(pages_to_lines(1.0, 24), 24);
    assert_eq!(pages_to_lines(-1.0, 24), -24);
    assert_eq!(pages_to_lines(-0.5, 24), -12);
    assert_eq!(
        pages_to_lines(-0.5, 25),
        -13,
        "half of an odd row count rounds away from zero"
    );
    assert_eq!(pages_to_lines(0.02, 24), 0);
}
