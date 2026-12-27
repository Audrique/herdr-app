use super::super::{
    GitDependencyStore, MaterializedDependency,
    editor::{MARKER, write_stub},
};
use crate::tests::TempTree;
use std::path::PathBuf;

struct LinkFixture {
    _tree: TempTree,
    store: GitDependencyStore,
    app: PathBuf,
    cache: PathBuf,
}

impl LinkFixture {
    fn new() -> Self {
        let tree = TempTree::new("dependency-link");
        let root = tree.path();
        let cache = root.join("cache");
        let app = root.join("app");
        std::fs::create_dir_all(&app).expect("application directory");
        std::fs::create_dir_all(&cache).expect("cache directory");
        Self {
            store: GitDependencyStore::new(cache.clone()),
            _tree: tree,
            app,
            cache,
        }
    }

    fn checkout(&self, name: &str, commit: &str) -> MaterializedDependency {
        let root = self.cache.join("checkouts").join(name).join(commit);
        std::fs::create_dir_all(&root).expect("checkout directory");
        let root = root.canonicalize().unwrap();
        let entry = root.join("index.js");
        std::fs::write(&entry, "export const marker = 1;\n").expect("checkout entry");
        MaterializedDependency { root, entry }
    }

    fn link(&self, name: &str) -> PathBuf {
        self.app.join("node_modules").join(name)
    }

    fn link_all(&self, dependencies: &[(&str, &MaterializedDependency)]) -> usize {
        let map = dependencies
            .iter()
            .map(|(name, dependency)| ((*name).to_owned(), (*dependency).clone()))
            .collect();
        self.store
            .link_for_editor(&self.app, &map)
            .expect("linking is writable")
    }
}

#[test]
fn refresh_and_pruning_preserve_added_or_edited_files_in_editor_stubs() {
    for filename in ["notes.txt", "index.js", "package.json", MARKER] {
        let fixture = LinkFixture::new();
        let dependency = fixture.checkout("ui", "aaaa");
        let replacement = fixture.checkout("ui", "bbbb");
        let link = fixture.link("ui");
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        write_stub(&link, "ui", &dependency).unwrap();
        let local = link.join(filename);
        std::fs::write(&local, "local edit").unwrap();
        fixture.link_all(&[("ui", &replacement)]);
        fixture.link_all(&[]);
        assert_eq!(std::fs::read_to_string(local).unwrap(), "local edit");
    }
}

#[cfg(unix)]
#[test]
fn editor_links_do_not_follow_redirected_package_directories() {
    for directory in ["node_modules", "node_modules/@scope"] {
        let fixture = LinkFixture::new();
        let dependency = fixture.checkout("ui", "aaaa");
        let redirected = fixture.app.join(directory);
        std::fs::create_dir_all(redirected.parent().unwrap()).unwrap();
        let external = fixture.app.join("elsewhere");
        std::fs::create_dir(&external).unwrap();
        std::os::unix::fs::symlink(&external, &redirected).unwrap();
        fixture.link_all(&[("@scope/ui", &dependency)]);
        assert_eq!(std::fs::read_dir(external).unwrap().count(), 0);
    }
}

#[test]
fn repeated_refresh_preserves_a_current_editor_stub() {
    let fixture = LinkFixture::new();
    let dependency = fixture.checkout("ui", "aaaa");
    let link = fixture.link("ui");
    std::fs::create_dir_all(link.parent().unwrap()).unwrap();
    write_stub(&link, "ui", &dependency).unwrap();
    assert_eq!(fixture.link_all(&[("ui", &dependency)]), 0);
    fixture.link_all(&[]);
    assert!(!link.exists());
}

#[test]
fn linking_points_an_editor_at_the_checkout_the_runtime_will_load() {
    let fixture = LinkFixture::new();
    let dependency = fixture.checkout("omarchy-ui", "aaaa");

    let written = fixture.link_all(&[("omarchy-ui", &dependency)]);

    let link = fixture.link("omarchy-ui");
    assert_eq!(written, 1);
    assert_eq!(
        std::fs::canonicalize(link.join("index.js")).expect("the link resolves"),
        std::fs::canonicalize(&dependency.entry).expect("the entry exists")
    );
}

#[test]
fn linking_rewrites_nothing_when_the_checkout_has_not_moved() {
    let fixture = LinkFixture::new();
    let dependency = fixture.checkout("omarchy-ui", "aaaa");

    assert_eq!(fixture.link_all(&[("omarchy-ui", &dependency)]), 1);
    assert_eq!(fixture.link_all(&[("omarchy-ui", &dependency)]), 0);
}

#[test]
fn linking_repoints_when_the_selector_resolves_to_a_new_commit() {
    let fixture = LinkFixture::new();
    let before = fixture.checkout("omarchy-ui", "aaaa");
    let after = fixture.checkout("omarchy-ui", "bbbb");

    fixture.link_all(&[("omarchy-ui", &before)]);
    assert_eq!(fixture.link_all(&[("omarchy-ui", &after)]), 1);

    assert_eq!(
        std::fs::read_link(fixture.link("omarchy-ui")).expect("a link"),
        after.root
    );
}

#[test]
fn linking_removes_a_dependency_the_manifest_no_longer_declares() {
    let fixture = LinkFixture::new();
    let kept = fixture.checkout("omarchy-ui", "aaaa");
    let dropped = fixture.checkout("charts", "bbbb");

    fixture.link_all(&[("omarchy-ui", &kept), ("charts", &dropped)]);
    fixture.link_all(&[("omarchy-ui", &kept)]);

    assert!(std::fs::symlink_metadata(fixture.link("omarchy-ui")).is_ok());
    assert!(std::fs::symlink_metadata(fixture.link("charts")).is_err());
}

#[test]
fn linking_leaves_an_installed_package_of_the_same_name_alone() {
    let fixture = LinkFixture::new();
    let dependency = fixture.checkout("omarchy-ui", "aaaa");
    let installed = fixture.link("omarchy-ui");
    std::fs::create_dir_all(&installed).expect("an installed package");
    std::fs::write(installed.join("package.json"), "{}").expect("its manifest");

    assert_eq!(fixture.link_all(&[("omarchy-ui", &dependency)]), 0);

    assert!(
        std::fs::symlink_metadata(&installed)
            .expect("the installed package survives")
            .is_dir()
    );
    assert!(!installed.join(MARKER).exists());
}

#[test]
fn a_scoped_dependency_name_becomes_a_nested_link() {
    let fixture = LinkFixture::new();
    let dependency = fixture.checkout("ui", "aaaa");

    fixture.link_all(&[("@omarchy/ui", &dependency)]);

    assert_eq!(
        std::fs::read_link(fixture.link("@omarchy/ui")).expect("a nested link"),
        dependency.root
    );
}
