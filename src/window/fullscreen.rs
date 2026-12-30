//! A live Whistle selection can temporarily fill the display. Keep the
//! layout, pane zoom and browser sessions untouched underneath it.
use super::{AppWindow, placement};
use crate::layout::Node;
use gpui::{Context, Window};
use serde::Deserialize;
use std::time::{Duration, Instant};

#[derive(Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Target {
    Pane { id: String, tab: String },
    Utility { id: String, space: Option<String> },
}

impl Target {
    fn node<'a>(&self, app: &'a AppWindow) -> Option<&'a Node> {
        match self {
            Self::Pane { id, tab } => {
                let active = app.model.active_tab()?;
                if active.id != *tab || active.focused_pane()? != id || !app.shows_tab() {
                    return None;
                }
                active
                    .shown()
                    .visible_blocks()
                    .into_iter()
                    .find(|n| n.id == *id && n.is_pane())
            }
            Self::Utility { id, space } => {
                if app.model.active_space().map(|s| &s.id) != space.as_ref() {
                    return None;
                }
                let panel = app.shown_chrome().find("panel")?;
                let tool = panel.find("panel-body")?.active_child()?;
                (tool.id == *id && app.mod_block_shown(id)).then_some(tool)
            }
        }
    }
}

pub(super) struct Presentation {
    target: Target,
    anchor: u64,
}

// The window manager acknowledges a toggle asynchronously. Track ownership
// across quick f/f pairs, including when a display ignores the request.
#[derive(Default)]
pub(super) enum Screen {
    #[default]
    Normal,
    External,
    Entering(Instant),
    Owned,
    Leaving(Instant),
}

impl Screen {
    pub(super) fn normal(&self) -> bool {
        matches!(self, Self::Normal)
    }

    fn needs_toggle(&mut self, selected: bool, fullscreen: bool, now: Instant) -> bool {
        const ACK: Duration = Duration::from_secs(1);
        match *self {
            Self::Entering(start) if !fullscreen && now.duration_since(start) < ACK => {
                return false;
            }
            Self::Leaving(start) if fullscreen && now.duration_since(start) < ACK => return false,
            Self::Entering(_) if fullscreen => *self = Self::Owned,
            Self::Entering(_) => *self = Self::External,
            Self::Leaving(_) => *self = Self::Normal,
            _ => {}
        }
        match (&*self, selected, fullscreen) {
            (Self::Normal, true, false) => {
                *self = Self::Entering(now);
                return true;
            }
            (Self::Owned, false, true) => {
                *self = Self::Leaving(now);
                return true;
            }
            (Self::Normal, true, true) => *self = Self::External,
            (_, false, _) => *self = Self::Normal,
            _ => {}
        }
        false
    }
}

impl Presentation {
    #[cfg(target_os = "linux")]
    pub(super) fn shows_browser(&self) -> bool {
        matches!(&self.target, Target::Utility { id, .. } if id == "browser")
    }
}

impl AppWindow {
    pub(super) fn fullscreen_utility(&self) -> bool {
        self.fullscreen
            .as_ref()
            .is_some_and(|p| matches!(p.target, Target::Utility { .. }))
    }

    pub(super) fn fullscreen_node(&self) -> Option<&Node> {
        let view = self.fullscreen.as_ref()?;
        if self.host.keyboard.owner()? != view.anchor {
            return None;
        }
        view.target.node(self)
    }

    pub(super) fn sync_fullscreen(
        &mut self,
        anchor: u64,
        generation: u64,
        target: Option<serde_json::Value>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.host.current_presentation(anchor, generation) {
            return;
        }
        let target = target.and_then(|v| serde_json::from_value::<Target>(v).ok());
        if let Some(view) = &self.fullscreen {
            if target.as_ref() != Some(&view.target) || self.fullscreen_node().is_none() {
                self.exit_fullscreen(window, cx);
                cx.notify();
            }
        } else if let Some(target) = target
            && self.host.keyboard.navigating()
            && target.node(self).is_some()
        {
            self.reset_divider_interaction();
            self.cancel_pane_drag(cx);
            self.whistle_pane_hover = None;
            let view = Presentation { target, anchor };
            #[cfg(target_os = "linux")]
            if !view.shows_browser() {
                self.browser.cover();
            }
            self.fullscreen = Some(view);
            if self.fullscreen_utility() && self.terms.values().any(|t| t.focus.is_focused(window))
            {
                self.focus.focus(window, cx);
            }
            cx.notify();
        }
    }

    // A native close, workspace switch or mod reload can outrun the next
    // Whistle tick. Never present the replacement under the old selection.
    pub(super) fn check_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.fullscreen.is_some() && self.fullscreen_node().is_none() {
            self.exit_fullscreen(window, cx);
        }
        let selected = self.fullscreen.is_some();
        if self.screen.normal() {
            if !selected {
                return;
            }
            placement::note(window, cx);
        }
        if self
            .screen
            .needs_toggle(selected, window.is_fullscreen(), Instant::now())
        {
            window.toggle_fullscreen();
        }
    }

    fn exit_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.fullscreen.take() else {
            return;
        };
        if matches!(view.target, Target::Utility { .. }) {
            self.refocus_pane(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_reversals_wait_for_the_window_manager() {
        let mut screen = Screen::default();
        let now = Instant::now();
        assert!(screen.needs_toggle(true, false, now));
        assert!(!screen.needs_toggle(false, false, now));
        assert!(screen.needs_toggle(false, true, now));
        assert!(!screen.needs_toggle(true, true, now));
        assert!(screen.needs_toggle(true, false, now));
        assert!(!screen.needs_toggle(true, true, now));
        assert!(screen.needs_toggle(false, true, now));
        assert!(!screen.needs_toggle(false, false, now));
        assert!(screen.normal());
    }

    #[test]
    fn preserve_external_fullscreen_and_recover_if_the_request_is_ignored() {
        let mut screen = Screen::default();
        let now = Instant::now();
        assert!(!screen.needs_toggle(true, true, now));
        assert!(!screen.needs_toggle(false, true, now));
        assert!(screen.normal());
        assert!(screen.needs_toggle(true, false, now));
        let later = now + Duration::from_secs(2);
        assert!(!screen.needs_toggle(true, false, later));
        assert!(!screen.needs_toggle(false, false, later));
        assert!(screen.normal());
    }
}
