//! A web link belongs to the window that mounted the script. It can be
//! clicked while Browser is closed. Explicit launches require its live copy.
use super::{Request, WindowHost};
#[cfg(target_os = "linux")]
use crate::mods::shared;
use herdr_shell::{HostModule, HostValue};
use std::rc::Rc;

#[cfg(target_os = "linux")]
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
    let edit = launch.clone();
    let module = module.function("editBrowserAddress", move |_| {
        edit.post(Request::EditBrowser(copy));
        Ok(HostValue::Null)
    });
    #[cfg(target_os = "linux")]
    let module = module
        .function("openBrowser", move |a| {
            launch.post(Request::LaunchBrowser {
                copy: Some(copy),
                choice: shared("browser").unwrap_or_else(|| serde_json::json!({})),
                url: a.string(0)?.to_owned(),
            });
            Ok(HostValue::Null)
        })
        .async_function("browserChoices", |_| {
            Ok(super::worker("browser discovery failed", || {
                Ok(crate::mods::to_host(&crate::workspace::browser::choices()))
            }))
        });
    let linux = if cfg!(target_os = "linux") {
        "\nexport function openBrowser(url: string): void;\nexport function browserChoices(): Promise<unknown[]>;"
    } else {
        ""
    };
    module.declarations(format!(
        "{}\nexport function editBrowserAddress(): void;{linux}",
        crate::workspace::DECLARATIONS
    ))
}
