use super::*;
use crate::typings::tests::base_declarations;

/// Refreshing writes once and then leaves the file alone.
///
/// The second half is what makes this safe to run on every launch: an editor
/// watching the directory is not woken, and a checkout whose files are
/// read-only is not an error nobody can act on.
#[test]
fn refresh_writes_once_and_then_says_nothing() {
    let temp = crate::tests::TempTree::new("refresh");
    let directory = temp.path();

    let written = refresh(directory, &base_declarations()).expect("the first refresh");
    assert_eq!(
        written.as_deref(),
        Some(directory.join(FILE_NAME).as_path())
    );
    assert_eq!(
        std::fs::read_to_string(directory.join(FILE_NAME)).expect("the file"),
        base_declarations()
    );

    assert_eq!(
        refresh(directory, &base_declarations()).expect("the second refresh"),
        None,
        "an up-to-date file must not be rewritten"
    );

    // A stale one is replaced, which is the case this exists for.
    std::fs::write(directory.join(FILE_NAME), "// from an older runtime\n").expect("overwriting");
    assert!(
        refresh(directory, &base_declarations())
            .expect("the third refresh")
            .is_some()
    );
}

#[test]
fn write_application_creates_the_file_beside_an_application() {
    let temp = crate::tests::TempTree::new("typings");
    let directory = temp.path().join("missing");
    let written = write_type_declarations(&directory, &crate::FrozenComponentRegistry::default())
        .expect("declarations are writable");
    let path = directory.join(FILE_NAME);

    assert_eq!(
        written,
        vec![directory.join(CONFIG_FILE_NAME), path.clone()]
    );
    assert_eq!(path.file_name().unwrap(), FILE_NAME);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), base_declarations());
}

#[test]
fn an_existing_editor_configuration_is_never_replaced() {
    let temp = crate::tests::TempTree::new("typings-config");
    let directory = temp.path();
    std::fs::write(directory.join(TYPESCRIPT_CONFIG_FILE_NAME), "{}").expect("a tsconfig");

    write_type_declarations(directory, &crate::FrozenComponentRegistry::default())
        .expect("declarations are writable");

    assert!(!directory.join(CONFIG_FILE_NAME).exists());
    assert_eq!(
        std::fs::read_to_string(directory.join(TYPESCRIPT_CONFIG_FILE_NAME)).unwrap(),
        "{}"
    );
}

#[cfg(unix)]
#[test]
fn write_application_does_not_follow_directory_symlinks_outside_the_root() {
    use std::os::unix::fs::symlink;

    let temp = crate::tests::TempTree::new("directory-link");
    let root = temp.path().join("app");
    let outside = temp.path().join("outside");
    std::fs::create_dir_all(&root).expect("application root");
    std::fs::create_dir_all(&outside).expect("outside directory");
    std::fs::write(
        outside.join("escape.js"),
        "import { View } from 'gpui-kit';",
    )
    .expect("outside script");
    symlink(&outside, root.join("escape")).expect("directory symlink");

    write_type_declarations(&root, &crate::FrozenComponentRegistry::default())
        .expect("root declarations");

    assert!(root.join(FILE_NAME).is_file());
    assert!(
        !outside.join(FILE_NAME).exists(),
        "the declaration writer must stay inside the application root"
    );
}

#[cfg(unix)]
#[test]
fn refresh_does_not_follow_a_declaration_file_symlink() {
    use std::os::unix::fs::symlink;

    let temp = crate::tests::TempTree::new("file-link");
    let root = temp.path().join("app");
    let outside = temp.path().join("outside.txt");
    std::fs::create_dir_all(&root).expect("application root");
    std::fs::write(&outside, "do not replace").expect("outside target");
    symlink(&outside, root.join(FILE_NAME)).expect("declaration symlink");

    let error =
        refresh(&root, &base_declarations()).expect_err("a declaration symlink must be refused");
    assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
    assert_eq!(
        std::fs::read_to_string(&outside).expect("outside target"),
        "do not replace"
    );
}

#[test]
fn refresh_replaces_a_linked_declaration_without_truncating_the_other_file() {
    let temp = crate::tests::TempTree::new("declaration-hard-link");
    let other = temp.path().join("notes");
    let declaration = temp.path().join(FILE_NAME);
    std::fs::write(&other, "personal notes").unwrap();
    std::fs::hard_link(&other, &declaration).unwrap();
    let current = base_declarations();
    assert_eq!(
        refresh(temp.path(), &current).unwrap(),
        Some(declaration.clone())
    );
    assert_eq!(std::fs::read_to_string(&declaration).unwrap(), current);
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "personal notes");
}

#[cfg(unix)]
#[test]
fn editor_config_creation_preserves_dangling_links() {
    let temp = crate::tests::TempTree::new("editor-link");
    let target = temp.path().join("missing.json");
    let config = temp.path().join(CONFIG_FILE_NAME);
    std::os::unix::fs::symlink(&target, &config).unwrap();
    assert_eq!(write_editor_config(temp.path()).unwrap(), None);
    assert_eq!(std::fs::read_link(&config).unwrap(), target);
    assert!(!target.exists());
}

#[test]
fn every_importing_directory_gets_the_same_declarations_and_one_editor_project() {
    let temp = crate::tests::TempTree::new("nested-types");
    temp.write("views/details/main.js", "import { View } from 'gpui-kit';");
    temp.write("unrelated/index.js", "export const key = 123;");
    temp.write(
        "node_modules/pkg/main.js",
        "import { View } from 'gpui-kit';",
    );
    let root = temp.path();
    let nested = root.join("views/details");
    let catalog = crate::FrozenComponentRegistry::default();
    let written = write_type_declarations(root, &catalog).unwrap();
    assert_eq!(
        written,
        vec![
            root.join(CONFIG_FILE_NAME),
            root.join(FILE_NAME),
            nested.join(FILE_NAME)
        ]
    );
    assert_eq!(
        std::fs::read(root.join(FILE_NAME)).unwrap(),
        std::fs::read(nested.join(FILE_NAME)).unwrap()
    );
    assert!(write_type_declarations(root, &catalog).unwrap().is_empty());
}
