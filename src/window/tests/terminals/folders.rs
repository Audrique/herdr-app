#[test]
fn a_folder_is_asked_again_only_when_its_answer_could_have_changed() {
    use crate::window::FolderCheck;
    use crate::window::session::folders::{FOLDER_FALLBACK, recheck};
    use std::time::{Duration, Instant};
    let checked = |busy, repo, ago: Duration| FolderCheck {
        at: Instant::now() - ago,
        cwd: "/src".into(),
        busy,
        repo,
    };
    let (now, later) = (Duration::ZERO, FOLDER_FALLBACK + Duration::from_secs(1));
    assert!(recheck(None, "/src", false, false), "never asked");
    assert!(
        !recheck(Some(&checked(false, true, now)), "/src", false, true),
        "nothing happened"
    );
    assert!(
        recheck(Some(&checked(false, true, now)), "/elsewhere", false, false),
        "it moved"
    );
    assert!(
        recheck(Some(&checked(true, true, now)), "/src", false, false),
        "a command or turn ended"
    );
    assert!(
        !recheck(Some(&checked(false, true, now)), "/src", true, true),
        "one started"
    );
    assert!(
        recheck(Some(&checked(false, true, later)), "/src", false, true),
        "a repo, a minute on, in front"
    );
    assert!(
        !recheck(Some(&checked(false, true, later)), "/src", false, false),
        "not while the window is behind"
    );
    assert!(
        !recheck(Some(&checked(false, false, later)), "/src", false, true),
        "not a repo: never on a timer"
    );
}

#[test]
fn busy_is_an_agent_working_or_a_program_in_front_of_the_shell() {
    let rec = |status: &str, shell: bool, agent: bool| serde_json::json!({ "status": status, "program": { "shell": shell, "agent": agent } });
    assert!(
        crate::window::session::folders::busy(&rec("working", false, true)),
        "an agent's turn"
    );
    assert!(
        !crate::window::session::folders::busy(&rec("done", false, true)),
        "an agent started from a shell, its turn over"
    );
    assert!(
        crate::window::session::folders::busy(&rec("", false, false)),
        "vim in front of the shell"
    );
    assert!(
        !crate::window::session::folders::busy(&rec("", true, false)),
        "the shell's prompt"
    );
}
