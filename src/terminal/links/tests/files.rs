use super::*;

#[test]
fn guest_file_urls_convert_decoded_paths_before_opening() {
    let scratch = crate::test_home();
    let file = scratch.path().join("guest");
    std::fs::write(&file, "").unwrap();
    let active = vec![(
        "viewer".into(),
        rules(json!([{"kind":"file", "pattern":r"\.txt$"}])),
    )];
    let raw = "FiLe://LOCALHOST/home/test/sub/../a%20b%23.txt";
    let resolve = |raw| {
        resolve_guest_url(raw, |path| {
            assert_eq!(path, Path::new("/home/test/sub/../a b#.txt"));
            Ok((file.clone(), PathBuf::from("/home/test/a b#.txt")))
        })
    };
    let hit = resolve(raw).click(&active).unwrap();
    assert_eq!(hit.native, Some(Target::File(file.clone())));
    assert_eq!(
        hit.handlers[0].1,
        json!({"kind":"file", "raw":raw, "path":"/home/test/a b#.txt"})
    );
    std::fs::remove_file(&file).unwrap();
    let hit = resolve(raw).click(&active).unwrap();
    assert_eq!(hit.native, None);
    assert_eq!(
        hit.handlers[0].1,
        json!({"kind":"file", "raw":raw, "path":null})
    );
    let missing = resolve_guest_url("file:///C:/notes.txt", |path| {
        assert_eq!(path.as_os_str(), "/C:/notes.txt");
        Err("not in the guest".into())
    });
    assert_eq!(missing.native, None);
    assert_eq!(
        resolve_guest_url("file:///home/test/missing", |_| Err("unavailable".into())).native,
        None
    );
    assert_eq!(
        resolve_guest_url("https://example.com", |_| panic!("not a file")).native,
        Some(Target::Url("https://example.com".into()))
    );
}

#[test]
fn line_ranges_and_anchors_after_a_path_are_not_part_of_it() {
    let scratch = crate::test_home();
    let dir = scratch.path();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "").unwrap();
    let file = Some(Target::File(dir.join("src/main.rs")));
    for link in [
        "src/main.rs:5-12",
        "src/main.rs#L42",
        "src/main.rs#L5-L12",
        "src/main.rs#L5-12",
        "src/main.rs#L5-12.",
    ] {
        let text = format!("see {link} now");
        assert_eq!(
            find(&text, 4).map(|range| &text[range]),
            Some(link),
            "{link}"
        );
        assert_eq!(native_target(link, Some(dir)), file, "{link}");
        assert_eq!(resolve(link, Some(dir), true).native, None, "{link}");
    }
    for link in ["src/main.rs:5-x", "src/main.rs#Lx", "src/main.rs#5"] {
        assert_eq!(native_target(link, Some(dir)), None, "{link}");
    }
    let (slashed, _) = uri_paths(&dir.join("src/main.rs"));
    let anchored_uri = format!("file://{slashed}#L5-L12");
    assert_eq!(native_target(&anchored_uri, None), file);
    assert_eq!(resolve(&anchored_uri, None, true).native, file);
    for suffix in [":5-12", ":42"] {
        let uri = format!("file://{slashed}{suffix}");
        assert_eq!(native_target(&uri, None), file, "{suffix}");
        assert_eq!(
            resolve(&uri, None, true).native,
            Some(Target::Url(uri.clone())),
            "{suffix}"
        );
    }
}

#[test]
fn file_uris_offer_both_views_and_keep_the_local_opener() {
    let scratch = crate::test_home();
    let dir = scratch.path();
    std::fs::write(dir.join("plot.png"), "").unwrap();
    let (slashed, encoded) = uri_paths(dir);
    let active = vec![
        (
            "files".into(),
            rules(json!([{"kind":"file", "pattern":r"\.png$"}])),
        ),
        (
            "urls".into(),
            rules(json!([{"kind":"url", "pattern":"(?i)^file:"}])),
        ),
    ];
    let urls_only = vec![active[1].clone()];
    let drive_uri = "file:C:/Windows/win.ini";
    assert_eq!(
        resolve(drive_uri, None, true)
            .click(&urls_only)
            .unwrap()
            .native,
        None
    );
    let unmatched = vec![(
        "unused".into(),
        rules(json!([{"kind":"url", "pattern":"^https:"}])),
    )];
    let existing = file_url_path(&format!("{slashed}/plot.png"));
    for (name, exists) in [("plot.png", true), ("missing.png", false)] {
        let variants = [
            (format!("file:{encoded}/{name}"), "", true),
            (format!("file://{encoded}/{name}"), "", true),
            (
                format!("file://localhost{encoded}/{name}"),
                "localhost",
                true,
            ),
            (format!("file://host{encoded}/{name}"), "host", false),
            (format!(r"file:\\nas\share\{name}"), "nas", false),
            (format!(r"file://\\nas\share\{name}"), "", false),
            #[cfg(windows)]
            (format!("file:%2F%2Fnas%2Fshare%2F{name}"), "", false),
            #[cfg(windows)]
            (
                format!("file:%5C%5C%3F%5CUNC%5Cnas%5Cshare%5C{name}"),
                "",
                false,
            ),
            #[cfg(windows)]
            (format!("file:%5C%5C.%5Cdevice%5C{name}"), "", false),
            (format!("FiLe:{name}"), "", false),
        ];
        for (raw, authority, can_verify_local) in variants {
            let (host, spelling) = handler_file_uri(&raw).unwrap();
            assert_eq!(host, authority, "{raw}");
            if host.is_empty() && !can_verify_local {
                // Check the guard before the click can reach a filesystem probe.
                let path = file_url_path(&decode_file_url_path(spelling).unwrap());
                assert!(!can_verify_handler_path(&path), "{raw}");
            }
            let original = native_target(&raw, None);
            for remote in [false, true] {
                let verified = exists && !remote && can_verify_local;
                let hit = resolve(&raw, None, remote).click(&active).unwrap();
                let path = verified.then(|| existing.to_str().unwrap());
                let url = json!({"kind":"url", "raw":raw, "url":raw});
                let file = json!({"kind":"file", "raw":raw, "path":path});
                let native = if remote { None } else { original.clone() };
                assert_eq!(
                    hit.handlers,
                    [("files".to_owned(), file), ("urls".to_owned(), url.clone())],
                    "{raw}"
                );
                assert_eq!(hit.native, native, "{raw}");

                let hit = resolve(&raw, None, remote).click(&urls_only).unwrap();
                assert_eq!(hit.handlers, [("urls".to_owned(), url)], "{raw}");
                assert_eq!(hit.native, native, "{raw}");
                assert_eq!(
                    resolve(&raw, None, remote).click(&unmatched),
                    original.clone().map(native_click),
                    "{raw}"
                );
            }
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_non_utf8_path_is_null_in_the_payload_and_exact_for_a_pass() {
    use std::os::unix::ffi::OsStringExt;

    let scratch = crate::test_home();
    let dir = scratch.path();
    let cwd = dir.join(std::ffi::OsString::from_vec(b"assets-\xff".to_vec()));
    std::fs::create_dir_all(&cwd).unwrap();
    std::fs::write(cwd.join("plot.png"), "").unwrap();
    let active = vec![(
        "files".into(),
        rules(json!([{"kind":"file", "pattern":r"\.png$"}])),
    )];
    let raw = "./plot.png";
    let hit = resolve(raw, Some(&cwd), false).click(&active).unwrap();
    assert_eq!(
        hit.handlers[0].1,
        json!({"kind":"file", "raw":raw, "path":null})
    );
    assert_eq!(hit.native, Some(Target::File(cwd.join(raw))));

    let uri = format!("file://{}/assets-%FF/plot.png", dir.display());
    let hit = resolve(&uri, None, false).click(&active).unwrap();
    assert_eq!(
        hit.handlers[0].1,
        json!({"kind":"file", "raw":uri, "path":null})
    );
    assert_eq!(hit.native, Some(Target::Url(uri)));
}

#[test]
fn files_resolve_only_when_they_exist() {
    let scratch = crate::test_home();
    let dir = scratch.path();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "").unwrap();
    let file = Target::File(dir.join("src/main.rs"));
    assert_eq!(native_target("src/main.rs", Some(dir)), Some(file.clone()));
    assert_eq!(
        native_target("src/main.rs:42:7", Some(dir)),
        Some(file.clone())
    );
    assert_eq!(native_target("src/main.rs.", Some(dir)), Some(file.clone()));
    assert_eq!(
        native_target("src/.", Some(dir)),
        Some(Target::File(dir.join("src/.")))
    );
    assert_eq!(
        native_target("src/..", Some(dir)),
        Some(Target::File(dir.join("src/..")))
    );
    assert_eq!(
        native_target("$PWD/src/main.rs", Some(dir)),
        Some(file.clone())
    );
    assert_eq!(
        native_target(dir.join("src/main.rs").to_str().unwrap(), None),
        Some(file)
    );
    assert_eq!(native_target("src/gone.rs", Some(dir)), None);
    assert_eq!(native_target("src/main.rs", None), None);
    assert_eq!(
        native_target("https://a.com/x", None),
        Some(Target::Url("https://a.com/x".into()))
    );
    #[cfg(unix)]
    {
        let dotted = dir.join("src/main.rs.");
        std::fs::write(&dotted, "").unwrap();
        assert_eq!(
            native_target("src/main.rs.", Some(dir)),
            Some(Target::File(dotted))
        );
    }
}

#[test]
fn file_urls_open_as_the_file_they_name() {
    let scratch = crate::test_home();
    let dir = scratch.path();
    let path = dir.join("测试 #1.txt");
    std::fs::write(&path, "").unwrap();
    // As programs write them: every byte outside the unreserved set encoded.
    let (slashed, encoded) = uri_paths(&path);
    let file = Some(Target::File(path.clone()));
    assert_eq!(native_target(&format!("file://{encoded}"), None), file);
    assert_eq!(
        native_target(&format!("file://localhost{encoded}"), None),
        file
    );
    assert_eq!(
        native_target(&format!("file://{}", slashed.replace('#', "%23")), None),
        file
    );
    for url in [
        format!("file://{encoded}.gone"),
        format!("file://{encoded}%ZZ"),
        format!("file://{encoded}%23L5"),
        format!("file://{encoded}%3A5-12"),
        format!("file://{encoded}:5%2D12"),
        format!("file://box{encoded}"),
    ] {
        assert_eq!(
            native_target(&url, None),
            Some(Target::Url(url.clone())),
            "{url}"
        );
    }
}
