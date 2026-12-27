use super::{
    DockContexts,
    state::{dock_data, drop_indicator_data, tab_group_data},
};
use crate::view::spec::CallbackId;
use gpui::{
    AnyElement, AnyView, App, Empty, IntoElement, ParentElement as _, Styled as _, Window, div,
};
use gpui_base::dock::{
    DockAreaRenderer, DockContext, DockPlacement, DropIndicator, TabGroupContext, TabGroupRenderer,
};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// Only the native renderer knows about GPUI's dock and group contexts.
pub(crate) trait DockChrome {
    fn draw(
        &self,
        slot: ChromeSlot,
        handler: CallbackId,
        payload: Value,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ChromeSlot {
    TabBar(u64),
    EmptyGroup(u64),
    // Only the group under the pointer paints a drop indicator.
    DropIndicator,
    Dock(DockPlacement),
}

/// A missing callback leaves the native content alone.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) struct DockChromeHooks {
    pub(crate) tab_bar: Option<CallbackId>,
    pub(crate) empty_group: Option<CallbackId>,
    pub(crate) drop_indicator: Option<CallbackId>,
    pub(crate) dock: Option<CallbackId>,
}

/// GPUI installs one renderer for the area's lifetime. Each published snapshot
/// replaces its handlers before layout without rebuilding the dock.
#[derive(Default)]
pub(crate) struct DockChromeSlots(Cell<DockChromeHooks>);

impl DockChromeSlots {
    pub(crate) fn set(&self, hooks: DockChromeHooks) {
        self.0.set(hooks);
    }

    pub(crate) fn get(&self) -> DockChromeHooks {
        self.0.get()
    }
}

thread_local! {
    static DOCK_CONTENT: RefCell<Option<AnyElement>> = const { RefCell::new(None) };
}

/// Layout calls back into materialization through GPUI. Restore the outer
/// content when a nested dock finishes, including on an early return.
struct ContentSlot(Option<AnyElement>);

impl ContentSlot {
    fn install(content: AnyElement) -> Self {
        Self(DOCK_CONTENT.with(|slot| slot.borrow_mut().replace(content)))
    }
}

impl Drop for ContentSlot {
    fn drop(&mut self) {
        DOCK_CONTENT.with(|slot| *slot.borrow_mut() = self.0.take());
    }
}

pub(crate) fn take_dock_content() -> Option<AnyElement> {
    DOCK_CONTENT.with(|slot| slot.borrow_mut().take())
}

/// The area and its groups share callback slots and the last drawn contexts.
#[derive(Clone)]
pub(crate) struct ScriptDockSkin {
    chrome: Rc<dyn DockChrome>,
    contexts: Rc<DockContexts>,
    slots: Rc<DockChromeSlots>,
}

impl ScriptDockSkin {
    pub(crate) fn new(chrome: impl DockChrome + 'static) -> Self {
        Self {
            chrome: Rc::new(chrome),
            contexts: Rc::default(),
            slots: Rc::default(),
        }
    }

    pub(crate) fn contexts(&self) -> Rc<DockContexts> {
        self.contexts.clone()
    }

    /// Where the next frame's chrome handlers are written.
    pub(crate) fn slots(&self) -> Rc<DockChromeSlots> {
        self.slots.clone()
    }
}

impl DockAreaRenderer for ScriptDockSkin {
    fn render_dock(
        &self,
        dock: &DockContext,
        content: AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        self.contexts.record_dock(dock);
        let Some(handler) = self.slots.get().dock else {
            return content;
        };
        // dock_content() can take the panel tree exactly once. Preserve unplaced
        // panels even if a script returns null or forgets its content slot.
        let _slot = ContentSlot::install(content);
        let drawn = self.chrome.draw(
            ChromeSlot::Dock(dock.placement()),
            handler,
            dock_data(dock),
            window,
            cx,
        );
        match (drawn, take_dock_content()) {
            (Some(drawn), None) => drawn,
            (Some(drawn), Some(content)) => {
                tracing::warn!("dock chrome omitted dock_content(), placing panels after it");
                div()
                    .size_full()
                    .child(drawn)
                    .child(content)
                    .into_any_element()
            }
            (None, Some(content)) => content,
            (None, None) => Empty.into_any_element(),
        }
    }

    fn tab_group_renderer(&self) -> Rc<dyn TabGroupRenderer> {
        Rc::new(self.clone())
    }
}

impl TabGroupRenderer for ScriptDockSkin {
    fn render_tab_bar(
        &self,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        self.contexts.record_tab_group(group);
        self.slots
            .get()
            .tab_bar
            .and_then(|handler| {
                self.chrome.draw(
                    ChromeSlot::TabBar(group.node().as_u64()),
                    handler,
                    tab_group_data(group, cx),
                    window,
                    cx,
                )
            })
            .unwrap_or_else(|| Empty.into_any_element())
    }

    // The default renderer still paints hidden views in collapsed groups.
    fn render_active_panel(
        &self,
        panel: AnyView,
        group: &TabGroupContext,
        _: &mut Window,
        _: &mut App,
    ) -> AnyElement {
        if group.is_collapsed() {
            return Empty.into_any_element();
        }

        panel.into_any_element()
    }

    fn render_empty(
        &self,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        self.contexts.record_tab_group(group);
        self.chrome.draw(
            ChromeSlot::EmptyGroup(group.node().as_u64()),
            self.slots.get().empty_group?,
            tab_group_data(group, cx),
            window,
            cx,
        )
    }

    fn render_drop_indicator(
        &self,
        indicator: DropIndicator,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        self.chrome.draw(
            ChromeSlot::DropIndicator,
            self.slots.get().drop_indicator?,
            drop_indicator_data(&indicator),
            window,
            cx,
        )
    }
}
