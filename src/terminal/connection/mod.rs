pub(in crate::terminal) mod output;

use crate::core::{Core, Stream};
use crate::terminal::connection::output::{OUTPUT_TIME_PER_TURN, output_turn};
use crate::terminal::grid::{device_cell, display_update};
use crate::terminal::links::interaction::LinkCache;
use crate::terminal::vt::Vt;
use crate::terminal::{Grid, TerminalEvent, TerminalView, find, vt};
use gpui::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::task::Poll;
use std::time::Duration;

/// A title as it's shown: an agent's spinner in front of it (`\u{2733} Fix the
/// tests`, braille dots) is no part of it, nor braille dots after a short
/// prefix (`\u{03c0} \u{2839} task`). Herdr draws its own, and a title that
/// spins would redraw every mod that shows titles, 10 times a second.
pub(crate) fn shown_title(title: &str) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    // Frames agents spin, not status icons (\u{2713} build stays): braille dots,
    // Claude Code's stars and its half circles.
    let spinner = |c: char| matches!(c, '\u{2800}'..='\u{28ff}' | '\u{00b7}' | '\u{2722}' | '\u{2733}' | '\u{2736}' | '\u{273b}' | '\u{273d}' | '\u{25d0}'..='\u{25d3}');
    let rest = title.trim_start_matches(|c: char| spinner(c) || c.is_whitespace());
    let led = title.len() - rest.len();
    if !rest.is_empty()
        && title[..led].chars().any(spinner)
        && title[..led].ends_with(char::is_whitespace)
    {
        return Cow::Borrowed(rest);
    }
    let braille =
        |w: &str| !w.is_empty() && w.chars().all(|c| matches!(c, '\u{2800}'..='\u{28ff}'));
    let mut words = title.splitn(3, ' ');
    match (words.next(), words.next()) {
        (Some(prefix), Some(frame))
            if !prefix.is_empty()
                && prefix.chars().count() <= 3
                && !braille(prefix)
                && braille(frame) =>
        {
            match words.next().map(str::trim_start).filter(|r| !r.is_empty()) {
                Some(rest) => Cow::Owned(format!("{prefix} {rest}")),
                None => Cow::Borrowed(prefix),
            }
        }
        _ => Cow::Borrowed(title),
    }
}

impl TerminalView {
    #[cfg(test)]
    pub(in crate::terminal) fn attach(
        core: Arc<Core>,
        address: String,
        size_hint: (u16, u16),
        cx: &mut Context<Self>,
    ) -> Self {
        Self::attach_with_mode(core, address, size_hint, true, cx)
    }

    /// Waits for pane layout before replay, bounded so an unpainted view still attaches.
    pub fn attach_with_mode(
        core: Arc<Core>,
        address: String,
        size_hint: (u16, u16),
        resumed: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let attach_deadline = cx.background_executor().now() + Duration::from_millis(100);
        let mut view = TerminalView {
            address: address.clone(),
            title: address.clone(),
            ended: None,
            lost: false,
            selecting: false,
            extending: false,
            published_selection: None,
            scrollbar_grab: None,
            selection_pointer: Point::default(),
            selection_scroll: None,
            cwd: None,
            link_handlers: Rc::default(),
            link: None,
            link_cache: LinkCache::default(),
            link_generation: Arc::new(AtomicU64::new(0)),
            link_resolver: None,
            link_click_resolver: None,
            right_click_to_program: false,
            sending: Vec::new(),
            grid: Rc::new(RefCell::new(Grid {
                padding: None,
                vt: Vt::new(size_hint.0.max(2), size_hint.1.max(1)),
                fitted: (size_hint.0.max(2), size_hint.1.max(1)),
                size_control: core.supports_size_control(),
                leads: None,
                core: core.clone(),
                channel: None,
                attach_ready: false,
                fit_ready: None,
                cell: size(px(9.0), px(18.0)),
                scale: 1.0,
                vt_cell: (9, 18),
                told_display: None,
                viewport: None,
                origin: Point::default(),
                buttons_down: Vec::new(),
                images: HashMap::new(),
                hover: None,
                link_spans: Vec::new(),
                marked: None,
                cursor_at: None,
                thumb: None,
                track: None,
                painted: None,
            })),
            focus: cx.focus_handle(),
            was_focused: false,
            focus_seen: false,
            pending_focus: false,
            shown_in: Cell::new(0),
            typed_at: Cell::new(None),
            scrolled: point(0.0, 0.0),
            find: find::FindBar::new(cx),
            attach_deadline,
            published_from_bottom: None,
            _render_hold: None,
            _reader: None,
        };
        view.connect(core, resumed, cx);
        view
    }

    /// Attaches to the same terminal on a (new) core connection.
    pub fn reattach(&mut self, core: Arc<Core>, cx: &mut Context<Self>) {
        if matches!(
            self.ended.as_deref(),
            Some("exited" | "killed" | "finished")
        ) {
            return;
        }
        self.ended = None;
        self.lost = false;
        self.connect(core, true, cx);
        cx.notify();
    }

    /// A kept terminal can restart without its core connection changing.
    pub fn reattach_if_needed(&mut self, core: Arc<Core>, cx: &mut Context<Self>) {
        if self.lost || self.ended.is_some() {
            self.reattach(core, cx);
        }
    }

    /// Attaches off the UI thread: a terminal on a machine still dialing can
    /// take seconds, and the window must keep drawing meanwhile.
    fn connect(&mut self, core: Arc<Core>, resumed: bool, cx: &mut Context<Self>) {
        self._render_hold = None;
        let fit_ready = {
            let mut g = self.grid.borrow_mut();
            g.leads = None;
            g.size_control = core.supports_size_control();
            let (cols, rows) = g.fitted;
            // The core repaints the whole screen (and history) on attach.
            let cell = device_cell(g.cell, g.scale);
            g.vt = Vt::new(cols, rows);
            g.vt.resize(cols, rows, cell.0, cell.1);
            if self.find.is_open() {
                g.vt.start_search(&self.find.query);
            }
            g.vt_cell = cell;
            g.told_display = None;
            g.core = core.clone();
            g.channel = None;
            if g.attach_ready {
                None
            } else {
                let (ready, wait) = async_channel::bounded(1);
                g.fit_ready = Some(ready);
                Some(wait)
            }
        };
        self.selection_changed(cx);
        let address = self.address.clone();
        let deadline = cx.background_executor().timer(
            self.attach_deadline
                .saturating_duration_since(cx.background_executor().now()),
        );
        // Replacing the task drops an attach still in flight for an older connection.
        self._reader = Some(cx.spawn(async move |this, cx| {
            if let Some(ready) = fit_ready {
                let mut ready = std::pin::pin!(ready.recv());
                let mut deadline = std::pin::pin!(deadline);
                std::future::poll_fn(|cx| {
                    if ready.as_mut().poll(cx).is_ready() || deadline.as_mut().poll(cx).is_ready() {
                        Poll::Ready(())
                    } else {
                        Poll::Pending
                    }
                })
                .await;
            }
            let Ok((cols, rows, facts)) = this.update(cx, |this, _| {
                let mut g = this.grid.borrow_mut();
                g.ready_to_attach();
                let cell = device_cell(g.cell, g.scale);
                let facts = display_update(&mut g.told_display, &vt::theme(), cell).unwrap();
                (g.fitted.0, g.fitted.1, facts)
            }) else {
                return;
            };
            let attached = cx
                .background_executor()
                .spawn(async move { core.attach(&address, cols, rows, facts, resumed) })
                .await;
            let Ok(Some(rx)) =
                this.update(cx, |this, cx| this.attached(attached, (cols, rows), cx))
            else {
                return;
            };
            // Keep the first history paint together; live output gets the shorter budget.
            let mut budget = Duration::from_millis(250);
            while let Ok(first) = rx.recv().await {
                let alive = this.update(cx, |this, cx| {
                    this.ingest(output_turn(first, &rx, budget), cx)
                });
                budget = OUTPUT_TIME_PER_TURN;
                if !matches!(alive, Ok(true)) {
                    break;
                }
                if !rx.is_empty() {
                    // A ready receiver does not yield to input and painting.
                    let mut yielded = false;
                    std::future::poll_fn(|cx| {
                        if std::mem::replace(&mut yielded, true) {
                            Poll::Ready(())
                        } else {
                            cx.waker().wake_by_ref();
                            Poll::Pending
                        }
                    })
                    .await;
                }
            }
        }));
    }

    pub(in crate::terminal) fn attached(
        &mut self,
        attached: anyhow::Result<crate::core::Attached>,
        attached_size: (u16, u16),
        cx: &mut Context<Self>,
    ) -> Option<async_channel::Receiver<Stream>> {
        cx.notify();
        match attached {
            Ok(attached) => {
                self.lost = false;
                let mut g = self.grid.borrow_mut();
                // Replay uses the size requested by attach, not a newer pane layout.
                if !attached.size_control && g.fitted != attached_size {
                    g.core.detach(attached.channel);
                    let core = g.core.clone();
                    drop(g);
                    self.connect(core, true, cx);
                    return None;
                }
                g.channel = Some(attached.channel);
                g.size_control = attached.size_control;
                g.vt.set_core_size_reports(attached.size_control);
                if !attached.size_control {
                    g.resize_vt(attached_size.0, attached_size.1);
                }
                let cell = device_cell(g.cell, g.scale);
                let preference =
                    (attached.size_control && g.fitted != attached_size).then_some(g.fitted);
                g.refresh_theme(&vt::theme(), cell, preference);
                if std::mem::take(&mut self.pending_focus) {
                    g.core.focus(attached.channel, true);
                }
                drop(g);
                if let Some(t) = attached
                    .terminal
                    .get("title")
                    .and_then(|t| t.as_str())
                    .filter(|t| !t.is_empty())
                {
                    self.set_title(t, cx);
                }
                cx.emit(TerminalEvent::SelectionChanged);
                Some(attached.stream)
            }
            // Gone for good (removed, finished, unknown) versus a connection problem.
            Err(e)
                if crate::core::error_kind(&e) == Some("unavailable")
                    || format!("{e:#}").contains("lost the core")
                    || format!("{e:#}").contains("no reply") =>
            {
                self.lost = true;
                None
            }
            // It ended between being listed and being attached: its pane goes,
            // like one whose program exits while shown.
            Err(e) if crate::core::error_kind(&e) == Some("finished") => {
                self.ended = Some("finished".into());
                cx.emit(TerminalEvent::Ended);
                None
            }
            Err(e) => {
                // A failed lookup or reconnect is not evidence the program exited.
                self.ended = Some(format!("{e:#}"));
                None
            }
        }
    }

    pub fn detach(&self) {
        let g = self.grid.borrow();
        if let Some(ch) = g.channel {
            g.core.detach(ch);
        }
    }
}
