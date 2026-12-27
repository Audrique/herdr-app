use super::*;

#[test]
fn converted_paths_decode_utf16le_and_require_an_absolute_destination() {
    let bytes: Vec<u8> = "\u{feff}/home/日本語/file\r\n"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(
        converted_path(&bytes, "fixture", Direction::Guest).unwrap(),
        "/home/日本語/file"
    );
    assert!(converted_path(b"relative\n", "fixture", Direction::Guest).is_err());
    for name in ["", "relative", r"C:relative", r"\orphan", r"\\server"] {
        assert!(
            converted_path(name.as_bytes(), "fixture", Direction::Host).is_err(),
            "{name:?}"
        );
    }
    for name in [
        r"C:\app",
        r"\\wsl$\Ubuntu\home",
        r"\\?\UNC\wsl.localhost\Ubuntu",
    ] {
        assert_eq!(
            converted_path(name.as_bytes(), "fixture", Direction::Host).unwrap(),
            name
        );
    }
}

#[test]
fn path_cache_hits_are_scoped_to_distro_direction_and_literal_path() {
    let cache = Mutex::new(VecDeque::new());
    assert_eq!(
        cached_path(&cache, "Ubuntu", Direction::Host, "/home/a b", || Ok(
            "UNC".into()
        ))
        .unwrap(),
        "UNC"
    );
    assert_eq!(
        cached_path(&cache, "Ubuntu", Direction::Host, "/home/a b", || panic!(
            "cache hit must not spawn"
        ))
        .unwrap(),
        "UNC"
    );
    for (distro, direction, path) in [
        ("Debian", Direction::Host, "/home/a b"),
        ("Ubuntu", Direction::Guest, "/home/a b"),
        ("Ubuntu", Direction::Host, "/home/A b"),
    ] {
        assert_eq!(
            cached_path(&cache, distro, direction, path, || Ok("other".into())).unwrap(),
            "other"
        );
    }
    assert_eq!(cache.lock().unwrap().len(), 4);
}

#[test]
fn path_cache_evicts_oldest_and_retries_failed_conversions() {
    let cache = Mutex::new(VecDeque::new());
    assert!(
        cached_path(&cache, "Ubuntu", Direction::Guest, "bad", || Err(
            "starting".into()
        ))
        .is_err()
    );
    assert!(cache.lock().unwrap().is_empty());
    assert_eq!(
        cached_path(&cache, "Ubuntu", Direction::Guest, "bad", || Ok(
            "recovered".into()
        ))
        .unwrap(),
        "recovered"
    );
    for n in 0..PATH_CACHE_CAP {
        cached_path(&cache, "Ubuntu", Direction::Guest, &n.to_string(), || {
            Ok(format!("/{n}"))
        })
        .unwrap();
    }
    assert_eq!(cache.lock().unwrap().len(), PATH_CACHE_CAP);
    assert_eq!(
        cached_path(&cache, "Ubuntu", Direction::Guest, "bad", || Ok(
            "new probe".into()
        ))
        .unwrap(),
        "new probe"
    );
    assert_eq!(cache.lock().unwrap().len(), PATH_CACHE_CAP);
    let recent = (PATH_CACHE_CAP - 1).to_string();
    assert_eq!(
        cached_path(&cache, "Ubuntu", Direction::Guest, &recent, || panic!(
            "recent entry must remain"
        ))
        .unwrap(),
        format!("/{recent}")
    );
}

#[cfg(windows)]
#[test]
#[ignore = "requires a Windows host with an installed WSL distribution"]
fn windows_wslpath_round_trip_uses_real_mounts() {
    let mut cmd = host_command();
    cmd.args(["--list", "--quiet"]);
    let Ok(out) = run(cmd, WSL_TIMEOUT) else {
        eprintln!("skipping: WSL is unavailable");
        return;
    };
    if !out.status.success() {
        eprintln!("skipping: WSL is unavailable");
        return;
    }
    let output = decode_output(&out.stdout);
    let Some(distro) = output
        .lines()
        .map(str::trim)
        .find(|name| !name.is_empty() && !name.to_ascii_lowercase().starts_with("docker-desktop"))
    else {
        eprintln!("skipping: no WSL distribution installed");
        return;
    };
    let host = std::env::temp_dir();
    let guest = linux_path(&host, distro).unwrap();
    let back = host_path(Path::new(&guest), distro).unwrap();
    assert_eq!(host.canonicalize().unwrap(), back.canonicalize().unwrap());
}

#[test]
fn rejects_guest_names_that_windows_would_alias_before_conversion() {
    for path in [
        r"/home/alice/back\slash.txt",
        "/mnt/c/../c/note.txt",
        "/home/alice/note ",
        "/home/alice/note.",
        "/home/alice/dir./note",
    ] {
        assert!(
            host_path_with(Path::new(path), |_| panic!(
                "unsafe path must not reach Windows"
            ))
            .is_err(),
            "{path}"
        );
    }
    assert_eq!(
        host_path_with(Path::new("/home/alice/./.brain/note.txt"), |path| {
            assert_eq!(path, "/home/alice/./.brain/note.txt");
            Ok(r"\\wsl.localhost\Ubuntu\home\alice\.brain\note.txt".into())
        })
        .unwrap(),
        PathBuf::from(r"\\wsl.localhost\Ubuntu\home\alice\.brain\note.txt")
    );
}

#[test]
fn converts_between_windows_and_wsl_paths() {
    let literal = "/home/alice/O'Brien \\src ";
    assert_eq!(linux_path(Path::new(literal), "Ubuntu").unwrap(), literal);
    let drive = Path::new(r"C:\Users\Alice Smith\project ");
    assert_eq!(
        linux_path_with(drive, "Ubuntu", |_| Ok(
            "/drives/c/Users/Alice Smith/project ".into()
        ))
        .unwrap(),
        "/drives/c/Users/Alice Smith/project "
    );
    assert!(linux_path_with(drive, "Ubuntu", |_| Err("drive not mounted".into())).is_err());
    assert_eq!(
        linux_path(Path::new("/home/alice/src"), "Ubuntu").unwrap(),
        "/home/alice/src"
    );
    assert_eq!(
        linux_path(
            Path::new(r"\\wsl.localhost\Ubuntu\home\alice\repo"),
            "Ubuntu"
        )
        .unwrap(),
        "/home/alice/repo"
    );
    assert_eq!(
        linux_path(Path::new(r"\\wsl$\ubuntu\home\alice"), "Ubuntu").unwrap(),
        "/home/alice"
    );
    assert_eq!(
        linux_path(Path::new(r"\\wsl.localhost\Ubuntu"), "Ubuntu").unwrap(),
        "/"
    );
    assert_eq!(
        linux_path(
            Path::new(r"\\?\UNC\WSL.LOCALHOST\Ubuntu\home\alice"),
            "Ubuntu"
        )
        .unwrap(),
        "/home/alice"
    );

    for (guest, converted) in [
        (
            "/home/alice/repo",
            r"\\wsl.localhost\Ubuntu\home\alice\repo",
        ),
        ("/", r"\\wsl.localhost\Ubuntu\"),
        // With automount disabled, /mnt/c is an ordinary guest directory.
        (
            "/mnt/c/Users/alice",
            r"\\wsl.localhost\Ubuntu\mnt\c\Users\alice",
        ),
        // A custom automount root must use the converter's drive result.
        ("/drives/c/Users/alice", r"C:\Users\alice"),
    ] {
        let result = host_path_with(Path::new(guest), |path| {
            assert_eq!(path, guest);
            Ok(converted.into())
        })
        .unwrap();
        assert_eq!(result, PathBuf::from(converted));
    }
    assert_eq!(
        host_path(Path::new(r"C:\Users\alice"), "Ubuntu").unwrap(),
        PathBuf::from(r"C:\Users\alice")
    );
}
