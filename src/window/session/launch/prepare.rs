use super::{LaunchTarget, Program, TabSpec, TerminalLaunch};
use crate::layout::{Axis, Content, Node};
use crate::model::Tab;
use crate::window::{AppWindow, home};
use gpui::Window;
use serde_json::Value;

impl AppWindow {
    pub(in crate::window) fn prepare_space(
        &mut self,
        name: &str,
        machine: Option<String>,
        spec: TabSpec<'_>,
        window: &Window,
    ) -> TerminalLaunch {
        let target = LaunchTarget::Space {
            name: name.trim().to_owned(),
            tab_name: spec.name.trim().to_owned(),
        };
        let space = self.model.fresh_id_on("sp", machine.as_deref());
        self.first_pane(target, space, machine, spec, window)
    }

    pub(in crate::window) fn prepare_tab(
        &mut self,
        space: Option<String>,
        spec: TabSpec<'_>,
        window: &Window,
    ) -> Result<TerminalLaunch, String> {
        let space = self.space_for_tab(space)?;
        let machine = self.machine_of(&space);
        let target = LaunchTarget::Tab {
            name: spec.name.trim().to_owned(),
        };
        Ok(self.first_pane(target, space, machine, spec, window))
    }

    fn first_pane(
        &mut self,
        target: LaunchTarget,
        space: String,
        machine: Option<String>,
        spec: TabSpec<'_>,
        window: &Window,
    ) -> TerminalLaunch {
        let on = machine.as_deref();
        let follow = spec.folder.is_none();
        let cwd = spec.folder.unwrap_or_else(|| {
            if matches!(target, LaunchTarget::Tab { .. }) {
                return self.folder_for(&space);
            }
            // Only inherit the focused folder on its own machine.
            self.model
                .focused_pane()
                .and_then(|p| self.model.address_of(&p))
                .filter(|a| a.split_once('/').map(|(m, _)| m) == on)
                .and_then(|a| self.directories.cwds.get(&a).cloned())
                .unwrap_or_else(|| if on.is_some() { String::new() } else { home() })
        });
        let tab = self.model.fresh_id_on("tb", on);
        let pane = self.model.fresh_id_on("p", on);
        let size = self.initial_size(&Tab::new(&tab, "", &pane, "").root, &pane, window);
        TerminalLaunch {
            target,
            program: Program::agent(spec.argv, spec.task, on.is_some()),
            machine,
            space,
            tab,
            pane,
            focus: spec.focus,
            cwd,
            follow,
            size,
        }
    }

    pub(super) fn prepare_split(
        &mut self,
        pane: Option<String>,
        axis: Axis,
        program: Program,
        folder: Option<String>,
        window: &Window,
    ) -> Result<TerminalLaunch, String> {
        let target = pane
            .or_else(|| self.model.focused_pane())
            .ok_or("no pane to split")?;
        let (Some(p), Some(c)) = (self.model.space_of(&target), self.model.tab_of(&target)) else {
            return Err(format!("no pane {target:?}"));
        };
        let (space, ctx, fallback) = (p.id.clone(), c.id.clone(), p.folder.clone());
        let target_addr = self.model.address_of(&target);
        let follow = folder.is_none();
        let cwd = folder.unwrap_or_else(|| {
            target_addr
                .as_ref()
                .and_then(|a| self.directories.cwds.get(a).cloned())
                .unwrap_or(fallback)
        });
        // A split stays on the machine of the pane it splits (else its space's).
        let on = self.split_machine(target_addr.as_deref(), &space);
        let new = self.model.fresh_id_on("p", on.as_deref());
        let mut root = self.model.tab(&ctx).expect("target tab").root.clone();
        root.split(
            &target,
            axis,
            Node::block(
                new.clone(),
                Content::Terminal {
                    terminal: String::new(),
                },
            ),
            "initial-size".into(),
        );
        let size = self
            .model
            .active_tab()
            .filter(|tab| tab.id == ctx)
            .and_then(|_| self.initial_size(&root, &new, window));
        Ok(TerminalLaunch {
            target: LaunchTarget::Split { target, axis },
            machine: on,
            space,
            tab: ctx,
            pane: new,
            focus: true,
            program,
            cwd,
            follow,
            size,
        })
    }

    pub(in crate::window) fn prepare_launch(
        &mut self,
        name: &str,
        args: &Value,
        person: bool,
        window: &Window,
    ) -> Result<Option<TerminalLaunch>, String> {
        let title = Self::text_arg(args, "name").unwrap_or_default();
        let tab_spec = |tab| -> Result<TabSpec<'_>, String> {
            Ok(TabSpec {
                name: tab,
                folder: Self::string_arg(args, "folder"),
                argv: Self::command_argv(args),
                task: Self::text_arg(args, "task"),
                focus: Self::focus_requested(args)
                    .ok_or_else(|| format!("{name} focus is true or false"))?,
            })
        };
        let launch = match name {
            "space.new" => {
                let machine = Self::string_arg(args, "machine").filter(|m| !m.is_empty());
                self.prepare_space(
                    title,
                    machine,
                    tab_spec(Self::text_arg(args, "tab").unwrap_or_default())?,
                    window,
                )
            }
            "tab.new" if Self::text_arg(args, "mod").is_none() => {
                let spec = tab_spec(title)?;
                if person && args.get("space").is_none() && self.model.active_space().is_none() {
                    self.prepare_space("", None, spec, window)
                } else {
                    self.prepare_tab(Self::string_arg(args, "space"), spec, window)?
                }
            }
            "pane.split" if Self::text_arg(args, "mod").is_none() => self.prepare_split(
                Self::string_arg(args, "pane"),
                Self::split_axis(args)?,
                Program::direct(Self::command_argv(args)),
                None,
                window,
            )?,
            "terminal.open" => {
                let folder = Self::string_arg(args, "folder");
                let argv = Self::command_argv(args);
                match Self::text_arg(args, "place").unwrap_or("tab") {
                    "right" => {
                        self.prepare_split(None, Axis::Row, Program::direct(argv), folder, window)?
                    }
                    "down" => self.prepare_split(
                        None,
                        Axis::Column,
                        Program::direct(argv),
                        folder,
                        window,
                    )?,
                    _ => {
                        let title = Self::text_arg(args, "name")
                            .or_else(|| {
                                argv.as_ref()?
                                    .first()
                                    .map(|p| p.rsplit('/').next().unwrap_or(p))
                            })
                            .unwrap_or("shell")
                            .to_owned();
                        self.prepare_tab(
                            None,
                            TabSpec {
                                name: &title,
                                folder,
                                argv,
                                task: None,
                                focus: true,
                            },
                            window,
                        )?
                    }
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(launch))
    }
}
