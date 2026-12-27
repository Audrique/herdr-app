//! One window's keyboard mode. A replacement anchor starts in typing mode.
use std::cell::Cell;

#[derive(Default)]
pub(crate) struct KeyboardMode {
    anchor: Cell<Option<Anchor>>,
}

#[derive(Clone, Copy)]
struct Anchor {
    copy: u64,
    navigating: bool,
}

pub(crate) fn enters_navigation(action: &str) -> bool {
    matches!(
        action,
        "nix-whistle.mode:whistle" | "nix-whistle.switch-mode"
    )
}

impl KeyboardMode {
    pub fn select(&self, copy: Option<u64>) {
        if self.owner() != copy {
            self.anchor.set(copy.map(|copy| Anchor {
                copy,
                navigating: false,
            }));
        }
    }

    pub fn owner(&self) -> Option<u64> {
        self.anchor.get().map(|anchor| anchor.copy)
    }

    pub fn managed(&self) -> bool {
        self.owner().is_some()
    }

    pub fn navigating(&self) -> bool {
        self.anchor.get().is_some_and(|anchor| anchor.navigating)
    }

    pub fn mode_for(&self, copy: u64, navigating: Option<bool>) -> Option<bool> {
        let mut anchor = self.anchor.get().filter(|anchor| anchor.copy == copy)?;
        if let Some(navigating) = navigating {
            anchor.navigating = navigating;
            self.anchor.set(Some(anchor));
        }
        Some(anchor.navigating)
    }
}
