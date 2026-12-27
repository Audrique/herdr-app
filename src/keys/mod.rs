//! Keyboard maps belong to the GPUI app. Each window owns its Whistle mode.
//! Native and Whistle sections can fail independently. Only a shortcut that
//! steals the return to typing must reject both sections together.

mod bindings;
#[cfg(target_os = "linux")]
pub(crate) mod browser;
mod client;
mod mode;
pub(crate) use mode::{KeyboardMode, enters_navigation};
pub(crate) mod dialog;
pub mod source;
mod widgets;

#[cfg(all(test, target_os = "macos"))]
pub use bindings::DEFAULTS;
#[cfg(test)]
pub use bindings::parse;
pub use bindings::{CommandBinding, path, shortcut_label};
use gpui::{App, KeyBinding};
use std::{cell::RefCell, rc::Rc};

type Listing = Vec<(String, String, String)>;

#[derive(Default)]
struct Published {
    listing: Option<Rc<Listing>>,
    // Private to the managed anchor. Never copy this source into shared.json or Help.
    client: Option<serde_json::Value>,
}

#[derive(Clone, Default)]
pub(crate) struct Shortcuts(Rc<RefCell<Published>>);
impl gpui::Global for Shortcuts {}

impl Shortcuts {
    pub fn for_app(cx: &mut App) -> Self {
        cx.default_global::<Self>().clone()
    }

    pub fn listing(&self) -> Rc<Listing> {
        self.0
            .borrow()
            .listing
            .clone()
            .unwrap_or_else(|| Rc::new(bindings::default_listing()))
    }

    pub fn client(&self) -> Option<serde_json::Value> {
        self.0.borrow().client.clone()
    }

    pub fn reload(&self, cx: &mut App, source: Option<&source::Source>) -> Result<(), String> {
        let mut document = source.map(source::Source::prepare);
        let text = bindings::read();
        let candidate = text
            .as_deref()
            .map_err(Clone::clone)
            .and_then(|text| Compiled::prepare(cx, text, document.as_mut()));
        let (install, result) = match candidate {
            Ok(compiled) => (Some(compiled), Ok(())),
            Err(error) if self.0.borrow().listing.is_none() => {
                // On first launch try the personal native file alone, then
                // the shipped map in memory. Leave a broken file for repair.
                let fallback = text
                    .ok()
                    .filter(|_| document.is_some())
                    .and_then(|text| Compiled::prepare(cx, &text, None).ok())
                    .unwrap_or_else(|| Compiled::defaults(cx));
                (Some(fallback), Err(error))
            }
            Err(error) => (None, Err(error)),
        };
        let listing = install.map(|compiled| compiled.install(cx));
        let mut published = self.0.borrow_mut();
        if let Some(listing) = listing {
            published.listing = Some(Rc::new(listing));
        }
        published.client = document.map(source::Document::for_whistle);
        result
    }
}

struct Compiled {
    widgets: Vec<KeyBinding>,
    native: Vec<KeyBinding>,
    dialog: dialog::Dialog,
    #[cfg(target_os = "linux")]
    browser: browser::BrowserKeys,
    listing: Listing,
}

impl Compiled {
    fn defaults(cx: &mut App) -> Self {
        Self::prepare(cx, bindings::DEFAULTS, None).expect("shipped shortcuts must compile")
    }

    fn prepare(
        cx: &mut App,
        text: &str,
        document: Option<&mut source::Document>,
    ) -> Result<Self, String> {
        let sections = bindings::decode(text)?;
        let os = cx.platform_info().os;
        let file = document
            .as_deref()
            .map_or("keybindings.json", |doc| doc.name);
        let client_text = document
            .as_deref()
            .map(|doc| {
                doc.json
                    .as_deref()
                    .map_err(|error| format!("{file}: {error}"))
            })
            .transpose()?;
        let client =
            client::Client::parse(client_text, os).map_err(|error| format!("{file}: {error}"))?;
        let whistle =
            cfg!(target_os = "linux") && crate::workspace::mods_dir().join("nix-whistle").is_dir();

        let (native, mut listing) = bindings::compile(client.apply(sections, whistle, os), cx)?;
        let dialog = dialog::Dialog::compile(&client.dialog, os, client.widgets.get("input"))
            .map_err(|error| format!("{file}: {error}"))?;
        #[cfg(target_os = "linux")]
        if whistle
            && let Some(document) = document
            && let Some(problem) = client.typing_conflict(&listing)
        {
            let message = format!("{file}: {problem}");
            document.json = Err(problem);
            return Err(message);
        }
        dialog.describe(&mut listing);
        #[cfg(target_os = "linux")]
        let browser = browser::BrowserKeys::compile(&client, &dialog, &mut listing, whistle)
            .map_err(|error| format!("{file}: {error}"))?;

        let widgets = widgets::compile(cx, &client.widgets, &mut listing)
            .map_err(|error| format!("{file}: {error}"))?;
        Ok(Self {
            widgets,
            native,
            dialog,
            #[cfg(target_os = "linux")]
            browser,
            listing,
        })
    }

    fn install(self, cx: &mut App) -> Listing {
        #[cfg(target_os = "linux")]
        cx.set_global(self.browser);
        cx.clear_key_bindings();
        cx.bind_keys(self.widgets);
        cx.bind_keys(self.native);
        cx.bind_keys(self.dialog.bindings());
        cx.set_global(self.dialog);
        #[cfg(target_os = "macos")]
        crate::platform::macos::refresh_menus(cx);
        self.listing
    }
}

#[cfg(test)]
pub(crate) fn install_defaults(cx: &mut App) {
    Compiled::defaults(cx).install(cx);
}
