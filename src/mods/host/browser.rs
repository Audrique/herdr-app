//! A web link belongs to the window that mounted the script. It can be
//! clicked while Browser is closed. Explicit launches require its live copy.
use super::{Request, WindowHost, worker};
use crate::mods::{shared, to_host};
use herdr_shell::{HostModule, HostValue};
use serde_json::json;
use std::rc::Rc;

impl WindowHost {
    pub fn route_browser_url(&self, url: &str) -> bool {
        if !url.split_once(':').is_some_and(|(scheme, _)| {
            scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
        }) {
            return false;
        }
        let Some(choice) = shared("browser").filter(|choice| choice["links"] == true) else {
            return false;
        };
        self.post(Request::LaunchBrowser {
            copy: None,
            choice,
            url: url.into(),
        });
        true
    }
}

pub(super) fn bind(module: HostModule, launch: Rc<WindowHost>, copy: u64) -> HostModule {
    module
        .function("openBrowser", move |a| {
            launch.post(Request::LaunchBrowser {
                copy: Some(copy),
                choice: shared("browser").unwrap_or_else(|| json!({})),
                url: a.string(0)?.to_owned(),
            });
            Ok(HostValue::Null)
        })
        .async_function("browserChoices", |_| {
            Ok(worker("browser discovery failed", || {
                Ok(to_host(&crate::workspace::browser::choices()))
            }))
        })
        .declarations(format!("{}\nexport function openBrowser(url: string): void;\nexport function browserChoices(): Promise<unknown[]>;", crate::workspace::DECLARATIONS))
}
