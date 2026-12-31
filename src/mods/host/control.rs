//! A control-socket request has exactly one recipient and one reply.
//! It cannot arrive through a key binding, a mod's run(), or a broadcast.
use crate::mods::{ControlReply, from_host, to_host};
use herdr_shell::{HostError, HostModule, HostValue};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Waiting(async_channel::Sender<HostValue>),
    Busy(String, Sender<Value>),
}

#[derive(Clone, Default)]
pub(super) struct Control(Rc<RefCell<State>>);

impl Control {
    // Don't queue behind a long-running operation. In particular a write
    // must not start minutes after the requesting CLI has timed out.
    pub(super) fn submit(&self, name: &str, args: Value, reply: ControlReply) {
        let ControlReply {
            channel: reply,
            deadline,
        } = reply;
        if deadline <= SystemTime::now() {
            let _ = reply.send(json!({"error":"PR request expired."}));
            return;
        }
        let mut state = self.0.borrow_mut();
        let State::Waiting(listener) = &*state else {
            let error = if matches!(*state, State::Busy(..)) {
                "PR utility busy. Wait for the current request."
            } else {
                "The installed PR utility does not accept requests."
            };
            let _ = reply.send(json!({"error": error}));
            return;
        };
        // A preview uses this host-assigned ID to correlate its later
        // confirmation. It must not be reused across Desktop restarts.
        let id = crate::model::fresh_id("pr", None);
        let deadline = deadline
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let message = json!({"id": id, "name": name, "args": args, "deadline": deadline});
        if listener.try_send(to_host(&message)).is_ok() {
            *state = State::Busy(id, reply);
        } else {
            *state = State::Idle;
            let _ = reply.send(json!({"error": "The PR utility has closed."}));
        }
    }

    fn listen(&self) -> Result<async_channel::Receiver<HostValue>, HostError> {
        let mut state = self.0.borrow_mut();
        if !matches!(*state, State::Idle) {
            return Err(HostError::new(
                "This copy already has a control request or listener.",
            ));
        }
        let (sender, receiver) = async_channel::bounded(1);
        *state = State::Waiting(sender);
        Ok(receiver)
    }

    fn answer(&self, id: &str, value: Value) -> Result<(), HostError> {
        let mut state = self.0.borrow_mut();
        if !matches!(&*state, State::Busy(current, _) if current == id) || !value.is_object() {
            return Err(HostError::new(
                "Expected a reply object for this copy's current request.",
            ));
        }
        if let State::Busy(_, reply) = std::mem::take(&mut *state) {
            let _ = reply.send(value);
        }
        Ok(())
    }
}

pub(super) fn bind(module: HostModule, control: Option<Control>) -> HostModule {
    let source = control.clone();
    module
        .async_function("nextControlRequest", move |_| {
            let receiver = source.as_ref().map(Control::listen).transpose()?;
            Ok(async move {
                let Some(receiver) = receiver else {
                    return std::future::pending().await;
                };
                receiver
                    .recv()
                    .await
                    .map_err(|_| HostError::new("Control request cancelled."))
            })
        })
        .function("answerControlRequest", move |args| {
            let control = control
                .as_ref()
                .ok_or_else(|| HostError::new("No mounted view."))?;
            control.answer(args.string(0)?, from_host(args.value(1)?))?;
            Ok(HostValue::Null)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn expired_socket_requests_do_not_reach_the_mod() {
        let control = Control::default();
        let listener = control.listen().unwrap();
        let (reply, result) = mpsc::channel();
        control.submit(
            "prs.list",
            Value::Null,
            ControlReply::new(reply, Duration::ZERO),
        );
        assert_eq!(result.try_recv().unwrap()["error"], "PR request expired.");
        assert!(listener.is_empty());
        let (reply, _result) = mpsc::channel();
        control.submit(
            "prs.list",
            Value::Null,
            ControlReply::new(reply, Duration::from_secs(30)),
        );
        assert!(listener.try_recv().is_ok());
    }

    #[test]
    fn replies_are_bound_to_one_copy_and_one_invocation() {
        let control = Control::default();
        let listener = control.listen().unwrap();
        let (reply, result) = mpsc::channel();
        control.submit(
            "prs.list",
            json!({"space":"s"}),
            ControlReply::new(reply, Duration::from_secs(30)),
        );
        let request = from_host(&listener.try_recv().unwrap());
        let id = request["id"].as_str().unwrap();
        assert_eq!(request["args"]["space"], "s");
        assert!(request["deadline"].as_u64().unwrap() > 0);
        let (second, busy) = mpsc::channel();
        control.submit(
            "prs.list",
            Value::Null,
            ControlReply::new(second, Duration::from_secs(30)),
        );
        assert!(busy.try_recv().unwrap()["error"].is_string());
        assert!(control.listen().is_err());
        assert!(Control::default().answer(id, json!({})).is_err());
        assert!(control.answer("wrong", json!({})).is_err());
        assert!(result.try_recv().is_err());
        control.answer(id, json!({"ok":true})).unwrap();
        assert_eq!(result.try_recv().unwrap()["ok"], true);
        assert!(control.answer(id, json!({})).is_err());
        assert!(control.listen().is_ok());
    }
}
