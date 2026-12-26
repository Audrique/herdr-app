#[test]
fn a_titles_spinner_is_not_part_of_it() {
    use crate::terminal::connection::shown_title;
    assert_eq!(
        shown_title("\u{2733} Fix the tests"),
        "Fix the tests",
        "Claude Code's"
    );
    assert_eq!(shown_title("\u{280b} working"), "working", "braille");
    assert_eq!(shown_title("\u{25d0} \u{2733}  two of them"), "two of them");
    assert_eq!(
        shown_title("~/Projects/herdr"),
        "~/Projects/herdr",
        "a folder keeps its ~"
    );
    assert_eq!(
        shown_title("\u{03c0} - pi"),
        "\u{03c0} - pi",
        "a letter is no spinner"
    );
    assert_eq!(
        shown_title("\u{2733}"),
        "\u{2733}",
        "nothing after it: kept"
    );
    assert_eq!(
        shown_title("\u{2713} build"),
        "\u{2713} build",
        "a status icon stays"
    );
    assert_eq!(shown_title("\u{2717} build"), "\u{2717} build");
}

#[test]
fn a_spinner_after_a_short_prefix_is_not_part_of_it() {
    use crate::terminal::connection::shown_title;
    assert_eq!(
        shown_title("\u{03c0} \u{2839} fix the tests"),
        "\u{03c0} fix the tests",
        "omp's"
    );
    assert_eq!(
        shown_title("\u{03c0} \u{2827} fix the tests"),
        "\u{03c0} fix the tests",
        "every frame alike"
    );
    assert_eq!(
        shown_title("\u{03c0} \u{2839}"),
        "\u{03c0}",
        "nothing after it"
    );
    assert_eq!(
        shown_title("\u{2839} fix the tests"),
        "fix the tests",
        "codex's, in front"
    );
    assert_eq!(
        shown_title("\u{2733} Fix the tests"),
        "Fix the tests",
        "Claude Code's"
    );
    assert_eq!(
        shown_title("repo \u{00b7} branch"),
        "repo \u{00b7} branch",
        "a middle dot between words stays"
    );
    assert_eq!(
        shown_title("\u{03c0} \u{00b7} task"),
        "\u{03c0} \u{00b7} task",
        "only braille after a prefix"
    );
    assert_eq!(
        shown_title("herdr \u{2839} task"),
        "herdr \u{2839} task",
        "a word is no prefix"
    );
    assert_eq!(shown_title("\u{2839}"), "\u{2839}", "only a spinner: kept");
    assert_eq!(shown_title("\u{2839} \u{2838}"), "\u{2839} \u{2838}");
}
