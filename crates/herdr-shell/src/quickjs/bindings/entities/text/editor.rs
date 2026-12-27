use crate::quickjs::ShellRuntime;
use crate::runtime::entities::{EntityHandle, EntityStore};
use crate::runtime::scope;
use crate::view::spec::Component;
use rquickjs::{Ctx, Exception, Object, Result as JsResult, function::Func};
use std::rc::Weak;

use super::super::{element, entity_limit_reached, needs_call, refuse_creation_in_render, upgrade};

pub(super) fn install(globals: &Object<'_>, runtime: &Weak<ShellRuntime>) -> JsResult<()> {
    super::bind(
        globals,
        runtime,
        "editor",
        live_editor,
        "__editor_text_call",
        crate::components::input_tokens::invoke_editor,
    )?;
    element(
        globals,
        runtime,
        "__editor_element",
        "editor",
        EntityStore::editor,
        Component::Editor,
    )?;
    let create_editor = runtime.clone();
    globals.set(
        "__editor_state_new",
        Func::from(
            move |ctx: Ctx<'_>, json: String| -> JsResult<EntityHandle> {
                refuse_creation_in_render(&ctx, "EditorState.new(...)")?;
                let options: crate::runtime::entities::EditorOptions = serde_json::from_str(&json)
                    .map_err(|error| Exception::throw_type(&ctx, &error.to_string()))?;
                // HERDR: reject invalid editor font sizes before retaining state.
                if options
                    .font_size
                    .is_some_and(|size| !size.is_finite() || size <= 0.)
                {
                    return Err(Exception::throw_type(
                        &ctx,
                        "EditorState font_size must be positive and finite",
                    ));
                }
                let tab = editor_tab_size(
                    &ctx,
                    "EditorState tab_size",
                    options.tab_size,
                    options.hard_tabs,
                )?;
                let mut colors = std::collections::HashMap::new();
                for (name, value) in &options.syntax {
                    let color = crate::runtime::value::Bridged::Str(value.clone())
                        .as_color()
                        .map_err(|error| Exception::throw_type(&ctx, &error.to_string()))?;
                    colors.insert(name.clone(), color);
                }
                let style = gpui_base::input::InputEditorStyle {
                    highlight_styles: std::sync::Arc::new(crate::components::syntax::SyntaxStyles(
                        colors,
                    )),
                    ..Default::default()
                };
                let store = upgrade(&create_editor, &ctx)?;
                scope::with_current(|window, cx| {
                    store
                        .entities()
                        .create_editor(
                            options,
                            tab,
                            style,
                            scope::current_application_generation(),
                            window,
                            cx,
                        )
                        .map_err(|_| entity_limit_reached(&ctx))
                })
                .ok_or_else(|| needs_call(&ctx, "EditorState.new(...)"))?
            },
        ),
    )?;

    let tab_editor = runtime.clone();
    globals.set(
        "__editor_set_tab_size",
        Func::from(
            move |ctx: Ctx<'_>,
                  handle: EntityHandle,
                  tab_size: f64,
                  hard_tabs: bool|
                  -> JsResult<()> {
                let tab = editor_tab_size(&ctx, "set_tab_size(tab_size)", tab_size, hard_tabs)?;
                let state = live_editor(&ctx, &tab_editor, handle)?;
                scope::with_current(|_, cx| {
                    state.update(cx, |state, cx| state.set_tab_size(tab, cx));
                })
                .ok_or_else(|| needs_call(&ctx, "set_tab_size()"))
            },
        ),
    )?;

    let wrap_editor = runtime.clone();
    globals.set(
        "__editor_set_soft_wrap",
        Func::from(
            move |ctx: Ctx<'_>, handle: EntityHandle, wrap: bool| -> JsResult<()> {
                let state = live_editor(&ctx, &wrap_editor, handle)?;
                scope::with_current(|window, cx| {
                    state.update(cx, |state, cx| state.set_soft_wrap(wrap, window, cx));
                })
                .ok_or_else(|| needs_call(&ctx, "set_soft_wrap()"))
            },
        ),
    )?;

    Ok(())
}

const MAX_TAB_SIZE: f64 = 16.;

fn editor_tab_size(
    ctx: &Ctx<'_>,
    what: &str,
    tab_size: f64,
    hard_tabs: bool,
) -> JsResult<gpui_base::input::TabSize> {
    if tab_size.fract() != 0. || !(1. ..=MAX_TAB_SIZE).contains(&tab_size) {
        return Err(Exception::throw_type(
            ctx,
            &format!("{what} must be a whole number from 1 to {MAX_TAB_SIZE}"),
        ));
    }
    Ok(gpui_base::input::TabSize {
        tab_size: tab_size as usize,
        hard_tabs,
    })
}

// HERDR: a distinct resolver prevents mixing code-editor and textarea handles.
fn live_editor(
    ctx: &Ctx<'_>,
    runtime: &Weak<ShellRuntime>,
    handle: EntityHandle,
) -> JsResult<gpui::Entity<gpui_base::input::EditorState>> {
    upgrade(runtime, ctx)?
        .entities()
        .editor(handle)
        .ok_or_else(|| Exception::throw_type(ctx, "this editor state has been released"))
}
