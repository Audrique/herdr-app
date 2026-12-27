//! Nested factories report only their own first failure. A source check also
//! disables future frames throughout the subtree, including reentrant builds.
use std::cell::RefCell;

struct Build {
    checking: bool,
    failure: Option<anyhow::Error>,
}

thread_local! {
    static CURRENT: RefCell<Option<Build>> = const { RefCell::new(None) };
}

pub(super) fn checking() -> bool {
    CURRENT.with_borrow(|current| current.as_ref().is_some_and(|build| build.checking))
}

pub(super) fn failed(name: &str, error: anyhow::Error) {
    tracing::error!("failed to materialize `{name}`: {error:#}");
    CURRENT.with_borrow_mut(|current| {
        if let Some(build) = current
            && build.failure.is_none()
        {
            build.failure = Some(error.context(format!("failed to materialize `{name}`")));
        }
    });
}

pub(super) fn check<T>(render: impl FnOnce() -> T) -> anyhow::Result<T> {
    scoped(true, render)
}

pub(super) fn subtree<T>(render: impl FnOnce() -> T) -> anyhow::Result<T> {
    scoped(checking(), render)
}

fn scoped<T>(checking: bool, render: impl FnOnce() -> T) -> anyhow::Result<T> {
    struct Restore(Option<Build>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.set(self.0.take());
        }
    }

    let _parent = Restore(CURRENT.replace(Some(Build {
        checking,
        failure: None,
    })));
    let output = render();
    match CURRENT.take().and_then(|current| current.failure) {
        Some(error) => Err(error),
        None => Ok(output),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reentrant_checks_keep_the_parent_mode_and_separate_errors() {
        assert!(!checking());
        let outer = check(|| {
            failed("outer", anyhow::anyhow!("first"));
            failed("outer", anyhow::anyhow!("second"));
            let inner = subtree(|| {
                assert!(checking());
                check(|| assert!(checking())).unwrap();
                assert!(checking());
                failed("inner", anyhow::anyhow!("child"));
            })
            .unwrap_err();
            assert!(format!("{inner:#}").contains("child"));
            assert!(checking());
        })
        .unwrap_err();
        assert_eq!(format!("{outer:#}"), "failed to materialize `outer`: first");
        assert!(!checking());
        subtree(|| assert!(!checking())).unwrap();
    }

    #[test]
    fn unwinding_a_check_does_not_disable_future_animation_frames() {
        let panic = std::panic::catch_unwind(|| {
            check(|| {
                assert!(checking());
                panic!("interrupted check")
            })
        });
        assert!(panic.is_err());
        assert!(!checking());
    }
}
