use crate::mods::{Request, WindowHost, from_host, new_overlay_id};
use herdr_shell::{HostError, HostModule, HostObject, HostValue};
use serde_json::{Value, json};

pub(super) fn bind(module: HostModule, name: String, host: std::rc::Rc<WindowHost>) -> HostModule {
    let notify = host.clone();
    let withdraw = host.clone();
    let clicks = std::cell::OnceCell::new();
    let (notify_as, withdraw_as) = (name.clone(), name.clone());
    module
        .function("systemNotify", move |a| {
            let n = from_host(a.value(0)?);
            let field = |k: &str| {
                n.get(k)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            let (tag, title) = (field("tag"), field("title"));
            if tag.is_empty() || title.is_empty() {
                return Err(HostError::new("systemNotify needs { tag, title }"));
            }
            notify.post(Request::SystemNotify(
                crate::platform::notifications::notification(
                    &notify_as,
                    &tag,
                    title,
                    field("body"),
                ),
            ));
            Ok(HostValue::Null)
        })
        .function("withdrawSystemNotification", move |a| {
            withdraw.post(Request::WithdrawSystemNotification(
                crate::platform::notifications::system_tag(&withdraw_as, a.string(0)?),
            ));
            Ok(HostValue::Null)
        })
        .function("notify", move |a| {
            let id = new_overlay_id();
            let n = from_host(a.value(0)?);
            host.post(Request::OpenOverlay {
                id: id.clone(),
                spec: json!({ "kind": "toast", "notification": n }),
            });
            Ok(id.into())
        })
        .async_function("nextSystemNotificationClick", move |_| {
            let rx = clicks
                .get_or_init(|| crate::platform::notifications::listen(&name))
                .clone();
            Ok(async move {
                let tag = rx
                    .recv()
                    .await
                    .map_err(|_| HostError::new("herdr-app is shutting down"))?;
                Ok(HostObject::new().field("tag", tag).into())
            })
        })
}
