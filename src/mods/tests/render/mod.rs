//! Shipped JS descriptions and native rendering regressions.
use super::*;
use crate::layout::Node;
use crate::workspace::{DECLARATIONS, DEFAULT_ADDONS, DEFAULT_MODS, FRAME_MODS};
use herdr_shell::DescriptionSession;
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

mod frame;
mod images;
mod imports;
mod machines;
mod pointer;
mod settings;
mod text;
mod views;

const DESKTOP_KEYS: &str = include_str!("../../../../defaults/keys.json");

struct Staged(tempfile::TempDir);

impl Staged {
    fn new() -> Self {
        let scratch = crate::test_home();
        for (folder, files) in [
            ("mods", DEFAULT_MODS),
            ("mods", DEFAULT_ADDONS),
            ("frame", FRAME_MODS),
        ] {
            crate::workspace::write_mod_files(&scratch.path().join(folder), files, "").unwrap();
        }
        Self(scratch)
    }

    fn path(&self) -> &std::path::Path {
        self.0.path()
    }

    fn entries(&self) -> Vec<String> {
        let mut entries = Vec::new();
        for folder in ["mods", "frame"] {
            for entry in std::fs::read_dir(self.path().join(folder)).unwrap() {
                let entry = entry.unwrap();
                // The sheet views still use icons from the retired layouts.
                if folder == "mods"
                    && std::fs::read_dir(entry.path()).unwrap().all(|asset| {
                        asset
                            .unwrap()
                            .path()
                            .extension()
                            .is_some_and(|ext| ext == "svg")
                    })
                {
                    continue;
                }
                assert!(
                    entry.path().join("main.js").is_file(),
                    "missing main.js: {:?}",
                    entry.path()
                );
                entries.push(format!("{folder}/{}", entry.file_name().to_str().unwrap()));
            }
        }
        entries.sort();
        entries
    }
    fn wrapper(&self, entry: &str, setup: &str) -> PathBuf {
        let dir = self.path().to_owned();
        std::fs::write(dir.join("main.js"), format!(
            "import Real from './{entry}/main.js'; export default class Scenario extends Real {{ init(props, cx) {{ super.init(props, cx); {setup} }} }}"
        )).unwrap();
        dir
    }
}

#[derive(Default)]
struct HostState {
    listed_machines: Vec<Value>,
    rules_file: Option<String>,
    unexpected: Vec<String>,
    effects: Vec<(String, Vec<Value>)>,
    shared: BTreeMap<String, Value>,
}

fn fixture(populated: bool, props: Value) -> BTreeMap<String, Value> {
    let program = json!({"key":"pi", "name":"Pi", "icon":null, "tint":true, "tile":"#334455", "color":"#aabbcc", "shell":false, "agent":true});
    let mut values = BTreeMap::from([
        ("props".into(), props),
        ("checking".into(), json!(false)),
        ("machines".into(), json!([{ "name": null, "layout": "ready" }])),
        ("spaces".into(), json!([])), ("agents".into(), json!([])), ("terminals".into(), json!([])), ("terminalRows".into(), Value::Null), ("panes".into(), json!([])), ("focused".into(), Value::Null),
        ("layout".into(), serde_json::from_str(crate::workspace::MAIN_JSON).unwrap()),
        ("layoutOptions".into(), json!({})),
        ("layouts".into(), json!(crate::workspace::SHIPPED)),
        ("theme".into(), serde_json::to_value(crate::workspace::settings::theme()).unwrap()),
        ("settings".into(), serde_json::to_value(crate::workspace::settings::Settings::default()).unwrap()),
        ("themes".into(), json!([{"name":crate::workspace::settings::THEME, "light":false, "colors": crate::workspace::settings::theme()}])),
        ("fonts".into(), json!(["Monospace", "Sans"])),
        ("updates".into(), disabled_updates()),
        ("telemetry".into(), Value::Null),
        ("feedbackPreview".into(), json!({"body":null,"available":false})),
        ("window".into(), json!({"platform":"linux","titlebar":"none","buttons":true,"maximized":false,"fullscreen":false,"active":true,"visible":true})),
        ("placement".into(), Value::Null),
        ("home".into(), json!("/fixture")), ("appHome".into(), json!("/fixture/app")),
        ("whistleKeybindings".into(), Value::Null),
        ("whistleInputMode".into(), Value::Null), ("whistlePaneNavigation".into(), Value::Null),
        ("keys".into(), Value::Array(serde_json::from_str::<BTreeMap<String, BTreeMap<String, String>>>(DESKTOP_KEYS).unwrap().into_iter().flat_map(|(section, bindings)| bindings.into_iter().map(move |(keys, action)| json!({"section":section,"keys":keys,"action":action}))).collect())),
        ("commands".into(), crate::commands::listing()),
    ]);
    if populated {
        values.insert("spaces".into(), json!([
            {"id":"s1","index":1,"name":"Local","folder":"/fixture/project","machine":null,"branch":"main","active":true,"status":"working","tabs":[{"id":"tab1","index":1,"name":"Build","active":true,"status":"working","panes":1,"zoomed":false,"settled":false,"settled_at":null,"changed_at":1700000000000i64,"working_since":1700000000000i64}]},
            {"id":"s2","index":2,"name":"Remote","folder":"/remote/project","machine":"remote","branch":null,"active":false,"status":"done","tabs":[{"id":"tab2","index":1,"name":"Done","active":true,"status":"done","panes":1,"zoomed":false,"settled":false,"settled_at":null,"changed_at":null,"working_since":null}]}
        ]));
        values.insert("panes".into(), json!([{"pane":"p1","terminal":"t1","tab":"tab1","title":"Build","cwd":"/fixture/project","branch":"main","status":"working","app":"pi","program":program,"focused":true,"zoomed":false}, {"pane":"p2","terminal":"t2","tab":"tab2","title":"Remote task","cwd":"/remote/project","branch":null,"status":"done","app":"pi","program":program,"focused":false,"zoomed":false}]));
        values.insert("terminals".into(), json!([{"address":"t1","name":"Build","title":"Build","argv":["pi"],"parent":null,"labels":{},"state":"running","status":"working","report":{"app":"pi"},"program":program,"cwd":"/fixture/project"}, {"address":"t2","name":"Remote task","title":"Remote task","argv":["pi"],"parent":null,"labels":{},"state":"running","status":"done","report":{"app":"pi"},"program":program,"cwd":"/remote/project"}]));
        values.insert("agents".into(), json!([{"address":"t1","pane":"p1","space":"s1","space_name":"Local","tab":"tab1","tab_index":1,"tab_name":"Build","status":"working","app":"pi","program":program,"title":"Build","seq":1,"focused":true}, {"address":"t2","pane":"p2","space":"s2","space_name":"Remote","tab":"tab2","tab_index":1,"tab_name":"Done","status":"done","app":"pi","program":program,"title":"Remote task","seq":2,"focused":false}]));
        values.insert(
            "focused".into(),
            json!({"space":"s1","tab":"tab1","pane":"p1","terminal":"t1","agent":"t1","shown":null,"cwd":"/fixture/project"}),
        );
    }
    values
}

fn fixture_module(values: BTreeMap<String, Value>, calls: Rc<RefCell<HostState>>) -> HostModule {
    let mut module = HostModule::new("herdr");
    for (name, value) in values {
        module = module.function(name, move |_| Ok(to_host(&value)));
    }
    let shared = calls.clone();
    module = module.function("shared", move |a| {
        Ok(shared
            .borrow()
            .shared
            .get(a.string(0)?)
            .map(to_host)
            .unwrap_or(HostValue::Null))
    });
    let shared = calls.clone();
    module = module.function("setShared", move |a| {
        shared
            .borrow_mut()
            .shared
            .insert(a.string(0)?.into(), from_host(a.value(1)?));
        Ok(HostValue::Null)
    });
    for name in [
        "run",
        "playSound",
        "setAgentOrder",
        "setWindowTitle",
        "setBadge",
        "systemNotify",
        "withdrawSystemNotification",
        "openOverlay",
        "closeOverlay",
        "notify",
        "presentUpdateNotes",
    ] {
        let calls = calls.clone();
        module = module.function(name, move |a| {
            if name == "run" {
                let command = a.string(0)?;
                let command = crate::commands::find(command)
                    .unwrap_or_else(|| panic!("unknown shipped mod command {command}"));
                let args = a.get(1).map(from_host).unwrap_or(Value::Null);
                crate::commands::validate_args(command, &args).unwrap();
            }
            calls.borrow_mut().effects.push((
                name.into(),
                (0..2).filter_map(|i| a.get(i).map(from_host)).collect(),
            ));
            Ok(if name == "openOverlay" || name == "notify" {
                "fixture-overlay".into()
            } else {
                HostValue::Null
            })
        });
    }
    for name in [
        "feedbackPasteImage",
        "feedbackClearImages",
        "feedbackAttachImages",
    ] {
        module = module.function(name, |_| Ok(HostValue::Null));
    }
    module = module.async_function("feedbackPickImages", |_| {
        Ok(async { Ok(HostValue::Array(vec![])) })
    });
    module = module.async_function("knownAgents", |_| {
        Ok(async { Ok(HostValue::Array(vec![])) })
    });
    module = module.async_function("pickFolder", |_| Ok(async { Ok(HostValue::Null) }));
    module = module.async_function("pickFiles", |_| Ok(async { Ok(HostValue::Null) }));
    module = module.async_function("nextCommand", |_| {
        Ok(std::future::pending::<herdr_shell::HostResult>())
    });
    module = module.async_function("nextControlRequest", |_| {
        Ok(std::future::pending::<herdr_shell::HostResult>())
    });
    module = module.function("answerControlRequest", |_| Ok(HostValue::Null));
    module = module.async_function("nextSystemNotificationClick", |_| {
        Ok(std::future::pending::<herdr_shell::HostResult>())
    });
    module = module.cancellable_async_function("watchFolder", HostValue::Array(vec![]), |_| {
        Ok(std::future::pending::<herdr_shell::HostResult>())
    });
    for name in [
        "exec",
        "hc",
        "readTextFile",
        "writeTextFile",
        "sendFeedback",
    ] {
        let calls = calls.clone();
        module = module.async_function(name, move |a| {
            let first = a.get(0).map(from_host).unwrap_or(Value::Null);
            let reply = match name {
                "readTextFile" if matches!(first.as_str(), Some("/fixture/app/settings.json" | "/fixture/.ssh/config" | "/fixture/app/spaces.json" | "/fixture/.pi/agent/settings.json" | "/fixture/app/whistle.json" | "/fixture/app/keybindings.json" | "/fixture/app/keys.json" | "/fixture/app/keys.error")) => Some(Value::Null),
                "readTextFile" if first == "/fixture/app/data/automations/rules.json" => calls.borrow().rules_file.clone().map(Value::String),
                "readTextFile" if first == "/fixture/app/mods/nix-whistle/mappings.json" => Some(json!(include_str!("../../../../defaults/addons/nix-whistle/mappings.json"))),
                "writeTextFile" if first == "/fixture/app/settings.json" => Some(Value::Null),
                "readTextFile" => first
                    .as_str()
                    .and_then(|p| p.strip_prefix("/fixture/app/layouts/"))
                    .and_then(|p| p.strip_suffix(".json"))
                    .filter(|n| crate::workspace::SHIPPED.contains(n))
                    .map(|_| json!("{}")),
                "hc" if first == json!(["machine", "ls", "--json"]) => {
                    let reply = json!({"machines": calls.borrow().listed_machines});
                    Some(json!({"code":0,"stdout":reply.to_string(),"stderr":""}))
                }
                "hc" if first == json!(["machine", "add", "host", "--json"]) => {
                    Some(json!({"code":1,"stdout":"{\"error\":{\"kind\":\"host_key\",\"message\":\"unknown host key\"}}","stderr":""}))
                }
                "hc" if first == json!(["--json", "network", "status"]) => {
                    Some(json!({"code":0,"stdout":"{\"joined\":false,\"admin\":false}","stderr":""}))
                }
                "exec" if first == "hc" && a.get(1).map(from_host) == Some(json!(["--json", "network", "status"])) => {
                    Some(json!({"code":0,"stdout":"{\"joined\":false,\"admin\":false}","stderr":""}))
                }
                "exec" if first == "hc" && a.get(1).map(from_host) == Some(json!(["--json", "server", "status"])) => {
                    Some(json!({"code":0,"stdout":"{\"core\":{\"name\":\"desktop\"}}","stderr":""}))
                }
                "exec" if first == "wsl.exe" && a.get(1).map(from_host) == Some(json!(["--list", "--quiet"])) => {
                    Some(json!({"code":0,"stdout":"Ubuntu\nDebian\ndocker-desktop\n","stderr":""}))
                }
                "exec"
                    if first == "git"
                        && [
                            json!(["rev-parse", "--show-toplevel"]),
                            json!(["rev-parse", "--path-format=absolute", "--show-toplevel"]),
                            json!(["rev-parse", "--path-format=absolute", "--git-common-dir"]),
                            json!(["status", "--porcelain=v2", "--branch"]),
                            json!(["--no-optional-locks", "-c", "core.fsmonitor=false", "status", "--porcelain=v2", "--branch"]),
                            json!(["--no-optional-locks", "-c", "core.fsmonitor=false", "status", "--porcelain"]),
                            json!(["rev-parse", "--abbrev-ref", "HEAD"]),
                        ]
                        .contains(&a.get(1).map(from_host).unwrap_or(Value::Null)) =>
                {
                    Some(json!({"code":128,"stdout":"","stderr":"fixture: not a git repository"}))
                }
                _ => None,
            };
            let result = if let Some(reply) = reply {
                Ok(to_host(&reply))
            } else {
                let message = format!("unexpected {name}: {first}, {:?}", a.get(1));
                calls.borrow_mut().unexpected.push(message.clone());
                Err(HostError::new(message))
            };
            Ok(std::future::ready(result))
        });
    }
    module.declarations(DECLARATIONS)
}

fn describe(
    cx: &mut TestAppContext,
    staged: &Staged,
    entry: &str,
    populated: bool,
    props: Value,
    setup: Option<&str>,
) -> anyhow::Result<String> {
    describe_with_values(cx, staged, entry, fixture(populated, props), setup)
}

fn describe_with_values(
    cx: &mut TestAppContext,
    staged: &Staged,
    entry: &str,
    values: BTreeMap<String, Value>,
    setup: Option<&str>,
) -> anyhow::Result<String> {
    let calls = Rc::new(RefCell::new(HostState::default()));
    static NEXT_STORE: AtomicU64 = AtomicU64::new(0);
    let policy = Policy::new()
        .with_storage_path(staged.path().join(format!(
            "store-{}.json",
            NEXT_STORE.fetch_add(1, Ordering::Relaxed)
        )))
        .with_capabilities(
            Capabilities::new()
                .storage(true)
                .read_roots([staged.path().to_owned()]),
        )
        .with_host_module(fixture_module(values, calls.clone()))?;
    let runtime = ShellRuntime::new()?;
    let root = setup
        .map(|s| staged.wrapper(entry, s))
        .unwrap_or_else(|| staged.path().join(entry));
    let window = cx.add_window(|_, _| Empty);
    let result = window.update(cx, |_, window, cx| {
        let mut session = DescriptionSession::load(runtime, root, policy, window, cx)?;
        let first = session.describe(window, cx)?;
        let second = session.describe(window, cx)?;
        assert!(
            !first.is_empty() && !second.is_empty(),
            "empty description: {entry}"
        );
        Ok(second)
    })?;
    window.update(cx, |_, window, _| window.remove_window())?;
    // localStorage writes land on the executor: let them finish while the
    // staged folder is still there, or they recreate it after its drop.
    cx.run_until_parked();
    assert!(
        calls.borrow().unexpected.is_empty(),
        "{entry}: {:?}",
        calls.borrow().unexpected
    );
    result
}

fn settled_description(
    cx: &mut TestAppContext,
    root: PathBuf,
    values: BTreeMap<String, Value>,
    host: HostState,
) -> (String, HostState) {
    let calls = Rc::new(RefCell::new(host));
    let policy = Policy::new()
        .with_host_module(fixture_module(values, calls.clone()))
        .unwrap();
    let window = cx.add_window(|_, _| Empty);
    let mut session = window
        .update(cx, |_, window, cx| {
            DescriptionSession::load(ShellRuntime::new().unwrap(), root, policy, window, cx)
                .unwrap()
        })
        .unwrap();
    cx.run_until_parked();
    let tree = window
        .update(cx, |_, window, cx| {
            let tree = session.describe(window, cx).unwrap();
            window.remove_window();
            tree
        })
        .unwrap();
    assert!(
        calls.borrow().unexpected.is_empty(),
        "{:?}",
        calls.borrow().unexpected
    );
    (tree, calls.take())
}

fn props() -> Value {
    json!({
        "overlay": "o1", "pane": "p1", "terminal": "t1", "space": "s1", "tab": "pane",
        "target": {"pane":"p1","terminal":"t1","id":"s1","space":"s1"},
        "title":"Fixture", "value":"Name", "message":"A prefilled message",
        "command":{"name":"space.rename","args":{"id":"s1"}},
        "notification":{"title":"Finished","body":"Build done","action":{"name":"app.help"}}
    })
}
