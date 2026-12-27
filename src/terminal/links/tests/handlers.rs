use super::*;

#[test]
fn rules_match_the_link_kind_and_full_destination_in_layout_order() {
    let localhost = rules(json!([
        {"kind": "url", "pattern": "^https?://localhost(?::[0-9]+)?(?:[/?#]|$)"},
        {"kind": "url", "pattern": "#anchor$"}
    ]));
    let active = [
        ("specialist".into(), localhost.clone()),
        (
            "viewer".into(),
            rules(json!([{"kind": "file", "pattern": "\\.png$"}])),
        ),
        (
            "browser".into(),
            rules(json!([{"kind": "url", "pattern": "^https?:"}])),
        ),
        ("specialist".into(), localhost),
    ]
    .to_vec();
    let url = "http://localhost:8123/view.png?a=1#anchor";
    let hit = resolve(url, None, true).click(&active).unwrap();
    let payload = json!({"kind":"url", "raw":url, "url":url});
    assert_eq!(
        hit.handlers,
        [
            ("specialist".to_owned(), payload.clone()),
            ("browser".to_owned(), payload)
        ]
    );
    assert_eq!(hit.native, Some(Target::Url(url.into())));

    let other = resolve("http://localhost.example.com", None, false)
        .click(&active)
        .unwrap();
    assert_eq!(
        other
            .handlers
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>(),
        ["browser"]
    );
    let foreign = "file://server/plot.png";
    let hit = resolve(foreign, None, false).click(&active).unwrap();
    assert_eq!(
        hit.handlers,
        [(
            "viewer".to_owned(),
            json!({"kind":"file", "raw":foreign, "path":null})
        )]
    );
    assert_eq!(hit.native, Some(Target::Url(foreign.into())));
}

#[test]
fn handlers_use_the_native_match_and_opener_destination() {
    let scratch = crate::test_home();
    let cwd = scratch.path();
    for name in [
        "src/main.rs",
        "plot.png",
        "test folder/file.txt",
        "folder/file.txt",
        "peer/t7",
    ] {
        let path = cwd.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }
    #[cfg(unix)]
    std::fs::write(cwd.join("src/main.rs:7"), "").unwrap();
    let literal = if cfg!(unix) {
        "./src/main.rs:7"
    } else {
        "./src/main.rs"
    };
    let active = vec![(
        "editor".into(),
        rules(json!([
            {"kind": "url", "pattern": r"^(?:https?://localhost:|tel:|file://nas/)"},
            {"kind": "file", "pattern": r"\.(png|rs|txt|ini)$|^(\./src/main\.rs:7|src/\.\.)$"}
        ])),
    )];
    let unmatched = vec![(
        "unused".into(),
        rules(json!([{"kind":"file","pattern":"^$"},{"kind":"url","pattern":"^$"}])),
    )];
    let plot = cwd.join("plot.png");
    let (_, encoded) = uri_paths(&plot);
    let file_uri = format!("file://localhost{encoded}");
    let upper_uri = format!("FiLe://LOCALHOST{encoded}");

    // No pointer means an OSC 8 link. Check the same target without handlers,
    // with no matching rule and after a matched handler passes.
    let check = |text: &str,
                 pointer: Option<&str>,
                 remote,
                 payload: Option<Value>,
                 native: Option<Target>,
                 after_pass: Option<Target>| {
        let raw = match pointer {
            Some(word) => {
                let at = text.find(word).unwrap() + word.len() - 1;
                find(text, at).map(|range| &text[range])
            }
            None => Some(text),
        };
        let click =
            |rules: &[Handler]| raw.and_then(|raw| resolve(raw, Some(cwd), remote).click(rules));
        let original = native.map(native_click);
        assert_eq!(click(&[]), original, "no handlers for {text}");
        assert_eq!(click(&unmatched), original, "no rule matched {text}");
        let expected = match payload {
            Some(payload) => {
                assert_eq!(raw, payload["raw"].as_str(), "{text}");
                Some(Click {
                    handlers: vec![("editor".into(), payload)],
                    native: after_pass,
                })
            }
            None => after_pass.map(native_click),
        };
        assert_eq!(
            click(&active),
            expected,
            "handler and opener for {text}, remote={remote}"
        );
    };

    let url = |raw: &str| Some(Target::Url(raw.into()));
    let full = "http://localhost:8123/view.png?a=1#anchor";
    let nas = "file://nas/tmp/plot.png";
    for (text, pointer, raw, remote) in [
        (
            "(http://localhost:8080/docs)",
            Some("docs"),
            "http://localhost:8080/docs",
            false,
        ),
        (full, None, full, true),
        ("tel:12345", Some("12345"), "tel:12345", false),
        (nas, Some("plot.png"), nas, false),
    ] {
        let payload = json!({"kind":"url", "raw":raw,"url":raw});
        check(text, pointer, remote, Some(payload), url(raw), url(raw));
    }

    for (text, pointer, raw, path, position) in [
        (
            "src/main.rs:12:5: error",
            Some("main.rs"),
            "src/main.rs:12:5",
            Some("src/main.rs"),
            Some((12, Some(5))),
        ),
        (
            "src/main.rs:0:5",
            Some("main.rs"),
            "src/main.rs:0:5",
            Some("src/main.rs"),
            None,
        ),
        (
            "src/main.rs:12:0",
            Some("main.rs"),
            "src/main.rs:12:0",
            Some("src/main.rs"),
            Some((12, None)),
        ),
        (
            "./src/main.rs:7",
            Some("main.rs"),
            "./src/main.rs:7",
            Some(literal),
            (!cfg!(unix)).then_some((7, None)),
        ),
        ("src/..", Some(".."), "src/..", Some("src/.."), None),
        (
            "./test folder/file.txt",
            Some("file.txt"),
            "./test folder/file.txt",
            Some("./test folder/file.txt"),
            None,
        ),
        (
            "--out=$PWD/plot.png",
            Some("plot.png"),
            "$PWD/plot.png",
            Some("plot.png"),
            None,
        ),
        ("./x.png", Some("x.png"), "./x.png", None, None),
        (
            "./gone.rs:42:7",
            Some("gone.rs"),
            "./gone.rs:42:7",
            None,
            Some((42, Some(7))),
        ),
        (
            file_uri.as_str(),
            None,
            file_uri.as_str(),
            Some("plot.png"),
            None,
        ),
    ] {
        let path = path.map(|file| cwd.join(file));
        let mut payload = json!({"kind":"file","raw":raw,"path":path});
        if let Some((line, column)) = position {
            payload["line"] = line.into();
            if let Some(column) = column {
                payload["column"] = column.into();
            }
        }
        let native = path.map(Target::File);
        check(text, pointer, false, Some(payload), native.clone(), native);
    }

    // Even when a remote spelling exists on this machine, handlers must
    // never receive a local path or fall back to a desktop file on pass.
    let file = |path: &str| Some(Target::File(cwd.join(path)));
    for (raw, pointer, native) in [
        ("./plot.png", Some("plot.png"), file("./plot.png")),
        ("./x.png", Some("x.png"), None),
        (file_uri.as_str(), None, file("plot.png")),
        (upper_uri.as_str(), None, url(&upper_uri)),
        (
            "file:C:/Windows/win.ini",
            Some("win.ini"),
            url("file:C:/Windows/win.ini"),
        ),
        (
            "FiLe:C:/Windows/win.ini",
            None,
            url("FiLe:C:/Windows/win.ini"),
        ),
        (
            r"file:C:\Windows\win.ini",
            None,
            url(r"file:C:\Windows\win.ini"),
        ),
    ] {
        let payload = json!({"kind":"file","raw":raw,"path":null});
        check(raw, pointer, true, Some(payload), native, None);
    }
    let outside = "https://example.com/outside";
    check(
        outside,
        Some("outside"),
        false,
        None,
        url(outside),
        url(outside),
    );
    check(
        "can't open plot.png",
        Some("plot.png"),
        false,
        None,
        None,
        None,
    );
    check("peer/t7", Some("t7"), false, None, None, None);
    let at = "peer/t7".len() - 1;
    assert_eq!(
        terminal_address(&"peer/t7"[word("peer/t7", at).unwrap()], "t1", ["peer/t7"]).as_deref(),
        Some("peer/t7")
    );
}

#[test]
fn dispatch_keeps_passing_in_order_and_stops_on_handled_or_error() {
    use std::{
        future::{Future, ready},
        pin::pin,
        task::{Context, Poll, Waker},
    };

    for (second, expected, calls) in [
        (Ok("pass"), Ok(false), 3),
        (Ok("handled"), Ok(true), 2),
        (
            Ok("invalid"),
            Err((
                "second".to_owned(),
                "handleLink returned \"invalid\"; expected \"handled\" or \"pass\"".into(),
            )),
            2,
        ),
        (
            Err("tunnel failed"),
            Err(("second".to_owned(), "tunnel failed".into())),
            2,
        ),
    ] {
        let mut visited = Vec::new();
        let handlers = [
            ("first".into(), Ok("pass")),
            ("second".into(), second),
            ("third".into(), Ok("pass")),
        ];
        {
            let mut future = pin!(dispatch(handlers, |name, result| {
                visited.push(name.to_owned());
                ready(result.map(str::to_owned).map_err(str::to_owned))
            }));
            assert_eq!(
                future
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop())),
                Poll::Ready(expected)
            );
        }
        assert_eq!(visited, ["first", "second", "third"][..calls]);
    }
}
