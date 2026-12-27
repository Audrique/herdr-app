use super::{
    Destination, LaunchSequence, LaunchTarget, Prepared, Program, TabSpec, TerminalLaunch,
};
use crate::layout::Axis;
use crate::model::Tab;
use crate::window::{AppWindow, home};
use gpui::Window;
use serde_json::Value;

impl AppWindow {
    pub(super) fn prepare_space(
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
        let space = crate::model::fresh_id("sp", machine.as_deref());
        self.first_pane(target, space, machine, spec, window)
    }

    pub(super) fn prepare_tab(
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
        let tab = crate::model::fresh_id("tb", on);
        let pane = crate::model::fresh_id("p", on);
        let size = self.initial_size(&Tab::new(&tab, "", &pane, "").root, &pane, window);
        TerminalLaunch {
            program: Program::agent(spec.argv, spec.task, on.is_some()),
            destination: Destination {
                target,
                machine,
                space,
                tab,
                pane,
                focus: spec.focus,
                size,
            },
            cwd,
            follow,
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
        let Some((owner, tab, node)) = self.model.pane_location(&target) else {
            return Err(format!("no pane {target:?}"));
        };
        let follow = folder.is_none();
        let cwd = folder.unwrap_or_else(|| {
            node.terminal()
                .and_then(|a| self.directories.cwds.get(a))
                .unwrap_or(&owner.folder)
                .clone()
        });
        let on = self.split_machine(node.terminal(), &owner.id);
        let new = crate::model::fresh_id("p", on.as_deref());
        let size = self
            .model
            .active_tab()
            .filter(|t| t.id == tab.id)
            .and_then(|active| {
                let mut root = active.root.clone();
                root.split(
                    &target,
                    axis,
                    crate::model::pane(&new, ""),
                    "initial-size".into(),
                );
                self.initial_size(&root, &new, window)
            });
        Ok(TerminalLaunch {
            destination: Destination {
                target: LaunchTarget::Split { target, axis },
                machine: on,
                space: owner.id.clone(),
                tab: tab.id.clone(),
                pane: new,
                focus: true,
                size,
            },
            program,
            cwd,
            follow,
        })
    }

    pub(in crate::window) fn prepare_launch(
        &mut self,
        name: &str,
        args: &Value,
        person: bool,
        window: &Window,
    ) -> Result<Option<Prepared>, String> {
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
        let mut launch = match name {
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
        self.require_document(launch.destination.machine.as_deref())?;
        let sequence = if name == "space.new" {
            LaunchSequence::prepare(args, &mut launch)?
        } else {
            None
        };
        Ok(Some(Prepared { launch, sequence }))
    }
}
