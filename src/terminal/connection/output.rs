use crate::core::Stream;
use crate::terminal::{TerminalEvent, TerminalView};
use gpui::*;
use std::cell::RefCell;
use std::time::{Duration, Instant};

pub(in crate::terminal) const OUTPUT_TIME_PER_TURN: Duration = Duration::from_millis(6);

pub(in crate::terminal) fn output_turn(
    first: Stream,
    rx: &async_channel::Receiver<Stream>,
    budget: Duration,
) -> impl Iterator<Item = Stream> + '_ {
    let deadline = Instant::now() + budget;
    let mut first = Some(first);
    let mut ended = false;
    std::iter::from_fn(move || {
        let item = if let Some(first) = first.take() {
            first
        } else {
            // Released cores send frames of at most 16 KiB; a turn can overshoot by one frame.
            if ended || Instant::now() >= deadline {
                return None;
            }
            rx.try_recv().ok()?
        };
        ended = matches!(item, Stream::Closed(_) | Stream::Lost);
        Some(item)
    })
}

thread_local! {
    /// Terminals with output waiting for the next tick of the output clock.
    static OUTPUT_CLOCK: RefCell<Vec<WeakEntity<TerminalView>>> = const { RefCell::new(Vec::new()) };
}

impl TerminalView {
    #[cfg(test)]
    pub(crate) fn ingest_test_output(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        assert!(self.ingest([Stream::Data(bytes.to_vec())], cx));
    }

    /// Feeds relayed bytes in; returns false once the stream is over.
    pub(in crate::terminal) fn ingest(
        &mut self,
        batch: impl IntoIterator<Item = Stream>,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut open = true;
        let mut size_changed = false;
        let title = {
            let mut g = self.grid.borrow_mut();
            for item in batch {
                match item {
                    Stream::Data(bytes) => {
                        g.vt.allow_clipboard_write(
                            crate::workspace::settings::get().clipboard_write,
                        );
                        g.vt.write(&bytes);
                        let [clipboard, primary] = g.vt.take_clipboard();
                        if let Some(text) = clipboard {
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                        }
                        #[cfg(target_os = "linux")]
                        if let Some(text) = primary {
                            cx.write_to_primary(ClipboardItem::new_string(text));
                        }
                        #[cfg(not(target_os = "linux"))]
                        let _ = primary;
                        if let Some(ch) = g.channel {
                            g.core.credit(ch, bytes.len());
                            // What the core leaves to viewers (e.g. kitty graphics replies).
                            let replies = g.vt.take_replies();
                            g.core.automatic_input(ch, &replies);
                        }
                    }
                    Stream::SizeControl { cols, rows, leads }
                        if g.size_control && cols > 0 && rows > 0 =>
                    {
                        size_changed |= g.leads != Some(leads);
                        g.leads = Some(leads);
                        size_changed |= g.resize_vt(cols, rows);
                    }
                    Stream::SizeControl { .. } => {}
                    Stream::Closed(why) if why["reason"] == "size_control_lost" => {
                        g.channel = None;
                        self.lost = true;
                        cx.notify();
                        return false;
                    }
                    Stream::Closed(why) => {
                        open = false;
                        g.channel = None;
                        self.ended = Some(
                            why.get("reason")
                                .and_then(|r| r.as_str())
                                .unwrap_or("ended")
                                .to_owned(),
                        );
                    }
                    Stream::Lost => {
                        g.channel = None;
                        self.lost = true;
                        cx.notify();
                        return false;
                    }
                }
            }
            g.vt.take_title()
        };
        if let Some(title) = title {
            let title = if title.is_empty() {
                self.address.clone()
            } else {
                title
            };
            self.set_title(&title, cx);
        }
        self.selection_changed(cx);
        if !open {
            cx.emit(TerminalEvent::Ended);
        }
        // GPUI can retain this pane's drawing while other panes paint.
        // Wake it at the sync deadline even if the program sends no more bytes.
        let deadline = self.grid.borrow().vt.render_hold_deadline();
        if self._render_hold.as_ref().map(|(deadline, _)| *deadline) != deadline {
            self._render_hold = deadline.map(|deadline| {
                (
                    deadline,
                    cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(deadline.saturating_duration_since(Instant::now()))
                            .await;
                        let _ = this.update(cx, |this, cx| {
                            if this.on_screen_this_frame() {
                                cx.notify();
                            }
                        });
                    }),
                )
            });
        }
        self.publish_scroll_if_changed(cx);
        // Output in a terminal nobody sees doesn't redraw the window; it's
        // drawn fresh when shown again. Nor does output that changed nothing
        // on screen (an agent spinning its title).
        if self.on_screen_this_frame() {
            if size_changed {
                cx.notify();
            } else if self.grid.borrow_mut().vt.shows_change() {
                self.redraw_soon(cx);
            }
        }
        open
    }

    /// Output is drawn on a shared clock (~30 a second), so panes printing
    /// out of step share window frames; right after active input, at once.
    fn redraw_soon(&self, cx: &mut Context<Self>) {
        if self
            .typed_at
            .get()
            .is_some_and(|t| t.elapsed() < Duration::from_millis(200))
        {
            cx.notify();
            return;
        }
        let me = cx.entity().downgrade();
        let start = OUTPUT_CLOCK.with(|c| {
            let mut c = c.borrow_mut();
            if !c.iter().any(|w| w.entity_id() == me.entity_id()) {
                c.push(me);
            }
            c.len() == 1
        });
        if start {
            cx.spawn(async |_, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(33))
                    .await;
                cx.update(flush_output_clock);
            })
            .detach();
        }
    }
}

pub fn flush_output_clock(cx: &mut gpui::App) {
    for view in OUTPUT_CLOCK.with(|c| std::mem::take(&mut *c.borrow_mut())) {
        let _ = view.update(cx, |_, cx| cx.notify());
    }
}
