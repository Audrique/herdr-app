use super::super::{
    GitDependency, GitDependencyStore,
    fixture::{GitFixture, git},
    git::{git_command, mirror_key, run},
};
use serde_json::json;
use std::sync::{Arc, Barrier};

impl GitFixture {
    fn branch(&self) -> GitDependency {
        serde_json::from_value(json!({"git":self.remote,"branch":"main"})).unwrap()
    }

    fn package_dependency(&self, reference: Option<&str>) -> GitDependency {
        let mut source = format!("file://{}", self.remote.display());
        if let Some(reference) = reference {
            source.push('#');
            source.push_str(reference);
        }
        serde_json::from_value(json!(source)).unwrap()
    }
}

#[test]
fn large_git_output_is_drained_while_the_process_runs() {
    let fixture = GitFixture::new();
    let data = "x".repeat(2 * 1024 * 1024);
    fixture.commit(&data, "larger than a pipe");
    let mut git = git_command();
    git.current_dir(&fixture.remote)
        .args(["show", "HEAD:index.js"]);
    let output = run("example", "read blob", &mut git).unwrap();
    assert_eq!(output.len(), data.len());
}

#[test]
fn an_annotated_tag_and_its_commit_share_the_checkout() {
    let fixture = GitFixture::new();
    fixture.commit("export const v = 1;", "tagged");
    git(&fixture.remote, &["tag", "-a", "v1", "-m", "first"]);
    let store = GitDependencyStore::new(fixture.cache.clone());
    let load = |reference| {
        store
            .materialize("ui", &fixture.package_dependency(Some(reference)))
            .unwrap()
    };
    assert_eq!(load("v1").root, load(&fixture.head()).root);
}

#[test]
fn package_dependencies_resolve_branch_tag_commit_ish_and_remote_head() {
    let fixture = GitFixture::new();
    fixture.commit("export const version = 1;", "tagged");
    let tagged_commit = fixture.head();
    git(&fixture.remote, &["tag", "v1"]);
    fixture.commit("export const version = 2;", "current");
    let store = GitDependencyStore::new(fixture.cache.clone());

    for (reference, expected) in [
        (Some("main"), "export const version = 2;"),
        (Some("v1"), "export const version = 1;"),
        (Some(tagged_commit.as_str()), "export const version = 1;"),
        (None, "export const version = 2;"),
    ] {
        let dependency = fixture.package_dependency(reference);
        let package = store
            .materialize("omarchy-ui", &dependency)
            .expect("the Git reference should resolve");
        assert_eq!(std::fs::read_to_string(package.entry).unwrap(), expected);
    }
}

#[test]
fn package_dependencies_read_package_main_or_default_to_index_js() {
    let custom = GitFixture::new();
    custom.write("dist/public.js", "export const entry = 'package main';");
    custom.write("package.json", r#"{ "main": "dist/public.js" }"#);
    custom.commit_all("custom package entry");
    let package = GitDependencyStore::new(custom.cache.clone())
        .materialize("omarchy-ui", &custom.package_dependency(Some("main")))
        .expect("package.json main should select the entry");
    assert_eq!(
        std::fs::read_to_string(package.entry).unwrap(),
        "export const entry = 'package main';"
    );

    let defaulted = GitFixture::new();
    defaulted.commit(
        "export const entry = 'index default';",
        "default package entry",
    );
    let package = GitDependencyStore::new(defaulted.cache.clone())
        .materialize("omarchy-ui", &defaulted.package_dependency(Some("main")))
        .expect("a missing package.json should default to index.js");
    assert_eq!(
        std::fs::read_to_string(package.entry).unwrap(),
        "export const entry = 'index default';"
    );
}

#[test]
fn malformed_or_non_string_package_main_is_rejected() {
    for (package_json, expected) in [
        ("{ not JSON", "valid JSON"),
        (r#"{ "main": 42 }"#, "string"),
        (r#"{ "main": null }"#, "string"),
    ] {
        let fixture = GitFixture::new();
        fixture.write("index.js", "export const executed = true;");
        fixture.write("package.json", package_json);
        fixture.commit_all("invalid package manifest");

        let error = GitDependencyStore::new(fixture.cache.clone())
            .materialize("omarchy-ui", &fixture.package_dependency(Some("main")))
            .expect_err("an invalid package manifest must fail before execution");
        assert!(error.to_string().contains("package.json"), "{error:#}");
        assert!(error.to_string().contains(expected), "{error:#}");
    }
}

#[test]
fn package_main_must_name_a_file_confined_to_the_checkout() {
    for (main, expected) in [("../private.js", "inside"), ("dist", "file")] {
        let fixture = GitFixture::new();
        fixture.write("dist/nested.js", "export const nested = true;");
        fixture.write(
            "package.json",
            &serde_json::json!({ "main": main }).to_string(),
        );
        fixture.commit_all("unsafe package entry");

        let error = GitDependencyStore::new(fixture.cache.clone())
            .materialize("omarchy-ui", &fixture.package_dependency(Some("main")))
            .expect_err("package main must resolve to an in-checkout file");
        assert!(error.to_string().contains(expected), "{error:#}");
    }
}

#[test]
fn a_branch_dependency_refreshes_to_the_remote_head_on_each_materialization() {
    let fixture = GitFixture::new();
    fixture.commit("export const version = 1;", "first");
    let dependency = fixture.branch();
    let store = GitDependencyStore::new(fixture.cache.clone());

    let first = store
        .materialize("omarchy-ui", &dependency)
        .expect("first checkout");
    assert_eq!(
        std::fs::read_to_string(&first.entry).unwrap(),
        "export const version = 1;"
    );

    fixture.commit("export const version = 2;", "second");
    let second = store
        .materialize("omarchy-ui", &dependency)
        .expect("updated checkout");
    assert_eq!(
        std::fs::read_to_string(&second.entry).unwrap(),
        "export const version = 2;"
    );
    assert_eq!(
        std::fs::read_to_string(&first.entry).unwrap(),
        "export const version = 1;",
        "a refresh must not mutate a checkout retained by an older module generation"
    );
}

#[test]
fn a_tag_dependency_stays_at_the_tagged_commit() {
    let fixture = GitFixture::new();
    fixture.commit("export const version = 1;", "tagged");
    git(&fixture.remote, &["tag", "v1"]);
    fixture.commit("export const version = 2;", "later");
    let dependency = serde_json::from_value(json!({"git":fixture.remote,"tag":"v1"})).unwrap();
    let store = GitDependencyStore::new(fixture.cache.clone());

    let package = store
        .materialize("omarchy-ui", &dependency)
        .expect("tag checkout");
    assert_eq!(
        std::fs::read_to_string(&package.entry).unwrap(),
        "export const version = 1;"
    );
}

#[test]
fn concurrent_materializations_publish_one_valid_checkout() {
    let fixture = GitFixture::new();
    fixture.commit("export const version = 1;", "first");
    let dependency = fixture.branch();
    let barrier = Arc::new(Barrier::new(2));

    let workers: Vec<_> = (0..2)
        .map(|_| {
            let cache = fixture.cache.clone();
            let dependency = dependency.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                GitDependencyStore::new(cache)
                    .materialize("omarchy-ui", &dependency)
                    .expect("concurrent checkout")
            })
        })
        .collect();
    let packages: Vec<_> = workers
        .into_iter()
        .map(|worker| worker.join().expect("materialization worker"))
        .collect();

    assert_eq!(packages[0].root, packages[1].root);
    assert_eq!(
        std::fs::read_to_string(&packages[0].entry).unwrap(),
        "export const version = 1;"
    );
}

#[test]
fn a_cached_mirror_with_the_wrong_origin_is_refused() {
    let fixture = GitFixture::new();
    fixture.commit("export const version = 1;", "first");
    let dependency = fixture.branch();
    let store = GitDependencyStore::new(fixture.cache.clone());
    store
        .materialize("omarchy-ui", &dependency)
        .expect("initial checkout");
    let mirror = std::fs::read_dir(fixture.cache.join("mirrors"))
        .expect("mirror directory")
        .next()
        .expect("one mirror")
        .expect("mirror entry")
        .path();
    git(&mirror, &["remote", "set-url", "origin", "/wrong/remote"]);

    let error = store
        .materialize("omarchy-ui", &dependency)
        .expect_err("a cache may not silently change repository identity");
    assert!(error.to_string().contains("cache origin"), "{error:#}");
}

#[test]
fn a_cached_mirror_accepts_its_raw_origin_when_git_rewrites_the_effective_url() {
    let fixture = GitFixture::new();
    fixture.commit("export const version = 1;", "first");
    let raw_origin = "https://example.invalid/fixture/ui";
    let dependency = serde_json::from_value(json!({"git":raw_origin,"branch":"main"})).unwrap();
    let store = GitDependencyStore::new(fixture.cache.clone());
    let remote_key = mirror_key(raw_origin);
    let mirror = fixture
        .cache
        .join("mirrors")
        .join(format!("{remote_key}.git"));
    std::fs::create_dir_all(mirror.parent().expect("mirror parent")).expect("mirror parent");
    git(
        mirror.parent().expect("mirror parent"),
        &[
            "clone",
            "--mirror",
            "--",
            fixture.remote.to_str().expect("UTF-8 fixture remote"),
            mirror.to_str().expect("UTF-8 mirror path"),
        ],
    );
    git(&mirror, &["remote", "set-url", "origin", raw_origin]);
    let rewrite_key = format!("url.{}.insteadOf", fixture.remote.display());
    git(&mirror, &["config", &rewrite_key, raw_origin]);

    let package = store
        .materialize("omarchy-ui", &dependency)
        .expect("a URL rewrite must not change the configured origin identity");
    assert_eq!(
        std::fs::read_to_string(package.entry).unwrap(),
        "export const version = 1;"
    );
}

#[cfg(unix)]
#[test]
fn a_package_cannot_follow_an_entry_or_manifest_symlink_outside_its_checkout() {
    let fixture = GitFixture::new();
    let outside = fixture.cache.with_file_name("outside");
    std::fs::write(&outside, "{}").unwrap();
    for file in ["index.js", "package.json"] {
        let link = fixture.remote.join(file);
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        let err = super::super::package::resolve_entry("ui", None, &fixture.remote).unwrap_err();
        assert!(err.to_string().contains("inside its checkout"), "{err:#}");
        std::fs::remove_file(link).unwrap();
    }
}
