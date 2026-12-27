use super::{ApplicationGeneration, EntityHandle, EntityLimitError, EntityStore, Record};

use gpui::{App, AppContext as _, Entity, Window};
use gpui_base::input::{EditorState, InputEditorStyle, InputState, TabSize, TextareaState};
use std::{collections::HashMap, rc::Rc};
#[derive(serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct EditorOptions {
    pub language: String,
    pub value: String,
    pub line_numbers: bool,
    pub folding: bool,
    pub readonly: bool,
    pub soft_wrap: bool,
    /// Columns per tab and spaces per indent; checked before it reaches the state.
    pub tab_size: f64,
    pub hard_tabs: bool,
    pub syntax: HashMap<String, String>,
    pub font_family: Option<String>,
    pub font_size: Option<f32>,
}

impl Default for EditorOptions {
    fn default() -> Self {
        Self {
            language: String::new(),
            value: String::new(),
            line_numbers: true,
            folding: true,
            readonly: false,
            soft_wrap: false,
            tab_size: TabSize::default().tab_size as f64,
            hard_tabs: TabSize::default().hard_tabs,
            syntax: HashMap::new(),
            font_family: None,
            font_size: None,
        }
    }
}

impl EntityStore {
    pub fn create_input(
        &mut self,
        placeholder: Option<String>,
        value: Option<String>,
        application: Option<Rc<ApplicationGeneration>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<EntityHandle, EntityLimitError> {
        self.retain(application, || {
            let state = cx.new(|cx| {
                let mut state = InputState::new(window, cx);
                if let Some(placeholder) = placeholder {
                    state = state.placeholder(placeholder);
                }
                state
            });

            if let Some(value) = value {
                state.update(cx, |state, cx| state.set_value(value, window, cx));
            }

            Record::Input {
                state,
                subscriptions: Vec::new(),
            }
        })
    }

    pub fn input(&self, handle: EntityHandle) -> Option<Entity<InputState>> {
        match self.record(handle) {
            Some(Record::Input { state, .. }) => Some(state.clone()),
            _ => None,
        }
    }

    pub fn create_textarea(
        &mut self,
        placeholder: Option<String>,
        value: Option<String>,
        rows: Option<usize>,
        application: Option<Rc<ApplicationGeneration>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<EntityHandle, EntityLimitError> {
        self.retain(application, || {
            let state = cx.new(|cx| {
                let mut state = TextareaState::new(window, cx);
                if let Some(placeholder) = placeholder {
                    state = state.placeholder(placeholder);
                }
                if let Some(rows) = rows {
                    state = state.rows(rows);
                }
                state
            });

            if let Some(value) = value {
                state.update(cx, |state, cx| state.set_value(value, window, cx));
            }

            Record::Textarea {
                state,
                subscriptions: Vec::new(),
            }
        })
    }

    pub fn textarea(&self, handle: EntityHandle) -> Option<Entity<TextareaState>> {
        match self.record(handle) {
            Some(Record::Textarea { state, .. }) => Some(state.clone()),
            _ => None,
        }
    }

    pub(crate) fn create_editor(
        &mut self,
        options: EditorOptions,
        tab: TabSize,
        style: InputEditorStyle,
        application: Option<Rc<ApplicationGeneration>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<EntityHandle, EntityLimitError> {
        self.retain(application, || {
            let state = cx.new(|cx| {
                let mut state = EditorState::new(window, cx)
                    .language(options.language)
                    .line_number(options.line_numbers)
                    .folding(options.folding)
                    .soft_wrap(options.soft_wrap)
                    .tab_size(tab);
                state.set_readonly(options.readonly, cx);
                state.set_editor_style(style);
                state.set_highlighter_factory(
                    Rc::new(|language| {
                        crate::components::syntax::SyntectHighlighter::new(language).map(
                            |highlighter| {
                                Box::new(highlighter) as Box<dyn gpui_base::input::InputHighlighter>
                            },
                        )
                    }),
                    cx,
                );
                state
            });
            state.update(cx, |state, cx| state.set_value(options.value, window, cx));
            Record::Editor {
                state,
                font_family: options.font_family,
                font_size: options.font_size,
                subscriptions: Vec::new(),
            }
        })
    }

    pub fn editor(&self, handle: EntityHandle) -> Option<Entity<EditorState>> {
        match self.record(handle) {
            Some(Record::Editor { state, .. }) => Some(state.clone()),
            _ => None,
        }
    }

    pub(crate) fn editor_font(&self, handle: EntityHandle) -> (Option<String>, Option<f32>) {
        match self.record(handle) {
            Some(Record::Editor {
                font_family,
                font_size,
                ..
            }) => (font_family.clone(), *font_size),
            _ => (None, None),
        }
    }
}
