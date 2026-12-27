//! A source check builds native controls on a disposable root. Any nested
//! render must also avoid scheduling future frames or attaching listeners.
use std::cell::Cell;

thread_local! {
    static CHECKING:Cell<bool> = const { Cell::new(false) };
}

pub(super) fn checking() -> bool {
    CHECKING.get()
}

pub(super) fn run(build: impl FnOnce()) {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            CHECKING.set(self.0);
        }
    }
    let _parent = Restore(CHECKING.replace(true));
    build();
}

#[test]
fn nested_checks_restore_the_outer_mode_even_if_interrupted() {
    assert!(!checking());
    run(|| {
        let panic = std::panic::catch_unwind(|| {
            run(|| {
                assert!(checking());
                panic!("interrupted check")
            })
        });
        assert!(panic.is_err());
        assert!(checking());
    });
    assert!(!checking());
}
