//! Shipped JS descriptions and native rendering regressions.
use super::*;
use gpui::TestAppContext;
use herdr_shell::{ShellRuntime, plugin::DescriptionSession, policy::Policy};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

#[gpui::test]
fn mod_text_selection_stays_in_its_shell_root(cx: &mut TestAppContext) {
    use gpui::*;
    use gpui_base::{SelectableText, TextSelection, TextView, TextViewState};
    use herdr_shell::ShellRoot;

    struct Column {
        texts: Vec<Entity<TextViewState>>,
        label: &'static str,
    }
    impl Render for Column {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .flex()
                .flex_col()
                .size_full()
                .gap(px(20.))
                .children(
                    self.texts
                        .iter()
                        .map(|text| TextView::new(text).scrollable(false).selectable(true)),
                )
                .child(
                    SelectableText::new("plain", format!("{} plain text", self.label))
                        .document_order(u64::MAX),
                )
        }
    }
    struct Columns {
        roots: Vec<Entity<ShellRoot>>,
    }
    impl Render for Columns {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().flex().size_full().children(
                self.roots
                    .iter()
                    .map(|root| div().w(px(240.)).h_full().child(root.clone())),
            )
        }
    }
    cx.update(herdr_shell::init);
    let mut texts = Vec::new();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let roots = ["LEFT", "CENTER", "RIGHT"]
            .into_iter()
            .map(|label| {
                let blocks = ["first", "middle", "second"]
                    .into_iter()
                    .map(|block| {
                        cx.new(|cx| TextViewState::markdown(&format!("{label} {block} block"), cx))
                    })
                    .collect::<Vec<_>>();
                texts.push(blocks.clone());
                let content = cx
                    .new(|_| Column {
                        texts: blocks,
                        label,
                    })
                    .into();
                cx.new(|cx| ShellRoot::new(content, window, cx))
            })
            .collect();
        Columns { roots }
    });
    cx.run_until_parked();
    let bounds = |column: usize, block: usize, cx: &mut VisualTestContext| {
        texts[column][block].read_with(cx, |text, _| text.bounds())
    };
    let start = bounds(1, 0, cx).origin + point(px(1.), px(10.));
    let inside = bounds(1, 2, cx);
    let neighbor = bounds(2, 2, cx);
    for end in [
        point(inside.right() - px(1.), inside.top() + px(10.)),
        point(neighbor.right() - px(1.), neighbor.top() + px(10.)),
        point(px(900.), px(400.)),
        point(px(-20.), px(400.)),
    ] {
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        let copied = cx.update(|window, cx| TextSelection::selected_text(window, cx));
        assert!(copied.contains("CENTER first block"), "{copied:?}");
        assert!(
            copied.contains("CENTER middle block"),
            "end {end:?}: {copied:?}"
        );
        assert!(
            copied.contains("CENTER second block"),
            "end {end:?}: {copied:?}"
        );
        assert!(
            !copied.contains("LEFT") && !copied.contains("RIGHT"),
            "{copied:?}"
        );
        if end.y == px(400.) {
            assert!(copied.contains("CENTER plain text"), "{copied:?}");
        }
        cx.simulate_mouse_move(neighbor.center(), None, Modifiers::default());
        assert_eq!(
            cx.update(|window, cx| TextSelection::selected_text(window, cx)),
            copied
        );
    }
}

struct Staged(PathBuf);
impl Staged {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = crate::test_tmp().join(format!(
            "herdr-render-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        let staged = Self(path);
        for (folder, files) in [
            ("mods", DEFAULT_MODS),
            ("mods", super::DEFAULT_ADDONS),
            ("frame", FRAME_MODS),
        ] {
            for (name, bytes) in files {
                let path = staged.0.join(folder).join(name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, bytes).unwrap();
            }
        }
        staged
    }
    fn entries(&self) -> Vec<String> {
        let mut entries = Vec::new();
        for folder in ["mods", "frame"] {
            for entry in std::fs::read_dir(self.0.join(folder)).unwrap() {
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
        let dir = self.0.clone();
        std::fs::write(dir.join("main.js"), format!(
            "import Real from './{entry}/main.js'; export default class Scenario extends Real {{ init(props, cx) {{ super.init(props, cx); {setup} }} }}"
        )).unwrap();
        dir
    }
}
impl Drop for Staged {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

#[derive(Default)]
struct Calls {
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
        ("layout".into(), serde_json::from_str(include_str!("../../defaults/layouts/main.json")).unwrap()),
        ("layoutOptions".into(), json!({})),
        ("layouts".into(), json!(crate::window::shipped_layouts())),
        ("theme".into(), serde_json::to_value(&*crate::settings::theme()).unwrap()),
        ("settings".into(), serde_json::to_value(crate::settings::Settings::default()).unwrap()),
        ("themes".into(), json!([{"name":crate::settings::THEME, "light":false, "colors": &*crate::settings::theme()}])),
        ("fonts".into(), json!(["Monospace", "Sans"])),
        ("updates".into(), disabled_updates()),
        ("telemetry".into(), Value::Null),
        ("feedbackPreview".into(), json!({"body":null,"available":false})),
        ("window".into(), json!({"platform":"linux","titlebar":"none","buttons":true,"maximized":false,"fullscreen":false,"active":true,"visible":true})),
        ("placement".into(), Value::Null),
        ("home".into(), json!("/fixture")), ("appHome".into(), json!("/fixture/app")),
        ("whistleKeybindings".into(), Value::Null),
        ("whistleInputMode".into(), Value::Null), ("whistlePaneNavigation".into(), Value::Null),
        ("keys".into(), Value::Array(serde_json::from_str::<BTreeMap<String, BTreeMap<String, String>>>(include_str!("../../defaults/keys.json")).unwrap().into_iter().flat_map(|(section, bindings)| bindings.into_iter().map(move |(keys, action)| json!({"section":section,"keys":keys,"action":action}))).collect())),
        ("commands".into(), Value::Array(crate::commands::COMMANDS.iter().map(|c| json!({"name":c.name,"about":c.about,"args":c.args.iter().map(|a| json!({"name":a.name,"required":a.required})).collect::<Vec<_>>()})).collect())),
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

fn module(values: BTreeMap<String, Value>, calls: Rc<RefCell<Calls>>) -> HostModule {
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
                "readTextFile" if first == "/fixture/app/mods/nix-whistle/mappings.json" => Some(json!(include_str!("../../defaults/addons/nix-whistle/mappings.json"))),
                "writeTextFile" if first == "/fixture/app/settings.json" => Some(Value::Null),
                "readTextFile" => first
                    .as_str()
                    .and_then(|p| p.strip_prefix("/fixture/app/layouts/"))
                    .and_then(|p| p.strip_suffix(".json"))
                    .filter(|n| crate::window::shipped_layouts().contains(n))
                    .map(|_| json!("{}")),
                "hc" if first == json!(["machine", "ls", "--json"]) => {
                    Some(json!({"code":0,"stdout":"{\"machines\":[{\"name\":\"remote\",\"state\":\"online\"}]}","stderr":""}))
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

#[gpui::test]
fn mod_copies_share_code_without_sharing_props_state_or_lifetime(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let root = staged.0.join("cache");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("main.js"),
        r#"
import { View, div } from 'gpui-kit';
import { props, mark, next } from 'copy';
const evaluation = mark();
const row = globalThis.__template(value => div().child(value));
export default class Panel extends View {
  init(_, cx) {
    if (props() === 'bad') throw Error('bad props');
    this.count = 0;
    this.count++;
    this.async = 'waiting';
    cx.spawn(async cx => { await next(); this.async = props(); cx.notify(); });
  }
  render() { return row(props() + ':' + this.count + ':' + evaluation + ':' + this.async); }
}
"#,
    )
    .unwrap();
    let marks = Rc::new(Cell::new(0));
    let policy = |name: &'static str| {
        let marks = marks.clone();
        Policy::new()
            .with_host_module(
                HostModule::new("copy")
                    .function("props", move |_| Ok(name.into()))
                    .function("mark", move |_| {
                        marks.set(marks.get() + 1);
                        Ok((marks.get() as f64).into())
                    })
                    .async_function("next", |_| Ok(std::future::ready(Ok(HostValue::Null)))),
            )
            .unwrap()
    };
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|_, _| Empty);
    let (first, mut second) = window
        .update(cx, |_, window, cx| {
            let mut first =
                DescriptionSession::load(runtime.clone(), &root, policy("A"), window, cx).unwrap();
            let mut second =
                DescriptionSession::load(runtime.clone(), &root, policy("B"), window, cx).unwrap();
            assert!(first.describe(window, cx).unwrap().contains("A:1:1"));
            assert!(second.describe(window, cx).unwrap().contains("B:1:1"));
            assert!(
                DescriptionSession::load(runtime.clone(), &root, policy("bad"), window, cx)
                    .is_err()
            );
            (first, second)
        })
        .unwrap();
    cx.run_until_parked();
    drop(first);
    cx.run_until_parked();
    window
        .update(cx, |_, window, cx| {
            let tree = second.describe(window, cx).unwrap();
            assert!(tree.contains("B:1:1:B"), "{tree}");
        })
        .unwrap();
    drop(second);
    cx.run_until_parked();
    window
        .update(cx, |_, window, cx| {
            let mut reopened =
                DescriptionSession::load(runtime.clone(), &root, policy("C"), window, cx).unwrap();
            assert!(reopened.describe(window, cx).unwrap().contains("C:1:1"));
        })
        .unwrap();
    assert_eq!(
        marks.get(),
        1,
        "reopening and failed init must reuse evaluated code"
    );
    window
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
}

#[gpui::test]
fn mod_code_revisions_share_successes_and_failures_without_poisoning_old_copies(
    cx: &mut TestAppContext,
) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let root = staged.0.join("cache");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("main.js"),
        r#"
import { View, div } from 'gpui-kit';
import { version } from './part.js';
export default class Panel extends View { render() { return div().child('version:' + version); } }
"#,
    )
    .unwrap();
    std::fs::write(
        root.join("part.js"),
        "import { mark } from 'copy'; mark(); export const version = 1;",
    )
    .unwrap();
    let marks = Rc::new(Cell::new(0));
    let policy = || {
        let marks = marks.clone();
        Policy::new()
            .with_host_module(HostModule::new("copy").function("mark", move |_| {
                marks.set(marks.get() + 1);
                Ok(HostValue::Null)
            }))
            .unwrap()
    };
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|_, _| Empty);
    window.update(cx, |_, window, cx| {
        let mut old = DescriptionSession::load(runtime.clone(), &root, policy(), window, cx).unwrap();
        for version in [2, 3] {
            std::fs::write(root.join("part.js"), format!("import {{ mark }} from 'copy'; mark(); export const version = {version};{}", " ".repeat(version))).unwrap();
            for _ in 0..20 {
                let mut new = DescriptionSession::load(runtime.clone(), &root, policy(), window, cx).unwrap();
                assert!(new.describe(window, cx).unwrap().contains(&format!("version:{version}")));
            }
        }
        assert_eq!(marks.get(), 3);
        std::fs::write(root.join("part.js"), "import { mark } from 'copy'; mark(); throw Error('broken save'); export const version = 4;").unwrap();
        for _ in 0..20 {
            assert!(DescriptionSession::load(runtime.clone(), &root, policy(), window, cx).is_err());
        }
        assert_eq!(marks.get(), 4, "a failed revision evaluates once, not on every open");
        assert!(old.describe(window, cx).unwrap().contains("version:1"));
        std::fs::write(root.join("part.js"), "import { mark } from 'copy'; mark(); export const version = 5;").unwrap();
        let mut fixed = DescriptionSession::load(runtime.clone(), &root, policy(), window, cx).unwrap();
        assert!(fixed.describe(window, cx).unwrap().contains("version:5"));
        assert_eq!(marks.get(), 5);
        assert!(DescriptionSession::load(runtime.clone(), &root, Policy::new(), window, cx).is_err(),
            "an ungranted host module must not reuse another policy's linked class");
    }).unwrap();
    window
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
}

#[gpui::test]
fn mod_host_imports_keep_sync_async_and_missing_export_surfaces_distinct(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let root = staged.0.join("cache");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("main.js"),
        r#"
import { View, div } from 'gpui-kit';
import { value } from 'copy';
export default class Panel extends View {
  init() { this.kind = typeof value(); }
  render() { return div().child('kind:' + this.kind); }
}
"#,
    )
    .unwrap();
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|_, _| Empty);
    window
        .update(cx, |_, window, cx| {
            let sync = HostModule::new("copy").function("value", |_| Ok(HostValue::Number(1.0)));
            let mut a = DescriptionSession::load(
                runtime.clone(),
                &root,
                Policy::new().with_host_module(sync).unwrap(),
                window,
                cx,
            )
            .unwrap();
            assert!(a.describe(window, cx).unwrap().contains("kind:number"));
            let asynchronous = HostModule::new("copy")
                .async_function("value", |_| Ok(std::future::ready(Ok(HostValue::Null))));
            let mut b = DescriptionSession::load(
                runtime.clone(),
                &root,
                Policy::new().with_host_module(asynchronous).unwrap(),
                window,
                cx,
            )
            .unwrap();
            assert!(b.describe(window, cx).unwrap().contains("kind:object"));
            let missing = HostModule::new("copy").function("other", |_| Ok(HostValue::Null));
            assert!(
                DescriptionSession::load(
                    runtime.clone(),
                    &root,
                    Policy::new().with_host_module(missing).unwrap(),
                    window,
                    cx
                )
                .is_err()
            );
            assert!(a.describe(window, cx).unwrap().contains("kind:number"));
        })
        .unwrap();
    window
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
}

struct Empty;
impl gpui::Render for Empty {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        gpui::div()
    }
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
    let calls = Rc::new(RefCell::new(Calls::default()));
    static NEXT_STORE: AtomicU64 = AtomicU64::new(0);
    let policy = Policy::new()
        .with_storage_path(staged.0.join(format!(
            "store-{}.json",
            NEXT_STORE.fetch_add(1, Ordering::Relaxed)
        )))
        .with_capabilities(
            Capabilities::new()
                .storage(true)
                .read_roots([staged.0.clone()]),
        )
        .with_host_module(module(values, calls.clone()))?;
    let runtime = ShellRuntime::new_isolated()?;
    let root = setup
        .map(|s| staged.wrapper(entry, s))
        .unwrap_or_else(|| staged.0.join(entry));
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

fn props() -> Value {
    json!({"overlay":"o1","pane":"p1","terminal":"t1","space":"s1","tab":"pane","target":{"pane":"p1","terminal":"t1","id":"s1","space":"s1"},"title":"Fixture","value":"Name","message":"A prefilled message","command":{"name":"space.rename","args":{"id":"s1"}},"notification":{"title":"Finished","body":"Build done","action":{"name":"app.help"}},"action":"new"})
}

#[gpui::test]
fn shipped_initial_descriptions(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let start = Instant::now();
    let staged = Staged::new();
    let entries = staged.entries();
    for removed in [
        "mods/files",
        "mods/changes",
        "frame/palette",
        "frame/feedback",
        "frame/whatsnew",
        "mods/win98",
    ] {
        assert!(
            !entries.iter().any(|entry| entry == removed),
            "retired module {removed} is still shipped"
        );
    }
    let mut count = 0;
    for entry in &entries {
        for populated in [false, true] {
            let mut values = fixture(populated, props());
            if matches!(entry.as_str(), "mods/sheet-side" | "mods/sheet-tabs") {
                values.insert("checking".into(), json!(true));
            }
            describe_with_values(cx, &staged, entry, values, None).unwrap_or_else(|e| {
                panic!(
                    "{entry}/{}: {e:#}",
                    if populated { "populated" } else { "empty" }
                )
            });
            count += 1;
        }
    }
    eprintln!(
        "{count} initial-description cases ({} entries, each twice): {:?}",
        entries.len(),
        start.elapsed()
    );
}

#[gpui::test]
fn scheduled_tasks_and_automations_filter_the_same_rules(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let setup = r#"
        this.rules = [
          {id:"clock",name:"Compare prices",enabled:false,
           trigger:{kind:"days",every:2,start:"2026-01-01",time:"09:00"}},
          {id:"pr",name:"Review changes",enabled:true,
           trigger:{kind:"pr",space:"s1",repo:"example/project",branch:"topic"}}
        ];
    "#;
    for (id, all) in [("tasks", false), ("automations", true)] {
        let mut values = fixture(true, json!({"bare":true,"selectionField":id}));
        values.insert("checking".into(), json!(true));
        let tree =
            describe_with_values(cx, &staged, &format!("mods/{id}"), values, Some(setup)).unwrap();
        for label in [
            "New scheduled task",
            "Compare prices",
            "Every 2 days at 09:00",
            "Paused",
        ] {
            assert!(tree.contains(label), "{id} missing {label}: {tree}");
        }
        for label in ["New PR automation", "Review changes", "Watching"] {
            assert_eq!(tree.contains(label), all, "{id} / {label}: {tree}");
        }
    }
}

#[gpui::test]
fn herdr_sidebar_renders_its_lists_and_menus(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    for (props, expected) in [
        (json!({"part":"spaces"}), "Spaces"),
        (json!({"part":"agents"}), "Agents"),
        (json!({"part":"top"}), "sheet-sidebar-toggle"),
        (json!({"part":"foot"}), "This computer"),
        (json!({"menu":"machines"}), "Manage machines"),
        (json!({"menu":"sort"}), "Grouped by space"),
        (json!({"menu":"space","space":"s1"}), "Close"),
    ] {
        let mut values = fixture(true, props);
        values.insert("checking".into(), json!(true));
        let tree = describe_with_values(cx, &staged, "mods/sheet-side", values, None).unwrap();
        assert!(tree.contains(expected), "{tree}");
    }
}

/// A mod's localStorage write lands on the executor; one that lands after the
/// staged folder's drop recreates it, and the folder outlives the test.
#[gpui::test]
fn a_described_mod_leaves_no_folder_behind(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let path = staged.0.clone();
    describe(
        cx,
        &staged,
        "mods/sheet-side",
        true,
        json!({"part":"agents"}),
        None,
    )
    .unwrap();
    drop(staged);
    cx.run_until_parked();
    assert!(
        !path.exists(),
        "left behind: {:?}",
        std::fs::read_dir(&path).map(|d| d.flatten().map(|e| e.file_name()).collect::<Vec<_>>())
    );
}

#[gpui::test]
fn herdr_tabs_keep_window_controls_and_the_active_tab_in_narrow_windows(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    for platform in ["linux", "windows"] {
        for (width, sidebar, panels) in [
            (640, 268, true),
            (530, 268, false),
            (420, 268, false),
            (420, 44, true),
        ] {
            let mut values = fixture(true, props());
            values.insert("checking".into(), json!(true));
            values.insert(
                "window".into(),
                json!({"platform":platform,"buttons":true,"maximized":true}),
            );
            values.get_mut("settings").unwrap()["zoom"] = json!(1.6);
            values.get_mut("layout").unwrap()["children"][0]["size"]["px"] = json!(sidebar);
            let setup = format!("this.rowWidth = {} * 1.6;", width - sidebar);
            let tree =
                describe_with_values(cx, &staged, "mods/sheet-tabs", values, Some(&setup)).unwrap();
            for visible in [
                "tab-tab1",
                "tab-new",
                "win-min.svg",
                "win-restore.svg",
                "win-close.svg",
            ] {
                assert!(
                    tree.contains(visible),
                    "{platform}, {width}, {sidebar}: {tree}"
                );
            }
            assert!(
                !tree.contains("panel-files") && !tree.contains("panel-changes"),
                "{tree}"
            );
            for icon in ["clock", "automation"] {
                assert_eq!(
                    tree.contains(&format!("mods/workspace-chrome/{icon}.svg")),
                    panels,
                    "{tree}"
                );
            }
            assert_eq!(
                tree.contains("mods/workspace-chrome/prs.svg"),
                panels,
                "{tree}"
            );
        }
    }
}

#[gpui::test]
fn herdr_tabs_clear_the_native_traffic_lights_on_a_rail(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    for (fullscreen, sidebar, inset) in [(false, 44, 32), (false, 268, 11), (true, 44, 11)] {
        let mut values = fixture(true, props());
        values.insert("checking".into(), json!(true));
        values.insert(
            "window".into(),
            json!({"platform":"macos","titlebar":"none","fullscreen":fullscreen,"buttons":false}),
        );
        values.get_mut("layout").unwrap()["children"][0]["size"]["px"] = json!(sidebar);
        let tree = describe_with_values(cx, &staged, "mods/sheet-tabs", values, None).unwrap();
        assert!(
            tree.lines()
                .next()
                .unwrap()
                .contains(&format!(".pl[Number({inset}.0)]")),
            "{tree}"
        );
        assert!(!tree.contains("mods/tabs/win-"), "{tree}");
    }
}

#[gpui::test]
fn windows_tab_buttons_use_matching_vector_icons(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    for platform in ["windows", "linux"] {
        for maximized in [false, true] {
            let mut values = fixture(true, props());
            values.insert(
                "window".into(),
                json!({"platform":platform,"buttons":true,"maximized":maximized}),
            );
            let tree = describe_with_values(cx, &staged, "mods/sheet-tabs", values, None).unwrap();
            for icon in [
                "win-min.svg",
                if maximized {
                    "win-restore.svg"
                } else {
                    "win-max.svg"
                },
                "win-close.svg",
            ] {
                assert!(tree.contains(icon), "missing {icon}: {tree}");
            }
        }
    }
}

struct RootedView(gpui::Entity<herdr_shell::ShellRoot>);
impl gpui::Render for RootedView {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        self.0.clone()
    }
}

#[gpui::test]
fn a_mod_hears_a_pinch_only_over_its_element(cx: &mut TestAppContext) {
    use gpui::{Modifiers, PinchEvent, TouchPhase, VisualTestContext, point, px};

    cx.update(herdr_shell::init);
    let staged = Staged::new();
    std::fs::write(staged.0.join("main.js"), r#"
import { View, div } from "gpui-kit";
import { v_flex } from "gpui-base";
export default class Demo extends View {
  init() { this.log = []; }
  render() {
    return v_flex().w(300).h(200)
      .child(div().w(100).h(50).on_pinch((event, cx) => {
        this.log.push(`${event.delta}:${event.touch_phase}:${event.local_position.x}:${event.modifiers.platform}`);
        cx.notify();
      }))
      .child(div().child(`log=${this.log.join(" ")}`));
  }
}
"#).unwrap();
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window =
        cx.add_window(|window, cx| RootedView(runtime.try_load(&staged.0, window, cx).unwrap()));
    let mut context = VisualTestContext::from_window(window.into(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));
    let view: gpui::Entity<herdr_shell::ScriptView> = window
        .root(&mut context)
        .unwrap()
        .read_with(&context, |root, cx| {
            root.0.read(cx).content().clone().downcast().unwrap()
        });

    let pinch = |x: f32, delta: f32, phase: TouchPhase, platform: bool| PinchEvent {
        position: point(px(x), px(20.)),
        delta,
        modifiers: Modifiers {
            platform,
            ..Modifiers::default()
        },
        phase,
    };
    // A hitbox counts as hovered only once the last input is the pointer.
    context.simulate_mouse_move(point(px(20.), px(20.)), None, Modifiers::default());
    context.simulate_event(pinch(20., 0.5, TouchPhase::Moved, true));
    // Outside the element: GPUI only calls the listener on its hitbox.
    context.simulate_event(pinch(250., 0.25, TouchPhase::Moved, false));
    context.simulate_event(pinch(30., -0.25, TouchPhase::Ended, false));
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = context.update(|_, cx| {
        view.read(cx)
            .snapshot()
            .map(herdr_shell::RenderSnapshot::debug_tree)
            .unwrap_or_default()
    });
    assert!(
        tree.contains("log=0.5:moved:20:true -0.25:ended:30:false"),
        "{tree}"
    );
}

#[gpui::test]
fn a_mod_hears_mouse_back_and_forward_buttons(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton, NavigationDirection, VisualTestContext, point, px};

    cx.update(herdr_shell::init);
    let staged = Staged::new();
    std::fs::write(
        staged.0.join("main.js"),
        r#"
import { View, div } from "gpui-kit";
import { v_flex, h_flex, Popover } from "gpui-base";
export default class Demo extends View {
  init() { this.log = []; }
  render() {
    return v_flex().w(300).h(200)
      .child(
        h_flex()
          .child(
            div().id("target").w(100).h(50)
              .on_mouse_down("back", (event, cx) => {
                this.log.push(`down:${event.button}`);
                cx.notify();
              })
              .on_mouse_up("back", (event, cx) => {
                this.log.push(`up:${event.button}`);
                cx.notify();
              })
              .on_mouse_down("forward", (event, cx) => {
                this.log.push(`down:${event.button}`);
                cx.notify();
              })
              .on_mouse_up("forward", (event, cx) => {
                this.log.push(`up:${event.button}`);
                cx.notify();
              })
              .on_mouse_down_out((event, cx) => {
                this.log.push(`out:${event.button}`);
                cx.notify();
              }),
          )
          .child(
            Popover.new("nav-pop")
              .mouse_button("back")
              .on_open_change((open, cx) => {
                this.log.push(`pop:${open}`);
                cx.notify();
              })
              .trigger(div().id("pop-trigger").w(100).h(50).child("trigger"))
              .content(div().child("pop-opened")),
          ),
      )
      .child(div().child(`log=${this.log.join(" ")}`));
  }
}
"#,
    )
    .unwrap();
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window =
        cx.add_window(|window, cx| RootedView(runtime.try_load(&staged.0, window, cx).unwrap()));
    let mut context = VisualTestContext::from_window(window.into(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));
    let view: gpui::Entity<herdr_shell::ScriptView> = window
        .root(&mut context)
        .unwrap()
        .read_with(&context, |root, cx| {
            root.0.read(cx).content().clone().downcast().unwrap()
        });

    let inside = point(px(20.), px(20.));
    let pop_trigger = point(px(140.), px(20.));
    let outside = point(px(260.), px(20.));
    let back = MouseButton::Navigate(NavigationDirection::Back);
    let forward = MouseButton::Navigate(NavigationDirection::Forward);

    context.simulate_mouse_move(inside, None, Modifiers::default());
    context.simulate_mouse_down(inside, MouseButton::Left, Modifiers::default());
    context.simulate_mouse_up(inside, MouseButton::Left, Modifiers::default());
    context.simulate_mouse_down(inside, back, Modifiers::default());
    context.simulate_mouse_up(inside, back, Modifiers::default());
    context.simulate_mouse_down(inside, forward, Modifiers::default());
    context.simulate_mouse_up(inside, forward, Modifiers::default());
    context.simulate_mouse_down(outside, back, Modifiers::default());
    context.simulate_mouse_up(outside, back, Modifiers::default());
    context.simulate_mouse_down(outside, forward, Modifiers::default());
    context.simulate_mouse_up(outside, forward, Modifiers::default());
    // Left press on a back-button popover trigger must not open it; back press opens it.
    context.simulate_mouse_down(pop_trigger, MouseButton::Left, Modifiers::default());
    context.simulate_mouse_up(pop_trigger, MouseButton::Left, Modifiers::default());
    context.simulate_mouse_down(pop_trigger, back, Modifiers::default());
    context.simulate_mouse_up(pop_trigger, back, Modifiers::default());
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = context.update(|_, cx| {
        view.read(cx)
            .snapshot()
            .map(herdr_shell::RenderSnapshot::debug_tree)
            .unwrap_or_default()
    });
    assert!(
        tree.contains(
            "log=down:back up:back down:forward up:forward out:back out:forward out:left out:back pop:true"
        ),
        "expected back/forward handlers, on_mouse_down_out buttons, and back-button popover: {tree}"
    );
}

#[gpui::test]
fn a_mod_reads_a_text_view_selection_once_it_settles(cx: &mut TestAppContext) {
    use gpui::{
        Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, VisualTestContext, point, px,
    };

    cx.update(herdr_shell::init);
    let staged = Staged::new();
    std::fs::write(staged.0.join("main.js"), r#"
import { View, div } from "gpui-kit";
import { TextView, v_flex } from "gpui-base";
export default class Demo extends View {
  init() { this.log = []; this.word = "**wörld**"; }
  render() {
    const view = (id, text) => div().h(40).child(TextView.markdown(id, text).selectable(true)
      .on_selection_change((s, cx) => {
        this.log.push(s ? `${s.text}:${text.slice(s.range.start, s.range.end)}:${s.position ? "at" : "-"}` : "null");
        if (s && id === "word") this.word = "replacement";
        cx.notify();
      }));
    return v_flex().w(300).h(200)
      .child(view("drag", "😀 héllo **wörld**"))
      .child(view("word", this.word))
      .child(div().child(`log=${this.log.join(" ")}`));
  }
}
"#).unwrap();
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window =
        cx.add_window(|window, cx| RootedView(runtime.try_load(&staged.0, window, cx).unwrap()));
    let mut context = VisualTestContext::from_window(window.into(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));
    let view: gpui::Entity<herdr_shell::ScriptView> = window
        .root(&mut context)
        .unwrap()
        .read_with(&context, |root, cx| {
            root.0.read(cx).content().clone().downcast().unwrap()
        });
    let settle = |context: &mut VisualTestContext| {
        context.run_until_parked();
        context.update(|window, cx| window.draw(cx).clear(cx));
        context.run_until_parked();
    };
    let press = |context: &mut VisualTestContext, x: f32, y: f32, click_count: usize| {
        let position = point(px(x), px(y));
        let modifiers = Modifiers::default();
        context.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count,
            first_mouse: false,
        });
        context.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count,
        });
        settle(context);
    };

    let snapshot = |context: &VisualTestContext| {
        view.read_with(context, |view, _| {
            view.snapshot()
                .map(herdr_shell::RenderSnapshot::debug_tree)
                .unwrap_or_default()
        })
    };

    // A drag reports on release, with offsets into the Markdown it came from.
    context.simulate_mouse_down(
        point(px(1.), px(8.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    context.simulate_mouse_move(
        point(px(290.), px(8.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    settle(&mut context);
    let tree = snapshot(&context);
    assert!(tree.contains("log=\""), "{tree}");
    context.simulate_mouse_up(
        point(px(290.), px(8.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    settle(&mut context);
    let (copy, select_all) = if cfg!(target_os = "macos") {
        ("cmd-c", "cmd-a")
    } else {
        ("ctrl-c", "ctrl-a")
    };
    let copied_text = |context: &mut VisualTestContext| {
        context.simulate_keystrokes(copy);
        context.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap())
    };
    assert_eq!(copied_text(&mut context), "😀 héllo wörld");
    context.simulate_keystrokes(select_all);
    settle(&mut context);
    assert_eq!(copied_text(&mut context), "😀 héllo wörld");
    // Clicking away clears the selection once.
    press(&mut context, 250., 150., 1);
    press(&mut context, 250., 150., 1);
    // The double-click reports a word. The handler replaces that TextView's
    // source, which also clears its selection without a pointer event.
    press(&mut context, 5., 48., 2);
    settle(&mut context);
    let tree = snapshot(&context);
    // The source range ends at the last selected character, before the `**`.
    assert!(
        tree.contains("log=😀 héllo wörld:😀 héllo **wörld:at 😀 héllo wörld:😀 héllo **wörld**:- null wörld:wörld:at null\""),
        "{tree}"
    );
}

#[gpui::test]
fn a_mod_can_show_literal_html_in_a_markdown_text_view(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton, VisualTestContext, point, px};
    use gpui_base::TextSelection;

    cx.update(herdr_shell::init);
    let staged = Staged::new();
    std::fs::write(staged.0.join("main.js"), r#"
import { View, div } from "gpui-kit";
import { TextView, v_flex } from "gpui-base";
export default class Demo extends View {
  init() { this.mode = 0; }
  render() {
    const source = 'hello <b>bold</b> <span title="*a* &amp;">text</span>\n\n<div>\n*b* &amp;\n</div>';
    const text = TextView.markdown("text", source).selectable(true);
    if (this.mode !== 2) text.raw_html(this.mode === 1);
    return v_flex().w(600)
      .child(div().h(40).child("Next").on_click((_, cx) => {
        this.mode = (this.mode + 1) % 3;
        cx.notify();
      }))
      .child(text);
  }
}
"#).unwrap();
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window =
        cx.add_window(|window, cx| RootedView(runtime.try_load(&staged.0, window, cx).unwrap()));
    let mut context = VisualTestContext::from_window(window.into(), cx);
    let click = |context: &mut VisualTestContext, y| {
        let position = point(px(8.), px(y));
        context.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
        context.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
    };
    let select_all = if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    };

    for literal in [true, false, false, true] {
        context.run_until_parked();
        context.update(|window, cx| window.draw(cx).clear(cx));
        click(&mut context, 48.);
        context.simulate_keystrokes(select_all);
        let text = context.update(|window, cx| TextSelection::selected_text(window, cx));
        if literal {
            assert!(
                text.contains(r#"hello <b>bold</b> <span title="*a* &amp;">text</span>"#),
                "{text:?}"
            );
            assert!(text.contains("<div>\n*b* &amp;\n</div>"), "{text:?}");
        } else {
            assert!(text.contains("hello bold text"), "{text:?}");
            assert!(!text.contains("<div>"), "{text:?}");
        }
        click(&mut context, 20.);
    }
}

#[gpui::test]
fn a_mod_highlights_a_markdown_source_range(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton, VisualTestContext, point, px};

    cx.update(herdr_shell::init);
    let staged = Staged::new();
    std::fs::write(
        staged.0.join("main.js"),
        r##"
import { View, div } from "gpui-kit";
import { TextView, v_flex } from "gpui-base";
export default class Demo extends View {
  init() { this.step = 0; }
  render() {
    const match = "**café**";
    const source = `${this.step ? "😀 prefix" : "😀"} ${match} tail`;
    const start = source.indexOf(match);
    const text = TextView.markdown("text", source);
    if (this.step < 2) text.highlight_range(start, start + match.length, "#be3784");
    return v_flex().w(400)
      .child(div().h(40).child(text))
      .child(div().h(40).child("Next").on_click((_, cx) => {
        this.step++;
        cx.notify();
      }));
  }
}
"##,
    )
    .unwrap();
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window =
        cx.add_window(|window, cx| RootedView(runtime.try_load(&staged.0, window, cx).unwrap()));
    let mut context = VisualTestContext::from_window(window.into(), cx);
    let painted = |context: &mut VisualTestContext| {
        context.run_until_parked();
        context.update(|window, cx| {
            window.draw(cx).clear(cx);
            let color: gpui::Background = gpui::rgb(0xbe3784).into();
            window
                .painted_quads()
                .into_iter()
                .filter_map(|quad| (quad.background == color).then_some(quad.bounds))
                .collect::<Vec<_>>()
        })
    };
    let next = |context: &mut VisualTestContext| {
        let pos = point(px(8.), px(55.));
        context.simulate_mouse_down(pos, MouseButton::Left, Modifiers::default());
        context.simulate_mouse_up(pos, MouseButton::Left, Modifiers::default());
    };

    let initial = painted(&mut context);
    let [initial] = initial.as_slice() else {
        panic!("expected a highlight for café: {initial:?}");
    };
    next(&mut context);
    let moved = painted(&mut context);
    let [moved] = moved.as_slice() else {
        panic!("expected the highlight to move with café: {moved:?}");
    };
    assert!(moved.left() > initial.left());
    let width_delta = (moved.size.width - initial.size.width).as_f32().abs();
    assert!(
        width_delta <= 1.0,
        "highlight width changed: {initial:?} → {moved:?}"
    );
    next(&mut context);
    assert!(painted(&mut context).is_empty());
}

#[gpui::test]
fn confirm_dialog_background_follows_the_frame_corners(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let mut p = props();
    p["title"] = json!("Close space?");
    p["command"] = json!({"name": "space.close", "args": {"id": "s1"}});
    let tree = describe(cx, &staged, "mods/confirm", true, p, None).unwrap();
    let root = tree
        .lines()
        .find(|l| l.contains(":id[Str(\"confirm\")]"))
        .unwrap();
    assert!(
        root.contains(".rounded[Number(8.0)]"),
        "the dialog background must follow the frame's corners: {root}"
    );
}

#[gpui::test]
fn check_materializes_retained_elements_in_a_rendered_view(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    for body in [
        "v_flex().h(400).child(v_virtual_list('rows', 0, 28, (i) => 'a', () => { throw new Error('deferred rows ran'); }))",
        "v_flex().h(400).child(v_virtual_list('rows', 1, 28, (i) => 'a', () => { throw new Error('deferred rows ran'); }))",
        "div().w(100).h(50).left(10).transition('left', 200)",
        "div().w(100).h(50).transition('width', 200)",
        "div().w(100).h(50).left(10).spring('left')",
        "div().opacity(0.5).transition('opacity', 200)",
    ] {
        std::fs::write(staged.0.join("main.js"), format!(
            "import {{ View, div }} from 'gpui-kit'; import {{ v_flex, v_virtual_list }} from 'gpui-base'; export default class Demo extends View {{ render() {{ return {body}; }} }}"
        )).unwrap();
        let runtime = ShellRuntime::new_isolated().unwrap();
        let window = cx.add_window(|_, _| Empty);
        let description = window
            .update(cx, |_, window, cx| runtime.check(&staged.0, window, cx))
            .unwrap()
            .unwrap();
        assert!(!description.is_empty(), "{body}");
        gpui::AnyWindowHandle::from(window)
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
    }
}

#[gpui::test]
fn long_space_names_use_the_sidebar_width(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let name = "quarterly infrastructure cost review";
    let mut values = fixture(true, props());
    let spaces = values.get_mut("spaces").unwrap().as_array_mut().unwrap();
    spaces[0]["name"] = json!(name);
    values.insert("checking".into(), json!(true));
    let tree = describe_with_values(cx, &staged, "mods/sheet-side", values, None).unwrap();
    let lines: Vec<&str> = tree.lines().collect();
    let text = lines
        .iter()
        .position(|l| l.contains(&format!("text {name:?}")))
        .unwrap();
    let label = lines[text - 1];
    assert!(
        !label.contains(".max_w"),
        "a wider sidebar must show more of the name: {label}"
    );
    assert!(
        !label.contains(".flex_shrink[Number(0.0)]"),
        "the name must give way when the row is full: {label}"
    );
    assert!(
        label.contains(".min_w[Number(0.0)]") && label.contains(".truncate"),
        "the name must truncate within the available width: {label}"
    );
}

#[gpui::test]
fn rebuilt_machine_offers_connect_only_for_identity_mismatch(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    for (state, why, offered) in [
        (
            "unreachable",
            "a different core answers there (\"new-id\")",
            true,
        ),
        ("unreachable", "connection refused", false),
        ("unreachable", "a different core answers there", false),
        (
            "connected",
            "a different core answers there (\"new-id\")",
            false,
        ),
    ] {
        let setup = format!(
            "this.spaces.machines = [{{name:'cloud', state:{}, why:{}, target:'host'}}]; this.spaces.folded.add('cloud');",
            json!(state),
            json!(why)
        );
        let mut values = fixture(false, props());
        values.insert("checking".into(), json!(true));
        let tree =
            describe_with_values(cx, &staged, "mods/sheet-side", values, Some(&setup)).unwrap();
        assert_eq!(
            tree.contains("machine-connect-cloud"),
            offered,
            "{state}/{why}: {tree}"
        );
        assert_eq!(tree.contains("rebuilt ·"), offered, "{tree}");
        assert_eq!(
            tree.contains("This machine was rebuilt or replaced. Click to connect to the new one."),
            offered,
            "{tree}"
        );
        assert!(
            !tree.contains("machine-reconnect-"),
            "reconnect belongs in the machine row: {tree}"
        );
    }
}

#[gpui::test]
fn machine_logout_warning_tracks_current_remote_state(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    for state in ["false", "true", "null", "undefined"] {
        let setup = format!(
            "this.tab = 'ssh'; this.hosts = []; this.added = [{{name:'cloud', target:'host', keeps_running_after_logout:{state}, logout_linger_user:'-alice'}}];"
        );
        let tree = describe(
            cx,
            &staged,
            "mods/machine-add",
            false,
            props(),
            Some(&setup),
        )
        .unwrap();
        assert_eq!(
            tree.contains("Agents on cloud stop when you disconnect"),
            state == "false",
            "{tree}"
        );
        assert_eq!(
            tree.contains("ma-logout-copy-cloud"),
            state == "false",
            "{tree}"
        );
        if state == "false" {
            assert!(
                tree.contains("sudo loginctl enable-linger -- -alice"),
                "{tree}"
            );
        }
        let setup = format!(
            "this.spaces.machines = [{{name:'cloud', target:'host', state:'connected', keeps_running_after_logout:{state}}}];"
        );
        let mut values = fixture(false, props());
        values.insert("checking".into(), json!(true));
        let tree =
            describe_with_values(cx, &staged, "mods/sheet-side", values, Some(&setup)).unwrap();
        assert_eq!(
            tree.contains("machine-logout-cloud"),
            state == "false",
            "{tree}"
        );
    }
}

#[gpui::test]
fn machine_picker_keeps_long_lists_scrollable(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let tree = describe(
        cx, &staged, "mods/machine-add", false, props(),
        Some("this.tab = 'ssh'; this.hosts = Array.from({length: 30}, (_, i) => ({alias: `host-${i}`, aliases: []}));"),
    ).unwrap();
    let scroll = tree.lines().find(|line| line.contains("ma-hosts")).unwrap();
    assert!(
        scroll.contains("overflow_y_scroll") && !scroll.contains("overflow_y_scrollbar"),
        "{tree}"
    );
    assert!(scroll.contains(".min_h[Number(0.0)]"), "{tree}");
    assert!(tree.contains("ma-row-host-29"), "{tree}");
    assert_eq!(
        tree.matches(".flex_none").count(),
        60,
        "rows must not shrink into the viewport: {tree}"
    );
}

#[gpui::test]
fn machine_add_needing_input_keeps_the_picker_and_shows_instructions(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let calls = Rc::new(RefCell::new(Calls::default()));
    let policy = Policy::new()
        .with_host_module(module(fixture(false, props()), calls.clone()))
        .unwrap();
    let root = staged.wrapper(
        "mods/machine-add",
        "this.typed = 'host'; this.add('host', cx);",
    );
    let window = cx.add_window(|_, _| Empty);
    let mut session = window
        .update(cx, |_, window, cx| {
            DescriptionSession::load(
                ShellRuntime::new_isolated().unwrap(),
                root,
                policy,
                window,
                cx,
            )
            .unwrap()
        })
        .unwrap();
    cx.run_until_parked();
    window
        .update(cx, |_, window, cx| {
            let tree = session.describe(window, cx).unwrap();
            assert!(tree.contains("machine-add"), "{tree}");
            assert!(tree.contains("ma-message-host"), "{tree}");
            assert!(tree.contains("hc machine add host"), "{tree}");
            window.remove_window();
        })
        .unwrap();
    let calls = calls.borrow();
    assert!(calls.unexpected.is_empty(), "{:?}", calls.unexpected);
    assert!(
        !calls
            .effects
            .iter()
            .any(|(name, _)| name == "openOverlay" || name == "closeOverlay"),
        "the picker stays open without a setup dialog"
    );
}

#[gpui::test]
fn settings_only_offer_alerts_and_machines(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    for section in [
        "alerts", "machines", "look", "keyboard", "privacy", "updates",
    ] {
        let mut p = props();
        p["section"] = json!(section);
        let tree = describe(cx, &staged, "frame/settings", true, p, None).unwrap();
        assert!(
            tree.contains("Alerts") && tree.contains("Machines"),
            "{tree}"
        );
        let expected = if section == "machines" {
            "This computer"
        } else {
            "Play sounds"
        };
        assert!(tree.contains(expected), "{tree}");
        for removed in [
            "Look",
            "Updates",
            "Keyboard",
            "Privacy",
            "Theme",
            "Check for updates",
        ] {
            assert!(!tree.contains(&format!("text {removed:?}")), "{tree}");
        }
    }
}

#[gpui::test]
fn animated_images_advance_with_explicit_and_implicit_ids(cx: &mut TestAppContext) {
    use gpui::{
        Styled as _,
        http_client::{AsyncBody, FakeHttpClient, Response},
    };
    use image::{Delay, Frame, Rgba, RgbaImage, codecs::gif::GifEncoder};
    use std::{sync::Arc, time::Duration};

    cx.update(herdr_shell::init);
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        for color in [[255, 0, 0, 255], [0, 255, 0, 255]] {
            encoder
                .encode_frame(Frame::from_parts(
                    RgbaImage::from_pixel(2, 2, Rgba(color)),
                    0,
                    0,
                    Delay::from_numer_denom_ms(20, 1),
                ))
                .unwrap();
        }
    }
    let (ready, waiting) = async_channel::unbounded::<()>();
    let client = FakeHttpClient::create(move |_| {
        let bytes = bytes.clone();
        let waiting = waiting.clone();
        async move {
            waiting.recv().await.unwrap();
            Ok(Response::builder()
                .status(200)
                .body(AsyncBody::from(bytes))
                .unwrap())
        }
    });
    cx.update(|cx| cx.set_http_client(client));
    let staged = Staged::new();
    for explicit in [false, true] {
        let runtime = ShellRuntime::new_isolated().unwrap();
        let url = format!("https://images.example/animation-{explicit}.gif");
        let source = format!(
            "import {{ View, image }} from 'gpui-kit'; export default class Demo extends View {{ render() {{ return image('{url}'){}.size(20); }} }}",
            if explicit { ".id('clip')" } else { "" }
        );
        std::fs::write(staged.0.join("main.js"), source).unwrap();
        let context = cx.add_empty_window();
        let view = context.update(|window, cx| {
            let root = runtime.try_load(&staged.0, window, cx).unwrap();
            root.read(cx).content().clone()
        });
        struct AnimationRoot(gpui::AnyView);
        impl gpui::Render for AnimationRoot {
            fn render(
                &mut self,
                _: &mut gpui::Window,
                _: &mut gpui::Context<Self>,
            ) -> impl gpui::IntoElement {
                self.0
                    .clone()
                    .cached(gpui::StyleRefinement::default().size_full())
            }
        }
        // Load while inactive, then tick frames explicitly so the executor can park.
        context.deactivate_window();
        let root = context
            .update(|window, cx| window.replace_root(cx, |_, _| AnimationRoot(view.clone())));
        context.run_until_parked();
        // A cached subtree must keep its pending load across an unrelated parent draw.
        context.update(|_, cx| root.update(cx, |_, cx| cx.notify()));
        context.run_until_parked();
        ready.try_send(()).unwrap();
        context.run_until_parked();
        let resource = gpui::Resource::Uri(url.into());
        let still: Arc<gpui::RenderImage> = context.update(|_, cx| {
            cx.fetch_asset::<gpui::ImgResourceLoader>(&resource)
                .unwrap()
                .unwrap()
        });
        assert_eq!(still.frame_count(), 1);
        let data = context
            .update(|window, _| {
                window
                    .displayed_images()
                    .into_iter()
                    .find(|image| image.frame_count() == 2)
            })
            .unwrap();
        assert_eq!(
            data.as_bytes(0).unwrap().as_ptr(),
            still.as_bytes(0).unwrap().as_ptr()
        );
        context.update(|window, cx| {
            window.replace_root(cx, |_, _| Empty);
            window.activate_window();
        });
        context.run_until_parked();
        context.update(|window, cx| {
            window.replace_root(cx, |_, _| AnimationRoot(view.clone()));
        });
        let draw = |context: &mut gpui::VisualTestContext| {
            context.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        };
        draw(context);
        assert!(context.update(|window, _| window.is_window_active()));
        assert_eq!(data.frame_count(), 2);
        assert!(context.update(|window, _| window.has_image_frame_atlas_entry(&data, 0)));
        assert!(!context.update(|window, _| window.has_image_frame_atlas_entry(&data, 1)));
        // GPUI's image clock is wall time, not the test executor's clock.
        std::thread::sleep(Duration::from_millis(25));
        draw(context);
        assert!(
            context.update(|window, _| window.has_image_frame_atlas_entry(&data, 1)),
            "the next animation frame must paint (explicit id: {explicit})"
        );
        assert!(context.update(|window, _| window.has_image_frame_atlas_entry(&data, 0)));
        std::thread::sleep(Duration::from_millis(25));
        draw(context);
        assert!(context.update(|window, _| window.has_image_frame_atlas_entry(&data, 0)));
        assert!(context.update(|window, _| window.has_image_frame_atlas_entry(&data, 1)));
        context.update(|window, cx| {
            window.replace_root(cx, |_, _| Empty);
        });
        context.deactivate_window();
    }
}

#[gpui::test]
fn local_state_and_overlay_initial_descriptions(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let start = Instant::now();
    let staged = Staged::new();
    for page in 1..=4 {
        let tree = describe(
            cx,
            &staged,
            "frame/welcome",
            true,
            props(),
            Some(&format!("this.page = {page};")),
        )
        .unwrap();
        let expected = [
            "Herdr runs your terminals in the background",
            "Add your other machines",
            "Utilities",
            "Whistle",
        ][page - 1];
        assert!(tree.contains(expected), "welcome page {page}: {tree}");
    }
    // Reviewed overlay contract table, not extracted from arbitrary JS call sites.
    let scenarios = [
        (
            "mods/menu",
            json!({"tab":"pane","target":{"pane":"p1","terminal":"t1"}}),
        ),
        (
            "mods/menu",
            json!({"tab":"tab","target":{"id":"tab1","space":"s1"}}),
        ),
        ("mods/sheet-side", json!({"menu":"space","space":"s1"})),
        ("mods/prompt", json!({"machines":true})),
        (
            "mods/confirm",
            json!({"title":"Close space?","command":{"name":"space.close","args":{"id":"s1"}}}),
        ),
        (
            "mods/toast",
            json!({"title":"Done","body":"Build complete","level":"success","action":{"name":"app.help"}}),
        ),
        ("mods/peek", json!({"terminal":"t1"})),
        ("mods/peek", json!({"terminal":"missing"})),
        ("mods/worktree", json!({"space":"s1","action":"new"})),
        ("mods/worktree", json!({"space":"s1","action":"remove"})),
    ];
    let entries = staged.entries();
    for (entry, patch) in scenarios {
        assert!(
            entries.iter().any(|e| e == entry),
            "orphan scenario: {entry}"
        );
        let mut p = props();
        p.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        let tree = describe(cx, &staged, entry, true, p, None).unwrap();
        if patch["tab"] == "pane" {
            let at = |label: &str| {
                tree.find(label)
                    .unwrap_or_else(|| panic!("{label} missing: {tree}"))
            };
            assert!(
                at("Rename") < at("Split right"),
                "Rename leads the pane menu: {tree}"
            );
        }
    }
    eprintln!(
        "18 local-state/overlay cases, each twice: {:?}",
        start.elapsed()
    );
}

#[gpui::test]
fn duplicate_element_negative_control(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let dir = staged.0.join("negative");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("main.js"), "import { View, div } from 'gpui-kit'; export default class Bad extends View { render() { const child = div().child('reused'); return div().child(div().child(child)).child(div().child(child)); } }").unwrap();
    let error = describe(cx, &staged, "negative", false, props(), None).unwrap_err();
    assert!(
        format!("{error:#}").contains("already added to a parent"),
        "{error:#}"
    );
}

#[gpui::test]
fn shipped_layouts_and_keys(cx: &mut gpui::TestAppContext) {
    let staged = Staged::new();
    let mods: BTreeSet<_> = staged
        .entries()
        .into_iter()
        .filter_map(|p| p.strip_prefix("mods/").map(str::to_owned))
        .collect();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("defaults/layouts");
    let mut layouts = BTreeSet::new();
    fn references(v: &Value, mods: &BTreeSet<String>) {
        match v {
            Value::Object(o) => {
                if let Some(Value::String(name)) = o.get("mod") {
                    assert!(mods.contains(name), "unknown layout mod {name}");
                }
                for v in o.values() {
                    references(v, mods);
                }
            }
            Value::Array(a) => {
                for v in a {
                    references(v, mods);
                }
            }
            _ => {}
        }
    }
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        serde_json::from_str::<Node>(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        references(&serde_json::from_str::<Value>(&text).unwrap(), &mods);
        layouts.insert(path.file_stem().unwrap().to_str().unwrap().to_owned());
    }
    assert_eq!(
        layouts,
        crate::window::shipped_layouts()
            .into_iter()
            .map(str::to_owned)
            .collect()
    );
    for text in [
        include_str!("../../defaults/keys.json"),
        include_str!("../../defaults/keys.macos.json"),
    ] {
        cx.read(|cx| crate::keys::parse(text, cx)).unwrap();
        let sections: BTreeMap<String, BTreeMap<String, String>> =
            serde_json::from_str(text).unwrap();
        for bindings in sections.values() {
            for action in bindings.values() {
                let name = action.split(':').next().unwrap();
                if let Some(command) = crate::commands::find(name) {
                    let args = match action.split_once(':') {
                        Some((_, value)) => {
                            assert!(
                                !command.args.is_empty(),
                                "unexpected shipped key argument {action}"
                            );
                            crate::commands::shorthand(command, value)
                        }
                        None => Value::Null,
                    };
                    crate::commands::validate_args(command, &args).unwrap();
                    assert!(
                        crate::commands::missing(command, &args).is_none(),
                        "missing shipped key argument {action}"
                    );
                }
                assert!(
                    action == "terminal"
                        || action.starts_with("send:")
                        || crate::commands::COMMANDS.iter().any(|c| c.name == name),
                    "unknown shipped key action {action}"
                );
            }
        }
    }
}

#[gpui::test]
fn picker_scrolls_the_selection_into_view(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let mut values = fixture(true, props());
    let tabs: Vec<Value> = (1..=12)
        .map(|i| json!({"id":format!("tab{i}"),"index":i,"name":format!("Task {i}"),"active":i==1,"status":"done","panes":1,"zoomed":false,"settled":false,"settled_at":null,"changed_at":null,"working_since":null}))
        .collect();
    values.insert("spaces".into(), json!([
        {"id":"s1","index":1,"name":"Local","folder":"/fixture/project","machine":null,"branch":"main","active":true,"status":"working","tabs":tabs}
    ]));
    // Selecting the last row (with the arrows) must scroll it into the visible 320px.
    let tree = describe_with_values(
        cx,
        &staged,
        "mods/picker",
        values,
        Some("this.at = 999; cx.notify();"),
    )
    .unwrap();
    let top = tree
        .lines()
        .find(|l| l.contains("pk-space-here"))
        .unwrap_or_else(|| panic!("selected row missing: {tree}"));
    let px: f64 = top
        .split(".top[Number(")
        .nth(1)
        .unwrap_or_else(|| panic!("selected row must be placed inside the scrolled list: {tree}"))
        .split(")")
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        px <= 320.0 - 32.0,
        "selected row at {px}px is below the visible list: {tree}"
    );
}

#[gpui::test]
fn settings_machines_shows_wsl_distros_on_windows(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let mut p = props();
    p["section"] = json!("machines");
    let mut values = fixture(true, p);
    values.get_mut("window").unwrap()["platform"] = json!("windows");
    let calls = Rc::new(RefCell::new(Calls::default()));
    let policy = Policy::new()
        .with_host_module(module(values, calls.clone()))
        .unwrap();
    let root = staged.wrapper(
        "frame/settings",
        "this.picking = 'wsl'; cx.spawn(async (cx) => { await this.loadMachines(); this.selectWsl('Debian', cx); });",
    );
    let window = cx.add_window(|_, _| Empty);
    let mut session = window
        .update(cx, |_, window, cx| {
            DescriptionSession::load(
                ShellRuntime::new_isolated().unwrap(),
                root,
                policy,
                window,
                cx,
            )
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
    assert!(
        tree.contains("st-wsl-button"),
        "WSL dropdown button must render on This computer: {tree}"
    );
    // The hint only appears once settings.json accepted the choice (save sets person.wsl).
    assert!(
        tree.contains("Restart to switch to Debian"),
        "the chosen distro must be saved and offered a restart: {tree}"
    );

    assert!(
        tree.contains("st-wsl-restart"),
        "the pending choice must offer Restart: {tree}"
    );

    // Opening the dropdown lists Windows, Ubuntu, and Debian (excluding docker-desktop).
    let mut p3 = props();
    p3["section"] = json!("machines");
    let mut values3 = fixture(true, p3);
    values3.get_mut("window").unwrap()["platform"] = json!("windows");
    let calls3 = Rc::new(RefCell::new(Calls::default()));
    let policy3 = Policy::new()
        .with_host_module(module(values3, calls3.clone()))
        .unwrap();
    let root3 = staged.wrapper("frame/settings", "this.picking = 'wsl';");
    let window3 = cx.add_window(|_, _| Empty);
    let mut session3 = window3
        .update(cx, |_, window, cx| {
            DescriptionSession::load(
                ShellRuntime::new_isolated().unwrap(),
                root3,
                policy3,
                window,
                cx,
            )
            .unwrap()
        })
        .unwrap();
    cx.run_until_parked();
    let tree3 = window3
        .update(cx, |_, window, cx| {
            let tree = session3.describe(window, cx).unwrap();
            window.remove_window();
            tree
        })
        .unwrap();
    assert!(
        calls3.borrow().unexpected.is_empty(),
        "{:?}",
        calls3.borrow().unexpected
    );
    assert!(
        tree3.contains("Popup \"st-wsl-popover\"")
            && tree3.contains("@trigger")
            && tree3.contains("@content"),
        "dropdown must open in an anchored Popup attached to its trigger button: {tree3}"
    );
    assert!(
        tree3.contains("st-wsl-list"),
        "dropdown list must render when picking='wsl': {tree3}"
    );
    let list_line = tree3.lines().find(|l| l.contains("st-wsl-list")).unwrap();
    assert!(
        !list_line.contains(".w_full"),
        "dropdown popover must not stretch w_full: {list_line}"
    );
    assert!(
        tree3.contains("st-wsl-windows"),
        "Windows option must render: {tree3}"
    );
    assert!(
        tree3.contains("st-wsl-Ubuntu") && tree3.contains("Ubuntu (WSL)"),
        "Ubuntu (WSL) option must render: {tree3}"
    );
    assert!(
        tree3.contains("st-wsl-Debian") && tree3.contains("Debian (WSL)"),
        "Debian (WSL) option must render: {tree3}"
    );
    assert!(
        !tree3.contains("docker-desktop"),
        "docker-desktop must be filtered out: {tree3}"
    );

    // A saved but not yet applied choice keeps the picker and the active connection visible.
    let mut p4 = props();
    p4["section"] = json!("machines");
    let mut values4 = fixture(true, p4);
    values4.get_mut("window").unwrap()["platform"] = json!("windows");
    let tree4 = describe_with_values(
        cx,
        &staged,
        "frame/settings",
        values4,
        Some("this.wslDistros = ['Ubuntu']; this.person.wsl = 'Ubuntu';"),
    )
    .unwrap();
    assert!(
        tree4.contains("Restart to switch to Ubuntu"),
        "pending distro must be explicit: {tree4}"
    );
    assert!(
        tree4.contains("st-wsl-button") && tree4.contains("Ubuntu (WSL)"),
        "selector must show the saved choice: {tree4}"
    );
    assert!(
        tree4.contains("Connected · Restart to switch to Ubuntu"),
        "active connection must remain visible: {tree4}"
    );
    let mut local_lines = tree4
        .lines()
        .skip_while(|line| !line.contains("st-local-machine"));
    let local_row = local_lines.next().expect("This computer row");
    let indent = local_row.len() - local_row.trim_start().len();
    let local = local_lines
        .take_while(|line| line.len() - line.trim_start().len() > indent)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        local.contains(".w[Number(7.0)] .h[Number(7.0)]"),
        "This computer's status dot must remain visible: {local}"
    );
}

#[gpui::test]
fn settings_wsl_list_error_keeps_selected_or_active_picker(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    for active in [false, true] {
        let mut p = props();
        p["section"] = json!("machines");
        let mut values = fixture(true, p);
        values.get_mut("window").unwrap()["platform"] = json!("windows");
        values.get_mut("settings").unwrap()["wsl"] =
            if active { json!("Ubuntu") } else { Value::Null };
        let setup = format!(
            "this.wslDistros = []; this.person.wsl = {}; this.wslListError = \"Couldn't list WSL distros: unavailable\";",
            if active { "null" } else { "'Ubuntu'" }
        );
        let tree =
            describe_with_values(cx, &staged, "frame/settings", values, Some(&setup)).unwrap();
        assert!(
            tree.contains("Couldn't list WSL distros: unavailable"),
            "list failure must be visible: {tree}"
        );
        assert!(
            tree.contains("st-wsl-button"),
            "selected or active WSL must keep the picker: {tree}"
        );
    }
}

#[gpui::test]
fn settings_wsl_distinguishes_active_and_pending_distros(cx: &mut TestAppContext) {
    cx.update(herdr_shell::init);
    let staged = Staged::new();
    let mut p = props();
    p["section"] = json!("machines");
    let mut values = fixture(true, p);
    values.get_mut("window").unwrap()["platform"] = json!("windows");
    values.get_mut("settings").unwrap()["wsl"] = json!("Ubuntu");
    let tree = describe_with_values(
        cx,
        &staged,
        "frame/settings",
        values,
        Some("this.wslDistros = ['Ubuntu', 'Debian']; this.person.wsl = 'Debian';"),
    )
    .unwrap();
    assert!(
        tree.contains("WSL (Ubuntu)"),
        "active distro remains Ubuntu until restart: {tree}"
    );
    assert!(
        tree.contains("Restart to switch to Debian"),
        "pending distro must be explicit even before core version arrives: {tree}"
    );
    assert!(
        tree.contains("st-wsl-restart"),
        "restart must not depend on the core version check: {tree}"
    );
}
