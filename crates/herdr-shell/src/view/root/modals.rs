//! A sheet sits below every dialog, including dialogs opened before the sheet.
use super::ShellRoot;
use crate::view::ScriptView;
use gpui::{
    AnyView, App, Context, FocusHandle, Hsla, InteractiveElement as _, ParentElement as _,
    Styled as _, WeakFocusHandle, Window, div, hsla, prelude::FluentBuilder as _,
};
use gpui_base::{ColorTokens, Dialog, Placement, RadiusTokens, Sheet, SpacingTokens, v_flex};

pub(super) struct Layer<T> {
    content: AnyView,
    focus_handle: FocusHandle,
    restore_focus: Option<WeakFocusHandle>,
    options: T,
}

impl<T> Layer<T> {
    fn new(content: AnyView, options: T, cx: &App) -> Self {
        Self {
            content,
            options,
            focus_handle: cx.focus_handle(),
            restore_focus: None,
        }
    }

    fn prepare(&self, cx: &mut App) -> bool {
        let Ok(view) = self.content.clone().downcast::<ScriptView>() else {
            return true;
        };
        view.update(cx, |view, _| {
            if view.is_retired() {
                return false;
            }
            // A live overlay can close over changing state in its opening view.
            view.invalidate();
            true
        })
    }
}

impl ShellRoot {
    /// How many dialogs are open. The topmost is the only interactive one.
    pub fn dialog_count(&self) -> usize {
        self.dialogs.len()
    }

    /// The dialog that owns focus, keyboard dismissal, and the backdrop.
    pub fn topmost_dialog(&self) -> Option<&AnyView> {
        self.dialogs.last().map(|dialog| &dialog.content)
    }

    pub fn sheet(&self) -> Option<&AnyView> {
        self.sheet.as_ref().map(|sheet| &sheet.content)
    }

    pub fn open_dialog(&mut self, content: AnyView, window: &mut Window, cx: &mut Context<Self>) {
        self.open_dialog_with(content, DialogOptions::default(), window, cx);
    }

    pub fn open_dialog_with(
        &mut self,
        content: AnyView,
        options: DialogOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut dialog = Layer::new(content, options, cx);
        dialog.restore_focus = window.focused(cx).map(|focus| focus.downgrade());
        dialog.focus_handle.focus(window, cx);
        self.dialogs.push(dialog);
        cx.notify();
    }

    pub fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(dialog) = self.dialogs.pop() else {
            return false;
        };
        restore_focus(dialog.restore_focus, window, cx);
        cx.notify();
        true
    }

    /// Restore the original focus once. A sheet below the dialogs stays open.
    pub fn close_all_dialogs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> usize {
        let count = self.dialogs.len();
        if let Some(first) = self.dialogs.first_mut() {
            let restore = first.restore_focus.take();
            self.dialogs.clear();
            restore_focus(restore, window, cx);
            cx.notify();
        }
        count
    }

    /// Replaces the sheet without moving focus out of an open dialog.
    pub fn open_sheet(
        &mut self,
        placement: Placement,
        content: AnyView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_sheet(Some(Layer::new(content, placement, cx)), window, cx);
        cx.notify();
    }

    pub fn close_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.sheet.is_none() {
            return false;
        }
        self.set_sheet(None, window, cx);
        cx.notify();
        true
    }

    fn set_sheet(
        &mut self,
        next: Option<Layer<Placement>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Splice the sheet into the bottom dialog's return path. Its input
        // may own focus right now, so leave the live focus handle alone.
        let bottom = self.dialogs.first_mut();
        let mut target = match self.sheet.take() {
            Some(sheet) => sheet.restore_focus,
            None => match &bottom {
                Some(first) => first.restore_focus.clone(),
                None => window.focused(cx).map(|focus| focus.downgrade()),
            },
        };
        if let Some(mut sheet) = next {
            sheet.restore_focus = target;
            target = Some(sheet.focus_handle.downgrade());
            self.sheet = Some(sheet);
        }
        if let Some(first) = bottom {
            first.restore_focus = target;
        } else {
            restore_focus(target, window, cx);
        }
    }

    pub(super) fn prepare_layers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet.as_ref().is_some_and(|sheet| !sheet.prepare(cx)) {
            self.set_sheet(None, window, cx);
        }

        // A reload can remove the middle of a stack shared by several copies.
        // Pass the first removed layer's return path to the next surviving one.
        let mut removed = None;
        self.dialogs.retain_mut(|dialog| {
            if let Some(target) = removed.take() {
                dialog.restore_focus = target;
            }
            if dialog.prepare(cx) {
                return true;
            }
            removed = Some(dialog.restore_focus.take());
            false
        });
        if let Some(target) = removed {
            restore_focus(target, window, cx);
        }
    }

    pub(super) fn dialog_layer(
        &self,
        colors: &ColorTokens,
        radius: &RadiusTokens,
        spacing: &SpacingTokens,
        cx: &mut Context<Self>,
    ) -> Vec<Dialog> {
        let root = cx.entity();
        let topmost_index = self.dialogs.len().saturating_sub(1);

        self.dialogs
            .iter()
            .enumerate()
            .map(|(index, dialog)| {
                let topmost = index == topmost_index;
                let root = root.clone();
                let owner = dialog.focus_handle.clone();

                Dialog::new(cx)
                    .focus_handle(dialog.focus_handle.clone())
                    .layer(index, topmost)
                    .close_on_escape(topmost && dialog.options.escape_dismissable)
                    .close_on_backdrop_press(dialog.options.backdrop_dismissable)
                    .on_ok(|_, _, _| false)
                    .request_close(move |_, window, cx| {
                        root.update(cx, |root, cx| {
                            if root
                                .dialogs
                                .last()
                                .is_some_and(|top| top.focus_handle == owner)
                            {
                                root.close_dialog(window, cx);
                            }
                        });
                    })
                    .when(topmost, |this| {
                        this.backdrop(div().absolute().inset_0().bg(backdrop_color()))
                    })
                    .popup(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                v_flex()
                                    .occlude()
                                    .bg(colors.surface)
                                    .text_color(colors.surface_foreground)
                                    .border_1()
                                    .border_color(colors.border)
                                    .rounded(radius.lg)
                                    .p(spacing.lg)
                                    .child(dialog.content.clone()),
                            ),
                    )
            })
            .collect()
    }

    pub(super) fn sheet_layer(
        &self,
        colors: &ColorTokens,
        spacing: &SpacingTokens,
        cx: &mut Context<Self>,
    ) -> Option<Sheet> {
        let sheet = self.sheet.as_ref()?;
        let root = cx.entity();
        let placement = sheet.options;
        let owner = sheet.focus_handle.clone();

        Some(
            Sheet::new(cx)
                .focus_handle(sheet.focus_handle.clone())
                .overlay_interactive(self.dialogs.is_empty())
                .request_close(move |window, cx| {
                    root.update(cx, |root, cx| {
                        if root.dialogs.is_empty()
                            && root
                                .sheet
                                .as_ref()
                                .is_some_and(|sheet| sheet.focus_handle == owner)
                        {
                            root.close_sheet(window, cx);
                        }
                    });
                })
                .overlay(div().absolute().inset_0().bg(backdrop_color()))
                .surface(
                    v_flex()
                        .occlude()
                        .absolute()
                        .map(|this| match placement {
                            Placement::Left => {
                                this.top_0().bottom_0().left_0().w_1_3().border_r_1()
                            }
                            Placement::Right => {
                                this.top_0().bottom_0().right_0().w_1_3().border_l_1()
                            }
                            Placement::Top => this.left_0().right_0().top_0().h_1_3().border_b_1(),
                            Placement::Bottom => {
                                this.left_0().right_0().bottom_0().h_1_3().border_t_1()
                            }
                        })
                        .bg(colors.surface)
                        .text_color(colors.surface_foreground)
                        .border_color(colors.border)
                        .p(spacing.lg)
                        .child(sheet.content.clone()),
                ),
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DialogOptions {
    escape_dismissable: bool,
    backdrop_dismissable: bool,
}

impl Default for DialogOptions {
    fn default() -> Self {
        Self {
            escape_dismissable: true,
            backdrop_dismissable: true,
        }
    }
}

impl DialogOptions {
    /// Sets whether Escape closes this dialog while it is topmost.
    pub fn escape_dismissable(mut self, dismissable: bool) -> Self {
        self.escape_dismissable = dismissable;
        self
    }

    /// Sets whether pressing the backdrop closes this dialog.
    pub fn backdrop_dismissable(mut self, dismissable: bool) -> Self {
        self.backdrop_dismissable = dismissable;
        self
    }
}

fn restore_focus(handle: Option<WeakFocusHandle>, window: &mut Window, cx: &mut App) {
    if let Some(handle) = handle.and_then(|handle| handle.upgrade()) {
        window.focus(&handle, cx);
    }
}

fn backdrop_color() -> Hsla {
    hsla(0., 0., 0., 0.5)
}
