use super::{Core, DATA, HEADER, Routes};
use serde_json::Value;
use std::sync::{Arc, Mutex, atomic::AtomicU64, mpsc};

/// A core that is never there, for tests that open the window: every call
/// fails at once, and it never reports the loss (so nothing reconnects).
pub fn offline() -> Arc<Core> {
    test_core(true).0
}

pub(super) fn test_core(closed: bool) -> (Arc<Core>, mpsc::Receiver<Vec<u8>>) {
    let (writer, frames) = mpsc::channel();
    let core = Arc::new(Core {
        hello: Value::Null,
        writer,
        routes: Arc::new(Mutex::new(Routes {
            closed,
            ..Default::default()
        })),
        next_id: AtomicU64::new(1),
        connection: None,
    });
    (core, frames)
}

pub fn with_test_rpc(
    mut rpc: impl FnMut(Value) -> Option<std::result::Result<Value, Value>> + Send + 'static,
) -> Arc<Core> {
    let (core, frames) = test_core(false);
    let routes = core.routes.clone();
    std::thread::spawn(move || {
        for frame in frames {
            if frame[..5] != [0, 0, 0, 0, DATA] {
                continue;
            }
            let request: Value = serde_json::from_slice(&frame[HEADER..]).unwrap();
            let id = request["id"].as_u64().unwrap();
            if let Some(result) = rpc(request)
                && let Some(reply) = routes.lock().unwrap().replies.remove(&id)
            {
                let _ = reply.send(result);
            }
        }
    });
    core
}
