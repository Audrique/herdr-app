use crate::terminal::input::pointer::link_mods;
use crate::terminal::input::pointer::local;
use crate::terminal::render::bidi::bidi_row;
use crate::terminal::{TerminalEvent, TerminalView, links, vt};
use gpui::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
#[derive(Default)]
pub(in crate::terminal) struct LinkResolution {
    cache: LinkCache,
    generation: Arc<AtomicU64>,
    hover: Option<Task<()>>,
    click: Option<Task<()>>,
    active: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::terminal) enum LinkTarget {
    External(links::Click),
    Terminal(String),
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::terminal) struct LinkQuery {
    pub(in crate::terminal) cwd: Option<PathBuf>,
    pub(in crate::terminal) paths: Vec<String>,
}

impl LinkQuery {
    pub(in crate::terminal) fn resolve(
        &self,
        current: impl Fn() -> bool,
    ) -> HashMap<String, links::Resolved> {
        self.paths
            .iter()
            .take_while(|_| current())
            .map(|path| {
                (
                    path.clone(),
                    links::resolve(path, self.cwd.as_deref(), false),
                )
            })
            .collect()
    }
}

#[derive(Default)]
pub(in crate::terminal) struct LinkCache {
    pub(in crate::terminal) query: Option<LinkQuery>,
    pub(in crate::terminal) resolved: Option<HashMap<String, links::Resolved>>,
}

impl LinkCache {
    pub(in crate::terminal) fn request(&mut self, query: Option<LinkQuery>) -> bool {
        if self.query == query {
            return false;
        }
        self.query = query;
        self.resolved = None;
        true
    }

    pub(in crate::terminal) fn complete(
        &mut self,
        query: &LinkQuery,
        resolved: HashMap<String, links::Resolved>,
    ) -> bool {
        if self.query.as_ref() != Some(query) {
            return false;
        }
        self.resolved = Some(resolved);
        true
    }
}

impl TerminalView {
    pub(in crate::terminal) fn update_link_hover(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let hover = self.grid.borrow().hover;
        let found = match hover.filter(|_| link_mods(&window.modifiers())) {
            Some(pos) => self.link_at(pos, cx),
            None => {
                self.clear_link_query();
                None
            }
        };
        self.link_resolution.active = found.is_some();
        self.grid.borrow_mut().link_spans = found.map(|(_, spans)| spans).unwrap_or_default();
        self.link_resolution.active
    }
    pub(in crate::terminal) fn pointer_left_link(&mut self, cx: &mut Context<Self>) {
        self.grid.borrow_mut().hover = None;
        self.clear_link_query();
        if self.link_resolution.active {
            cx.notify();
        }
    }
    pub(in crate::terminal) fn tracking_link(&self) -> bool {
        self.link_resolution.active
    }

    pub(in crate::terminal) fn link_query(
        &self,
        pos: Point<Pixels>,
    ) -> (Option<(LinkTarget, vt::Spans)>, LinkQuery) {
        let mut paths = Vec::new();
        let terminal = self.link_at_with(pos, |path| {
            if !paths.iter().any(|p| p == path) {
                paths.push(path.to_owned());
            }
            None
        });
        (
            terminal,
            LinkQuery {
                cwd: self.pane.cwd.clone(),
                paths,
            },
        )
    }

    /// WSL filesystem checks spawn processes; render only collects candidates and
    /// reads a view-local result. Clicks reuse it when the query matches.
    fn link_at(
        &mut self,
        pos: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<(LinkTarget, vt::Spans)> {
        let remote = self.address.contains('/');
        if remote || crate::platform::wsl::active().is_none() {
            return self.link_at_with(pos, |path| {
                Some(links::resolve(path, self.pane.cwd.as_deref(), remote))
            });
        }
        let (terminal, query) = self.link_query(pos);
        if query.paths.is_empty() {
            self.clear_link_query();
            return terminal;
        }
        if self.link_resolution.cache.request(Some(query.clone())) {
            self.link_resolution
                .generation
                .fetch_add(1, Ordering::Relaxed);
        }
        if let Some(resolved) = &self.link_resolution.cache.resolved {
            return self.link_at_with(pos, |path| resolved.get(path).cloned());
        }
        if self.link_resolution.hover.is_none() {
            let generation = self.link_resolution.generation.clone();
            let ticket = generation.load(Ordering::Relaxed);
            let requested = query.clone();
            self.link_resolution.hover = Some(cx.spawn(async move |this, cx| {
                let completed = requested.clone();
                let resolved = cx
                    .background_executor()
                    .spawn(async move {
                        requested.resolve(|| generation.load(Ordering::Relaxed) == ticket)
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.link_resolution.hover = None;
                    if this.link_resolution.generation.load(Ordering::Relaxed) == ticket
                        && this.pane.cwd == completed.cwd
                    {
                        this.link_resolution.cache.complete(&completed, resolved);
                    }
                    cx.notify();
                });
            }));
        }
        None
    }

    fn clear_link_query(&mut self) {
        if self.link_resolution.cache.request(None) {
            self.link_resolution
                .generation
                .fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(in crate::terminal) fn click_link(
        &mut self,
        pos: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        let remote = self.address.contains('/');
        if remote || crate::platform::wsl::active().is_none() {
            if let Some((target, _)) = self.link_at_with(pos, |path| {
                Some(links::resolve(path, self.pane.cwd.as_deref(), remote))
            }) {
                Self::open_link(target, cx);
                return true;
            }
            return false;
        }
        let (terminal, query) = self.link_query(pos);
        self.link_resolution.click = None;
        if query.paths.is_empty() {
            if let Some((target, _)) = terminal {
                Self::open_link(target, cx);
                return true;
            }
            return false;
        }
        if self.link_resolution.cache.query.as_ref() == Some(&query)
            && let Some(resolved) = &self.link_resolution.cache.resolved
        {
            if let Some((target, _)) = self.link_at_with(pos, |path| resolved.get(path).cloned()) {
                Self::open_link(target, cx);
                return true;
            }
            return false;
        }
        self.link_resolution.click = Some(cx.spawn(async move |this, cx| {
            let requested = query.clone();
            let resolved = cx
                .background_executor()
                .spawn(async move { requested.resolve(|| true) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (current_terminal, current) = this.link_query(pos);
                this.link_resolution.click = None;
                if current == query
                    && current_terminal == terminal
                    && let Some((target, _)) =
                        this.link_at_with(pos, |path| resolved.get(path).cloned())
                {
                    Self::open_link(target, cx);
                }
            });
        }));
        true
    }

    fn open_link(target: LinkTarget, cx: &mut Context<Self>) {
        match target {
            LinkTarget::External(click) if !click.handlers.is_empty() => {
                cx.emit(TerminalEvent::Link(click))
            }
            LinkTarget::External(click) => {
                if let Some(target) = click.native {
                    links::open(&target);
                }
            }
            LinkTarget::Terminal(address) => cx.emit(TerminalEvent::Peek(address)),
        }
    }

    /// The link at a window position, and where it shows. A `None` from
    /// `resolve` means the candidate has not been checked yet; a resolved
    /// candidate without a native opener may still have a mod handler.
    pub(in crate::terminal) fn link_at_with(
        &self,
        pos: Point<Pixels>,
        mut resolve: impl FnMut(&str) -> Option<links::Resolved>,
    ) -> Option<(LinkTarget, vt::Spans)> {
        let g = self.grid.borrow();
        let (x, y) = local(&g, pos);
        let (mut col, row) = (
            (x / f32::from(g.cell.width)) as u16,
            (y / f32::from(g.cell.height)) as u16,
        );
        // The link is in logical columns, the pointer in visual ones.
        if crate::workspace::settings::get().terminal_rtl
            && let Some(cells) = g.vt.viewport_row(row)
            && let Some(visual) = bidi_row(&cells)
            && let Some(&logical) = visual.map.get(col as usize)
        {
            col = logical as u16;
        }
        let active = self.pane.link_handlers.borrow();
        let mut target = None;
        use vt::LinkScan;
        let hit = g.vt.link_at(col, row, |text, at, scan| {
            if scan == LinkScan::Unresolved && active.is_empty() {
                return None;
            }
            if let Some(range) = links::find(text, at)
                && let Some(link) = resolve(&text[range.clone()])
            {
                let eligible = match scan {
                    LinkScan::Plain => link.native.is_some(),
                    LinkScan::Joined => matches!(link.native, Some(links::Target::File(_))),
                    LinkScan::Unresolved => link.native.is_none(),
                };
                if eligible {
                    target = Some(LinkTarget::External(link.click(&active)?));
                    return Some(range);
                }
            }
            if scan != LinkScan::Plain {
                return None;
            }
            let range = links::word(text, at)?;
            let address =
                links::terminal_address(&text[range.clone()], &self.address, |address| {
                    self.pane.terminals.contains_key(address)
                })?;
            target = Some(LinkTarget::Terminal(address));
            Some(range)
        })?;
        // OSC 8 bypasses text detection. The URI is already the full destination.
        let target = target.or_else(|| {
            resolve(&hit.target)?
                .click(&active)
                .map(LinkTarget::External)
        })?;
        Some((target, hit.spans))
    }
}
