use super::*;
use crate::tests::model_with_one;

fn report(word: &str) -> AgentReport<'_> {
    AgentReport {
        word: Some(word),
        ..Default::default()
    }
}

#[test]
fn the_alert_and_sidebar_follow_the_same_attention_transitions() {
    let mut m = model_with_one();
    let cases = [
        // word, looking, status, alert
        ("idle", false, Status::Idle, None),
        ("working", false, Status::Working, None),
        ("blocked", true, Status::Blocked, Some(Alert::Blocked)),
        ("error", false, Status::Blocked, None),
        ("idle", false, Status::Done, Some(Alert::Done)),
        ("working", false, Status::Working, None),
        ("done", true, Status::Idle, None),
        ("blocked", false, Status::Blocked, Some(Alert::Blocked)),
        ("done", false, Status::Done, Some(Alert::Done)),
    ];
    for (word, looking, status, alert) in cases {
        let result = m.observe_agent("t1", report(word), looking);
        assert!(result.changed);
        assert_eq!(result.alert, alert, "{word}");
        assert_eq!(m.status("t1"), Some(status), "{word}");
    }
    m.mark_seen("t1");
    assert_eq!(m.status("t1"), Some(Status::Idle));
    m.observe_agent("t1", report("working"), false);
    assert_eq!(m.observe_agent("t1", Default::default(), false).alert, None);
    assert_eq!(m.status("t1"), None);
}

#[test]
fn only_our_own_agents_ring() {
    let mut m = model_with_one();
    for (addr, child, ours) in [
        ("vps/t7", false, false),
        ("t9", false, false),
        ("t1", true, false),
        ("t1", false, true),
    ] {
        m.observe_agent(addr, report("working"), false);
        let blocked = m.observe_agent(
            addr,
            AgentReport {
                child,
                ..report("blocked")
            },
            false,
        );
        assert_eq!(blocked.alert, ours.then_some(Alert::Blocked));
        let done = m.observe_agent(
            addr,
            AgentReport {
                child,
                ..report("idle")
            },
            false,
        );
        assert_eq!(done.alert, ours.then_some(Alert::Done));
    }
}

#[test]
fn a_shared_turn_overrides_local_attention_until_the_label_goes_away() {
    let mut m = model_with_one();
    let seen = |turn, seen_turn| AgentReport {
        turn,
        seen_turn,
        ..report("idle")
    };
    m.observe_agent("t1", report("working"), true);
    m.observe_agent("t1", seen(3, Some(2)), true);
    assert_eq!(m.status("t1"), Some(Status::Done));
    assert!(!m.observe_agent("t1", seen(3, Some(2)), true).changed);
    assert_eq!(m.share_seen_turn("t1"), Some(3));
    assert_eq!(m.share_seen_turn("t1"), None);
    assert_eq!(m.status("t1"), Some(Status::Idle));
    m.observe_agent("t1", report("working"), false);
    m.observe_agent("t1", seen(4, Some(4)), false);
    assert_eq!(m.status("t1"), Some(Status::Idle));
    m.observe_agent(
        "t1",
        AgentReport {
            turn: 4,
            seen_turn: Some(4),
            ..report("blocked")
        },
        false,
    );
    assert_eq!(m.status("t1"), Some(Status::Blocked));
    m.observe_agent("t1", seen(5, None), false);
    assert_eq!(m.status("t1"), Some(Status::Done));
}

#[test]
fn an_app_change_redraws_without_reordering_the_agent() {
    let mut m = model_with_one();
    m.observe_agent("t1", report("working"), false);
    let seq = m.agent("t1").unwrap().seq;
    let result = m.observe_agent(
        "t1",
        AgentReport {
            app: Some("codex"),
            ..report("working")
        },
        false,
    );
    assert!(result.changed);
    assert_eq!(result.alert, None);
    assert!(!m.observe_agent("t1", report("working"), false).changed);
    let agent = m.agent("t1").unwrap();
    assert_eq!(agent.app.as_deref(), Some("codex"));
    assert_eq!(agent.seq, seq);
}

#[test]
fn tab_status_uses_priority_latest_change_and_earliest_work() {
    let mut activity = TabActivity::default();
    for (word, since, expected) in [
        ("idle", 0, Status::Idle),
        ("working", 13, Status::Working),
        ("done", 7, Status::Done),
        ("working", 4, Status::Done),
        ("error", 9, Status::Blocked),
        ("working", 0, Status::Blocked),
    ] {
        activity.record(&Agent {
            word: Some(word.into()),
            since,
            seen: word != "done",
            ..Default::default()
        });
        assert_eq!(activity.status, Some(expected));
    }
    assert_eq!(activity.changed_at, Some(13));
    assert_eq!(activity.working_since, Some(4));
}
