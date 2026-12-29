//! Only the visible local space can own input. Linux X11 browser windows
//! can stay attached, unmapped, while another utility or space is visible.
//! WebKit has a single profile lock and closes when its owner leaves.
use super::{Event, Host, Owner, Session};
use crate::window::AppWindow;
use gpui::*;

#[derive(Default)]
pub(in crate::window) struct Sessions {
    active: Option<Session>,
    #[cfg(target_os = "linux")]
    hidden: std::collections::HashMap<String, Session>,
}

impl Sessions {
    pub(in crate::window) fn active(&self) -> Option<&Session> {
        self.active.as_ref()
    }

    // Removing a GPUI canvas doesn't unmap its X11 child. Explicitly
    // release focus even when a temporary resize has already hidden it.
    #[cfg(target_os = "linux")]
    pub(in crate::window) fn cover(&self) {
        if let Some(session) = self.active() {
            session.host.hide();
        }
    }

    fn detach(&mut self) -> Option<Session> {
        let session = self.active.take()?;
        // A retained mod can belong to another space on the next frame.
        // Release its editor guard now, never when a hidden session exits.
        session.owner.copy.send("native-closed");
        Some(session)
    }

    #[cfg(target_os = "linux")]
    fn all(&self) -> impl Iterator<Item = &Session> {
        self.active.iter().chain(self.hidden.values())
    }

    #[cfg(target_os = "linux")]
    pub(in crate::window) fn sync_keys(&self, cx: &App) {
        for session in self.all() {
            session.host.set_keys(cx);
        }
    }

    #[cfg(target_os = "linux")]
    pub(in crate::window) fn shutdown(&self) {
        // Close all owned windows together, before GPUI destroys the X11
        // parent. Only window teardown waits, with one shared timeout.
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1500);
        for session in self.all() {
            session.host.close();
        }
        for session in self.all() {
            session.host.wait_for_exit(deadline);
        }
    }
}

impl AppWindow {
    #[cfg(target_os = "linux")]
    pub(in crate::window) fn sync_browser(&mut self) {
        if self.browser.active.is_none() && self.browser.hidden.is_empty() {
            return;
        }
        let visible = self.browser_owner();
        if self
            .browser
            .active()
            .is_some_and(|s| Some(&s.owner) != visible.as_ref())
            && let Some(session) = self.browser.detach()
        {
            // Hiding the active Browser panel itself is an explicit close.
            // Switching the utility stack or leaving its space is temporary.
            let switching = self
                .model
                .active_space()
                .is_some_and(|s| s.id != session.owner.space)
                || self
                    .shown_chrome()
                    .find("panel")
                    .is_some_and(|panel| !panel.hidden);
            if switching && session.host.tabbed {
                session.host.hide();
                self.browser
                    .hidden
                    .insert(session.owner.space.clone(), session);
            }
        }
        if self.browser.hidden.is_empty() {
            return;
        }
        // Never revive removed spaces, remote spaces or replaced mod copies.
        let copy = self
            .copies
            .get("browser")
            .and_then(|copy| copy.mount.as_ref().ok())
            .map(|live| &live.handle);
        self.browser.hidden.retain(|space, session| {
            session.owner.layout == self.layout_name
                && Some(&session.owner.copy) == copy
                && self.model.space(space).is_some_and(|s| s.machine.is_none())
        });
        if let Some(owner) = visible
            && let Some(session) = self.browser.hidden.remove(&owner.space)
        {
            owner.copy.send("native-shown");
            self.browser.active = Some(session);
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub(in crate::window) fn sync_browser(&mut self) {
        if let Some(session) = self.browser.active()
            && self.browser_owner().as_ref() != Some(&session.owner)
        {
            self.browser.detach();
        }
    }

    pub(super) fn close_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.browser.detach();
        self.restore_focus(window, cx);
        cx.notify();
    }

    pub(super) fn mount_browser(
        &mut self,
        owner: Owner,
        host: Host,
        events: async_channel::Receiver<Event>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(target_os = "linux")]
        host.set_keys(cx);
        // Opening a utility in Whistle selects its frame. Don't let a
        // delayed first map steal the next movement or resize key.
        if !self.host.keyboard.navigating() {
            host.focus(window, cx);
        }
        owner.copy.send("native-shown");
        let target = owner.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this
                    .update_in(cx, |this, window, cx| {
                        // A hidden child can finish after a different space
                        // has taken over the same Browser mod copy.
                        #[cfg(target_os = "linux")]
                        if let Some(session) = this.browser.hidden.get(&target.space)
                            && session.owner == target
                        {
                            if matches!(event, Event::Close | Event::Failed(_)) {
                                this.browser.hidden.remove(&target.space);
                            }
                            return;
                        }
                        let Some(session) = this.browser.active().filter(|s| s.owner == target) else {
                            return;
                        };
                        match event {
                            Event::Focus(focus) => {
                                session.owner.copy.send(if focus {
                                    "native-focus"
                                } else {
                                    "native-blur"
                                });
                            }
                            Event::Close => this.close_browser(window, cx),
                            #[cfg(target_os = "linux")]
                            Event::LinkFailed => this.command_error(
                                "Browser", "Couldn’t open the link in this panel. The previous page is still open.", window, cx,
                            ),
                            Event::Release => {
                                // A deliberate return to Whistle differs from losing focus
                                // to another window, a dialog or a pointer click.
                                session.owner.copy.send("native-release");
                                #[cfg(target_os = "macos")]
                                this.restore_focus(window, cx);
                            }
                            #[cfg(any(target_os = "linux", windows))]
                            Event::Failed(reason) => {
                                this.close_browser(window, cx);
                                this.command_error("Browser", reason, window, cx);
                            }
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        self.browser.active = Some(Session {
            owner,
            host,
            _events: task,
        });
        cx.notify();
    }
}
