//! GPUI owns the layout. Scripts supply panel lifecycles and chrome through
//! narrow callbacks. No script values belong to the native panel registry.
mod chrome;
mod commands;
mod panels;
mod state;

pub(crate) use chrome::{
    ChromeSlot, DockChrome, DockChromeHooks, DockChromeSlots, ScriptDockSkin, take_dock_content,
};
pub(crate) use commands::{DockAction, DockCommand, DockContexts, ResizingDock};
pub(crate) use panels::{
    PanelScript, PanelSettings, ScriptPanel, panel_name, register_panel, remove_panel,
};
pub(crate) use state::list_panels;
