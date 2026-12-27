use crate::window::tests::*;

#[cfg(unix)]
#[gpui::test]
fn a_failed_relaunch_does_not_stop_layout_saves(cx: &mut gpui::TestAppContext) {
    if !in_private_process(&[("PATH", "/no-relaunch-helper")]) {
        return;
    }
    let (view, cx) = open_heavy(cx, 0);
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            let reply = this.run_as("app.restart", serde_json::json!({}), false, window, cx);
            assert!(reply["error"].as_str().unwrap().contains("cannot restart"));
            assert!(!this.draining);
            assert!(!crate::window::QUITTING.load(std::sync::atomic::Ordering::SeqCst));
        })
    });
}

/// QuickJS frees evaluated modules only with their context, so each edit
/// leaves the replaced version in the window's VM. At 16 MiB a version the
/// 256 MiB ceiling fails a reload within twenty edits unless the window
/// moves its mods to a new VM first. The full VM and its code cache go away.
#[gpui::test]
fn repeated_mod_edits_start_a_new_vm_before_the_old_one_fills(cx: &mut gpui::TestAppContext) {
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_heavy(cx, 16);
    let first = view.update(cx, |this, _| {
        std::rc::Rc::downgrade(this.runtime.as_ref().unwrap())
    });
    for version in 1..=40 {
        assert_eq!(
            edit_heavy(&view, version, 16, cx),
            (1, vec![]),
            "edit {version}"
        );
    }
    assert!(
        first.upgrade().is_none(),
        "the replaced VM, with its code cache, is freed"
    );
    let share = view.update(cx, |this, _| this.runtime.as_ref().unwrap().memory_share());
    assert!(
        share < crate::window::views::recovery::RESTART_MODS_AT,
        "the current VM has room: {share}"
    );
}

/// One version fills more than half the VM, so the first edit cannot fit
/// beside it. The reload fails with out of memory. The window then loads
/// the saved code in a new VM instead of leaving the failed view.
#[gpui::test]
fn a_reload_that_runs_out_of_memory_starts_a_new_vm(cx: &mut gpui::TestAppContext) {
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_heavy(cx, 140);
    let first = view.update(cx, |this, _| {
        std::rc::Rc::downgrade(this.runtime.as_ref().unwrap())
    });
    assert!(
        view.update(cx, |this, _| this.runtime.as_ref().unwrap().memory_share())
            < crate::window::views::recovery::RESTART_MODS_AT
    );
    assert_eq!(edit_heavy(&view, 1, 140, cx), (1, vec![]));
    assert!(first.upgrade().is_none(), "the exhausted VM is freed");
}

#[gpui::test]
fn reload_errors_share_the_load_recovery_cap(cx: &mut gpui::TestAppContext) {
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_heavy(cx, 140);
    assert_eq!(edit_heavy(&view, 1, 140, cx), (1, vec![]));
    let fresh = view.update(cx, |this, _| {
        std::rc::Rc::downgrade(this.runtime.as_ref().unwrap())
    });
    let (loaded, errors) = edit_heavy(&view, 2, 140, cx);
    assert_eq!(loaded, 1, "a failed reload keeps the previous view");
    assert_eq!(errors.len(), 1, "the capped reload error is reported");
    view.update(cx, |this, _| {
        assert!(std::rc::Rc::ptr_eq(
            &fresh.upgrade().unwrap(),
            this.runtime.as_ref().unwrap()
        ));
        this.reload.last_recovery =
            Some(std::time::Instant::now() - std::time::Duration::from_secs(61));
    });
    assert_eq!(edit_heavy(&view, 3, 140, cx), (1, vec![]));
    assert!(fresh.upgrade().is_none(), "a later edit can recover again");
}

#[gpui::test]
fn unchanged_mod_events_do_not_restart_a_healthy_vm(cx: &mut gpui::TestAppContext) {
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_heavy(cx, 200);
    let first = view.update(cx, |this, _| {
        std::rc::Rc::downgrade(this.runtime.as_ref().unwrap())
    });
    std::fs::write(
        crate::workspace::app_dir().join("mods/heavy/gpui-kit.d.ts"),
        "generated",
    )
    .unwrap();
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.files_changed(
                vec!["mods/heavy".into(), "mods/heavy/main.js".into()],
                window,
                cx,
            );
        })
    });
    cx.run_until_parked();
    view.update(cx, |this, _| {
        assert!(std::rc::Rc::ptr_eq(
            &first.upgrade().unwrap(),
            this.runtime.as_ref().unwrap()
        ));
        assert!(this.copies.values().all(|c| c.error.is_none()));
    });
    assert_eq!(edit_heavy(&view, 1, 200, cx), (1, vec![]));
    assert!(
        first.upgrade().is_none(),
        "a real edit refreshes the healthy full VM"
    );
    assert_eq!(
        edit_heavy(&view, 2, 200, cx),
        (1, vec![]),
        "healthy proactive refreshes are not capped"
    );
}

#[gpui::test]
fn failed_mass_mounts_retry_on_a_fresh_vm(cx: &mut gpui::TestAppContext) {
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_heavy(cx, 140);
    let first = view.update(cx, |this, _| {
        std::rc::Rc::downgrade(this.runtime.as_ref().unwrap())
    });
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.chrome = serde_json::from_value(
                serde_json::json!({"id":"empty","type":"column","children":[]}),
            )
            .unwrap();
            this.sync_views(window, cx);
        })
    });
    assert_eq!(edit_heavy(&view, 1, 140, cx), (0, vec![]));
    let share = view.update(cx, |this, _| this.runtime.as_ref().unwrap().memory_share());
    eprintln!("heap share before mount: {share}");
    assert!(share < crate::window::views::recovery::RESTART_MODS_AT);
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.chrome = serde_json::from_value(serde_json::json!({
                "id":"many","type":"column","children": (0..20).map(|i| serde_json::json!({
                    "id":format!("copy{i}"),"type":"block","content":{"mod":"heavy"}
                })).collect::<Vec<_>>()
            }))
            .unwrap();
            this.sync_views(window, cx);
            eprintln!(
                "heap share after mount: {}",
                this.runtime.as_ref().unwrap().memory_share()
            );
        })
    });
    cx.run_until_parked();
    let (loaded, errors) = view.update(cx, |this, _| {
        (
            this.copies.values().filter(|c| c.root.is_some()).count(),
            this.copies
                .values()
                .filter_map(|c| c.error.clone())
                .collect::<Vec<_>>(),
        )
    });
    assert_eq!(loaded, 20, "{errors:?}");
    assert!(errors.is_empty());
    assert!(first.upgrade().is_none(), "the exhausted VM is freed");
}

#[gpui::test]
fn opaque_load_errors_near_the_limit_retry_only_once(cx: &mut gpui::TestAppContext) {
    if in_private_process(&[]) {
        check_failed_load_recovery(cx, 200, "throw null;");
    }
}

#[gpui::test]
fn oversized_mods_do_not_restart_forever(cx: &mut gpui::TestAppContext) {
    if in_private_process(&[]) {
        check_failed_load_recovery(cx, 1, &heavy_mod(0, 300));
    }
}

fn check_failed_load_recovery(cx: &mut gpui::TestAppContext, held_mib: usize, broken: &str) {
    let (view, cx) = open_heavy(cx, held_mib);
    let folder = crate::workspace::app_dir().join("mods/broken");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("mod.json"), r#"{"place":"none"}"#).unwrap();
    std::fs::write(folder.join("main.js"), broken).unwrap();
    crate::mods::set_shared("vmdead.sentinel".into(), serde_json::json!(42));
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.open_overlay(
                "dialog".into(),
                serde_json::json!({"kind":"dialog","mod":"heavy"}),
                window,
                cx,
            );
        })
    });
    let first = view.update(cx, |this, _| {
        std::rc::Rc::downgrade(this.runtime.as_ref().unwrap())
    });
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.sync_folders(window, cx);
            this.chrome = serde_json::from_value(serde_json::json!({
                "id":"root","type":"row","children":[
                    {"id":"heavy","type":"block","content":{"mod":"heavy"}},
                    {"id":"broken","type":"block","content":{"mod":"broken"}}
                ]
            }))
            .unwrap();
            this.sync_views(window, cx);
        })
    });
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert!(first.upgrade().is_none(), "a failed load gets one fresh VM");
    let fresh = view.update(cx, |this, _| {
        std::rc::Rc::downgrade(this.runtime.as_ref().unwrap())
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    view.update(cx, |this, _| {
        assert!(std::rc::Rc::ptr_eq(
            &fresh.upgrade().unwrap(),
            this.runtime.as_ref().unwrap()
        ));
        assert_eq!(this.copies.values().filter(|c| c.root.is_some()).count(), 2);
        assert_eq!(
            crate::mods::shared("vmdead.sentinel"),
            Some(serde_json::json!(42))
        );
        let errors: Vec<_> = this
            .copies
            .values()
            .filter_map(|c| c.error.as_ref())
            .collect();
        assert_eq!(errors.len(), 1, "the broken mod's error is still reported");
        if held_mib == 200 {
            assert!(
                this.runtime.as_ref().unwrap().memory_share()
                    >= crate::window::views::recovery::RESTART_MODS_AT
            );
            assert!(!errors[0].contains("out of memory"), "{errors:?}");
        }
    });
    cx.update(|window, cx| {
        let this = view.read(cx);
        let dialog = this.overlays.iter().find(|o| o.id == "dialog").unwrap();
        assert!(this.copies[&dialog.slot].root.is_some());
        assert!(
            dialog.focus.contains_focused(window, cx),
            "the reopened dialog keeps the keyboard"
        );
    });
}

#[gpui::test]
fn persistent_load_errors_do_not_restart_on_layout_switches(cx: &mut gpui::TestAppContext) {
    if !in_private_process(&[]) {
        return;
    }
    let home = crate::workspace::app_dir();
    std::fs::create_dir_all(home.join("layouts")).unwrap();
    for name in ["broken", "other"] {
        let folder = home.join("mods").join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("mod.json"), r#"{"place":"none"}"#).unwrap();
        std::fs::write(folder.join("main.js"), "export default class {").unwrap();
    }
    for (layout, bad) in [
        ("bad-a", "broken"),
        ("bad-b", "broken"),
        ("bad-other", "other"),
    ] {
        std::fs::write(
            home.join(format!("layouts/{layout}.json")),
            serde_json::json!({
                "id":"root","type":"row","children":[
                    {"id":"heavy","type":"block","content":{"mod":"heavy"}},
                    {"id":"bad","type":"block","content":{"mod":bad}}
                ]
            })
            .to_string(),
        )
        .unwrap();
    }
    let (view, cx) = open_heavy(cx, 200);
    let first = view.update(cx, |this, _| {
        std::rc::Rc::downgrade(this.runtime.as_ref().unwrap())
    });
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.sync_folders(window, cx);
            show_fixture(this, "bad-a", window, cx);
        })
    });
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert!(
        first.upgrade().is_none(),
        "the initial load failure gets one recovery"
    );
    let fresh = view.update(cx, |this, _| {
        std::rc::Rc::downgrade(this.runtime.as_ref().unwrap())
    });
    for (layout, expired) in [
        ("bad-b", false),
        ("bad-a", false),
        ("bad-other", false),
        ("bad-b", true),
    ] {
        if expired {
            view.update(cx, |this, _| {
                this.reload.last_recovery =
                    Some(std::time::Instant::now() - std::time::Duration::from_secs(61))
            });
        }
        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                show_fixture(this, layout, window, cx);
                this.files_changed(vec!["layouts/.state/bad-a.json".into()], window, cx);
                this.files_changed(vec!["mods/heavy".into()], window, cx);
            })
        });
        cx.run_until_parked();
        if layout == "bad-b" && !expired {
            let (_, errors) = edit_heavy(&view, 1, 200, cx);
            assert_eq!(
                errors.len(),
                2,
                "a real edit reports its reload error during the cooldown"
            );
            let (_, errors) = edit_heavy(&view, 2, 1, cx);
            assert_eq!(
                errors.len(),
                1,
                "a small repair can still reload in the current VM"
            );
        }
        view.update(cx, |this, _| {
            assert!(
                std::rc::Rc::ptr_eq(&fresh.upgrade().unwrap(), this.runtime.as_ref().unwrap()),
                "{layout} must not restart the VM"
            );
            assert!(
                this.runtime.as_ref().unwrap().memory_share()
                    >= crate::window::views::recovery::RESTART_MODS_AT
            );
            assert_eq!(
                this.copies.values().filter(|c| c.error.is_some()).count(),
                1
            );
            assert_eq!(this.copies.values().filter(|c| c.root.is_some()).count(), 1);
        });
    }
    std::fs::write(home.join("mods/broken/main.js"), "throw null;").unwrap();
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.files_changed(vec!["mods/broken/main.js".into()], window, cx);
        })
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    let state = view.update(cx, |this, _| {
        format!(
            "cooldown={:?} suppressed={:?} copies={:?}",
            this.reload.last_recovery.map(|t| t.elapsed()),
            this.reload.failed_loads,
            this.copies
                .values()
                .map(|c| (&c.inst.name, &c.error))
                .collect::<Vec<_>>()
        )
    });
    assert!(
        fresh.upgrade().is_none(),
        "its own source edit allows another recovery: {state}"
    );
    view.update(cx, |this, _| {
        assert_eq!(
            this.copies.values().filter(|c| c.error.is_some()).count(),
            1
        );
    });
}

/// A popup's copy loads when it opens, not with the layout's. When the
/// window moves its mods to a new VM, the open popup loads there too
/// instead of staying an empty frame that holds the keyboard.
#[gpui::test]
fn a_new_vm_loads_the_open_popup_again(cx: &mut gpui::TestAppContext) {
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_heavy(cx, 1);
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.open_overlay(
                "menu".into(),
                serde_json::json!({ "kind": "popup", "mod": "heavy" }),
                window,
                cx,
            )
        })
    });
    cx.run_until_parked();
    let popup = |view: &gpui::Entity<crate::window::AppWindow>,
                 cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| {
            let this = view.read(cx);
            let o = this
                .overlays
                .iter()
                .find(|o| o.id == "menu")
                .expect("the popup stays open");
            let copy = this.copies.get(&o.slot);
            (
                copy.is_some_and(|c| c.root.is_some() && c.error.is_none()),
                o.focus.contains_focused(window, cx),
            )
        })
    };
    assert_eq!(
        popup(&view, cx),
        (true, true),
        "the popup shows its mod and holds the keyboard"
    );
    let note = serde_json::json!({ "kind": "toast", "notification": { "title": "Saved", "body": "", "level": "info" } });
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.open_overlay("note".into(), note, window, cx)
        })
    });
    let first = view.update(cx, |this, _| {
        std::rc::Rc::downgrade(this.runtime.as_ref().unwrap())
    });
    cx.update(|window, cx| view.update(cx, |this, cx| this.restart_mods(window, cx)));
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert!(first.upgrade().is_none(), "the old VM is freed");
    assert_eq!(
        popup(&view, cx),
        (true, true),
        "on the new VM the popup shows its mod again"
    );
    assert!(
        view.update(cx, |this, _| !this.overlays.iter().any(|o| o.id == "note")),
        "a toast is not shown twice"
    );
    assert_eq!(
        view.update(cx, |this, _| this
            .copies
            .values()
            .filter(|c| c.root.is_some())
            .count()),
        2,
        "the block and the popup"
    );
}
