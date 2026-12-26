use super::*;

impl AppWindow {
    pub(in crate::window) fn dispatch(
        &mut self,
        name: &str,
        a: &Value,
        person: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active_ctx = self.model.active_tab().map(|c| c.id.clone());
        // A popup can still own the keyboard when the previous one closes.
        // Never send its input to the fallback terminal pane.
        if person
            && matches!(
                name,
                "terminal.paste" | "terminal.paste_image" | "terminal.send_key"
            )
            && mods::whistle_owner().is_some()
            && self.whistle_input_yielded(window, cx)
            && !self
                .terms
                .values()
                .any(|t| t.view.read(cx).focus_handle().is_focused(window))
        {
            return;
        }
        let before = self.action_target(name, a);
        match name {
            "app.history" | "app.recently_closed" => {
                return self.show_history(name == "app.recently_closed", window, cx);
            }
            "app.reopen" | "app.forget_closed" => {
                if !person {
                    return self.fail("Use Recently Closed interactively");
                }
                if let Err(e) = self.closed_action(name, a, window, cx) {
                    return self.fail(e);
                }
                return;
            }
            "app.undo" => {
                if !person {
                    return self.fail("Use Recent actions to undo interactively");
                }
                if let Err(e) = self.undo_action(a, window, cx) {
                    return self.fail(e);
                }
            }
            "space.close" => {
                let Some(id) = Self::owned(a, "id").or_else(|| self.model.active.clone()) else {
                    return self.fail("no space to close");
                };
                let Some(p) = self.model.space(&id) else {
                    return self.fail(format!("no space {id:?}"));
                };
                if person && self.layout_name == "main" {
                    if self.ask_close(name, &id, a, window, cx) {
                        return;
                    }
                } else if a.get("confirmed").and_then(Value::as_bool) != Some(true) {
                    if !person {
                        return self.fail("space.close ends its terminals: pass confirmed: true");
                    }
                    let panes: usize = p.tabs.iter().map(|c| c.root.panes().len()).sum();
                    let detail = format!(
                        "{} \u{2014} {} tabs, {} terminals",
                        self.model.space_name(p, &home()),
                        p.tabs.len(),
                        panes
                    );
                    self.confirm(
                        "Close space?",
                        &detail,
                        "space.close",
                        json!({ "id": id, "confirmed": true }),
                        window,
                        cx,
                    );
                    return;
                }
                let closed = self.closed_layout(person, a, name, &id);
                let addrs = self.model.remove_space(&id);
                self.history.push(format!("Closed space · {id}"), None);
                self.close_terminals(addrs, closed, cx);
            }
            "space.rename" => {
                let Some(id) = Self::owned(a, "id").or_else(|| self.model.active.clone()) else {
                    return self.fail("no space to rename");
                };
                let Some(name) = Self::arg(a, "name") else {
                    return self.fail("space.rename needs name (empty: automatic)");
                };
                let Some(p) = self.model.space_mut(&id) else {
                    return self.fail(format!("no space {id:?}"));
                };
                let before = std::mem::replace(&mut p.name, name.trim().to_owned());
                if p.name != before {
                    self.history.push(
                        format!("Rename session · {id} · {}", p.name),
                        Some(history::Undo::RenameSpace {
                            id,
                            machine: p.machine.clone(),
                            before,
                            after: p.name.clone(),
                        }),
                    );
                }
            }
            "space.move" => {
                let (Some(id), Some(i)) =
                    (Self::arg(a, "id"), a.get("index").and_then(Value::as_u64))
                else {
                    return self.fail("space.move needs id and index");
                };
                let before = history::spaces(&self.model);
                if !self.model.move_space(id, i as usize) {
                    return self.fail(format!("no space {id:?}"));
                }
                let after = history::spaces(&self.model);
                if before != after
                    && let Some(index) = before.iter().position(|(space, _)| space == id)
                {
                    self.history.push(
                        format!("Move session · {id}"),
                        Some(history::Undo::MoveSpace {
                            id: id.to_owned(),
                            index: index + 1,
                            after,
                        }),
                    );
                }
            }
            "space.select" => {
                let id = Self::owned(a, "id").or_else(|| {
                    let i = a.get("index").and_then(Value::as_u64)? as usize;
                    self.model
                        .spaces
                        .get(i.checked_sub(1)?)
                        .map(|p| p.id.clone())
                });
                match id.filter(|id| self.model.space(id).is_some()) {
                    Some(id) => self.model.active = Some(id),
                    None => return self.fail("no such space"),
                }
                // A failed lookup must not move the outline off a saved header.
                if person && mods::whistle_owner().is_some() {
                    mods::set_shared("nix-whistle.project".into(), Value::Null);
                }
            }
            "space.next" | "space.prev" => {
                let n = self.model.spaces.len();
                if let Some(i) = self.model.active_index().filter(|_| n > 0) {
                    let j = if name == "space.next" {
                        (i + 1) % n
                    } else {
                        (i + n - 1) % n
                    };
                    self.model.active = Some(self.model.spaces[j].id.clone());
                    if person && mods::whistle_owner().is_some() {
                        mods::set_shared("nix-whistle.project".into(), Value::Null);
                    }
                }
            }
            "tab.new" => {
                let Some(focus) = Self::focus(a) else {
                    return self.fail("tab.new focus is true or false");
                };
                let name = Self::arg(a, "name").unwrap_or_default();
                let Some(m) = Self::owned(a, "mod") else {
                    return;
                };
                let r = self.new_mod_tab(
                    Self::owned(a, "space"),
                    name,
                    m,
                    a.get("props").cloned().unwrap_or(Value::Null),
                    focus,
                );
                self.answer(r);
            }
            "tab.close" => {
                let Some(id) = Self::owned(a, "id").or(active_ctx) else {
                    return self.fail("no tab to close");
                };
                let Some(p) = self.model.space_of(&id).filter(|p| p.tab(&id).is_some()) else {
                    return self.fail(format!("no tab {id:?}"));
                };
                // The last tab takes its space with it: ask like closing the space.
                if p.tabs.len() == 1 {
                    let mut args = json!({ "id": p.id });
                    args["confirmed"] = a.get("confirmed").cloned().unwrap_or(Value::Null);
                    return self.dispatch("space.close", &args, person, window, cx);
                }
                if person && self.layout_name == "main" && self.ask_close(name, &id, a, window, cx)
                {
                    return;
                }
                let closed = self.closed_layout(person, a, name, &id);
                let (addrs, _) = self.model.remove_tab(&id);
                self.close_terminals(addrs, closed, cx);
            }
            "tab.rename" => {
                let Some(id) = Self::owned(a, "id").or(active_ctx) else {
                    return self.fail("no tab to rename");
                };
                let Some(name) = Self::arg(a, "name") else {
                    return self.fail("tab.rename needs name (empty: its number)");
                };
                let Some(c) = self.model.tab_mut(&id) else {
                    return self.fail(format!("no tab {id:?}"));
                };
                c.name = name.trim().to_owned();
            }
            "tab.move" => {
                let Some(id) = Self::owned(a, "id").or(active_ctx) else {
                    return self.fail("no tab");
                };
                let moved = match (
                    a.get("index").and_then(Value::as_u64),
                    a.get("by").and_then(Value::as_i64),
                ) {
                    (Some(i), None) => self.model.move_tab(&id, i as usize),
                    (None, Some(by)) => self.model.shift_tab(&id, by),
                    _ => return self.fail("tab.move needs index or by"),
                };
                if !moved {
                    return self.fail(format!("no tab {id:?}"));
                }
            }
            "pane.rename" => {
                let Some(pane) = Self::owned(a, "pane").or_else(|| self.model.focused_pane())
                else {
                    return self.fail("no pane to rename");
                };
                let Some(name) = Self::arg(a, "name") else {
                    return self.fail("pane.rename needs name (empty: unnamed)");
                };
                let tab = self.model.tab_of(&pane).map(|c| c.id.clone());
                let Some(node) = tab
                    .and_then(|t| self.model.tab_mut(&t))
                    .and_then(|c| c.root.find_mut(&pane))
                    .filter(|n| n.is_pane())
                else {
                    return self.fail(format!("no pane {pane:?}"));
                };
                let name = name.trim();
                node.title = (!name.is_empty()).then(|| name.to_owned());
            }
            "tab.settle" | "tab.unsettle" => {
                let Some(id) = Self::owned(a, "id").or(active_ctx) else {
                    return self.fail("no tab");
                };
                let found = if name == "tab.settle" {
                    self.model.settle(&id, model::now_ms())
                } else {
                    self.model.tab(&id).is_some() && {
                        self.model.unsettle(&id);
                        true
                    }
                };
                if !found {
                    return self.fail(format!("no tab {id:?}"));
                }
            }
            "tab.select" => {
                // By position among the tabs the lists show (settled ones are put away).
                let id = Self::owned(a, "id").or_else(|| {
                    let i = a.get("index").and_then(Value::as_u64)? as usize;
                    self.model
                        .active_space()?
                        .tabs
                        .iter()
                        .filter(|c| c.settled.is_none())
                        .nth(i.checked_sub(1)?)
                        .map(|c| c.id.clone())
                });
                if !id.is_some_and(|id| self.model.select_tab(&id)) {
                    return self.fail("no such tab");
                }
            }
            "tab.next" | "tab.prev" => {
                if let Some(p) = self.model.active_space()
                    && let Some(i) = active_ctx
                        .as_ref()
                        .and_then(|c| p.tabs.iter().position(|x| x.id == *c))
                {
                    let n = p.tabs.len();
                    let step = |k: usize| {
                        if name == "tab.next" {
                            (i + k) % n
                        } else {
                            (i + n * k - k) % n
                        }
                    };
                    if let Some(id) = (1..n)
                        .map(|k| &p.tabs[step(k)])
                        .find(|c| c.settled.is_none())
                        .map(|c| c.id.clone())
                    {
                        self.model.select_tab(&id);
                    }
                }
            }
            "pane.split" => {
                let axis = match Self::split_axis(a) {
                    Ok(axis) => axis,
                    Err(error) => return self.fail(error),
                };
                let Some(name) = Self::owned(a, "mod") else {
                    return;
                };
                let r = self.split_mod(
                    Self::owned(a, "pane"),
                    axis,
                    name,
                    a.get("props").cloned().unwrap_or(Value::Null),
                );
                self.answer(r);
            }
            "pane.close" => {
                let Some(pane) = Self::owned(a, "pane").or_else(|| self.model.focused_pane())
                else {
                    return self.fail("no pane to close");
                };
                let Some(c) = self.model.tab_of(&pane) else {
                    return self.fail(format!("no pane {pane:?}"));
                };
                if !c
                    .root
                    .find(&pane)
                    .is_some_and(|n| n.is_pane() && n.closable())
                {
                    return;
                }
                if c.root.panes().len() == 1 {
                    let id = c.id.clone();
                    return self.dispatch("tab.close", &json!({ "id": id }), person, window, cx);
                }
                if person
                    && self.layout_name == "main"
                    && self.ask_close(name, &pane, a, window, cx)
                {
                    return;
                }
                let closed = self.closed_layout(person, a, name, &pane);
                let addr = self.model.address_of(&pane);
                self.model.remove_pane(&pane);
                self.close_terminals(addr.into_iter().collect(), closed, cx);
            }
            "pane.zoom" => {
                if let Some(pane) = Self::owned(a, "pane").or_else(|| self.model.focused_pane()) {
                    self.model.toggle_zoom(&pane);
                }
            }
            "pane.focus" => {
                if Self::arg(a, "pane").is_none()
                    && let Some(terminal) = Self::arg(a, "terminal")
                    && let Some(block) = self
                        .shown_chrome()
                        .visible_blocks()
                        .into_iter()
                        .find(|n| n.terminal() == Some(terminal))
                {
                    let id = block.id.clone();
                    self.focused_block = None;
                    self.focused_pane = Some(id.clone());
                    self.synced_model_pane = self.model.focused_pane();
                    if !self.overlays.iter().any(|o| o.kind.modal_keys())
                        && let Some(f) = self.pane_focus(&id, cx)
                    {
                        f.focus(window, cx);
                    }
                    self.publish(cx);
                    cx.notify();
                    return;
                }
                let pane = Self::owned(a, "pane")
                    .or_else(|| Self::arg(a, "terminal").and_then(|t| self.model.pane_of(t)));
                let Some(p) = pane.filter(|p| self.model.tab_of(p).is_some()) else {
                    return self.fail("no such pane");
                };
                self.focused_block = None;
                self.model.focus_pane(&p);
                self.focused_pane = None;
                self.agent = self.model.address_of(&p);
                self.swapped.remove(&p);
            }
            "pane.go" => {
                let dir = Self::arg(a, "direction").unwrap_or_default();
                if !matches!(dir, "left" | "right" | "up" | "down") {
                    return self.fail(format!(
                        "{name} direction is left, right, up or down, not {dir:?}"
                    ));
                }
                return self.go(dir, window, cx);
            }
            "pane.resize" => {
                let dir = Self::owned(a, "direction").unwrap_or_default();
                let amount = a.get("px").and_then(Value::as_f64).unwrap_or(40.0) as f32;
                let Some(pane) = Self::owned(a, "pane").or_else(|| self.model.focused_pane())
                else {
                    return self.fail("no pane to resize");
                };
                if let Err(e) = self.resize_pane(&pane, &dir, amount) {
                    return self.fail(e);
                }
                self.save();
            }
            "pane.swap" => {
                let by = match swap_by(a) {
                    Ok(by) => by,
                    Err(e) => return self.fail(e),
                };
                let explicit = Self::arg(a, "pane").is_some();
                let pane = Self::owned(a, "pane").or_else(|| self.model.focused_pane());
                let r = match (by, pane) {
                    (SwapBy::Direction(dir), Some(pane)) => self.swap_pane(&pane, explicit, dir),
                    (SwapBy::Direction(_), None) => Ok(()),
                    (SwapBy::Target(target), Some(pane)) => self.model.swap_panes(&pane, target),
                    (SwapBy::Target(_), None) => Err("no pane to swap".into()),
                };
                if let Err(e) = r {
                    return self.fail(e);
                }
            }
            "terminal.keep" => {
                let r = self.keep_terminal(
                    Self::arg(a, "terminal").unwrap_or_default(),
                    Self::arg(a, "place").unwrap_or("tab"),
                    window,
                    cx,
                );
                self.answer(r);
            }
            "terminal.park" => {
                let r =
                    self.park_terminal(Self::arg(a, "terminal").unwrap_or_default(), window, cx);
                self.answer(r);
            }
            "terminal.right_click" => {
                let to = match Self::arg(a, "to") {
                    Some("program") => "program",
                    Some("menu") => "",
                    other => {
                        return self.fail(format!(
                            "terminal.right_click to is \"program\" or \"menu\", not {other:?}"
                        ));
                    }
                };
                let t = Self::owned(a, "terminal")
                    .or_else(|| self.focused_terminal(window, cx).map(|t| t.address.clone()));
                let Some(t) = t.filter(|t| self.inventory.live.contains_key(t)) else {
                    return self.fail("no such running terminal");
                };
                // Off the UI thread: a terminal on a slow machine answers late.
                let core = self.core.clone();
                let params = json!({ "terminal": t, "labels": { "herdr.right-click": to } });
                cx.background_executor()
                    .spawn(async move {
                        if let Err(e) = core.call("terminal.label", params) {
                            tracing::warn!("right-click label: {e:#}");
                        }
                    })
                    .detach();
            }
            "terminal.pin" => {
                let Some(pinned) = a.get("pinned").and_then(Value::as_bool) else {
                    return self.fail("terminal.pin pinned is true or false");
                };
                let t = Self::arg(a, "terminal").unwrap_or_default().to_owned();
                if !self.inventory.live.contains_key(&t) {
                    return self.fail(format!("no running terminal {t:?}"));
                }
                self.change_agent_label(
                    &t,
                    "herdr.pinned",
                    if pinned { "1" } else { "" },
                    None,
                    window,
                    cx,
                );
            }
            "terminal.kill" => {
                let t = Self::arg(a, "terminal").unwrap_or_default();
                if !self.inventory.live.contains_key(t) {
                    return self.fail(format!("no running terminal {t:?}"));
                }
                let include_placed = match a.get("include_placed") {
                    None | Some(Value::Null) => false,
                    Some(Value::Bool(include)) => *include,
                    _ => return self.fail("terminal.kill include_placed is true or false"),
                };
                // A mod's run() may also be unattended cleanup. Only prompt when
                // the caller explicitly requests review, as the Agents list does.
                let review = match &a["confirmed"] {
                    Value::Null | Value::Bool(true) => None,
                    value @ (Value::Bool(false) | Value::Array(_)) if person => Some(value),
                    _ => {
                        return self
                            .fail("terminal.kill needs confirmed: true or no confirmed argument");
                    }
                };
                self.kill_tree(t, include_placed, review, window, cx);
            }
            "terminal.peek" => {
                let t = Self::arg(a, "terminal").unwrap_or_default();
                if !self.inventory.live.contains_key(t) {
                    return self.fail(format!("no running terminal {t:?}"));
                }
                self.peek_terminal(t, window, cx);
            }
            "terminal.show" => {
                let pane = Self::owned(a, "pane").or_else(|| self.model.focused_pane());
                let target = Self::arg(a, "terminal")
                    .filter(|t| self.inventory.live.contains_key(*t))
                    .map(str::to_owned);
                if let Some(p) = pane {
                    match target {
                        // One with a pane of its own is shown there.
                        Some(t) if let Some(own) = self.model.pane_of(&t) => {
                            self.swapped.remove(&p);
                            self.model.focus_pane(&own);
                        }
                        Some(t) => {
                            self.swapped.insert(p.clone(), t);
                            self.model.focus_pane(&p);
                        }
                        None => {
                            self.swapped.remove(&p);
                        }
                    }
                    self.focused_pane = None;
                }
            }
            "terminal.send_key" => {
                let Some(keys) = Self::arg(a, "keys") else {
                    return self.fail("terminal.send_key keys must be a string");
                };
                let view = match Self::arg(a, "terminal") {
                    Some(address) => self.shown_terminal_view(address, window, cx),
                    None => self
                        .focused_terminal(window, cx)
                        .map(|t| t.view.clone())
                        .ok_or_else(|| "no focused terminal to send a key to".into()),
                };
                if let Err(error) =
                    view.and_then(|view| view.update(cx, |view, cx| view.send_key(keys, cx)))
                {
                    self.fail(error);
                }
                return;
            }
            "terminal.search" => {
                let Some(t) = self.focused_terminal(window, cx) else {
                    return self.fail("no focused terminal to search");
                };
                let outline = self.pane_style().and_then(|frame| {
                    Some((
                        frame.border.as_ref()?.width,
                        frame.selection_outline.clone()?,
                    ))
                });
                t.view.update(cx, |view, cx| {
                    view.open_search(outline, window, cx);
                });
                return;
            }
            "terminal.copy" | "terminal.paste" | "terminal.paste_image" => {
                if let Some(t) = self.focused_terminal(window, cx) {
                    t.view.update(cx, |v, cx| match name {
                        "terminal.paste" => v.paste(cx),
                        "terminal.paste_image" => v.paste_image(cx),
                        // A command, not a key: copy and leave the selection.
                        _ => {
                            let _ = v.copy(cx);
                        }
                    });
                }
                return;
            }
            "terminal.select_all" => {
                let view = match Self::owned(a, "terminal") {
                    Some(address) => self.shown_terminal_view(&address, window, cx),
                    None => self
                        .focused_terminal(window, cx)
                        .map(|t| t.view.clone())
                        .ok_or_else(|| "no focused terminal to select".into()),
                };
                match view {
                    Ok(view) => view.update(cx, |view, cx| view.select_all(cx)),
                    Err(error) => self.fail(error),
                }
                return;
            }
            "terminal.select" | "terminal.adjust_selection" | "terminal.clear_selection" => {
                let view = match Self::owned(a, "terminal") {
                    Some(address) => self.shown_terminal_view(&address, window, cx),
                    None => self
                        .focused_terminal(window, cx)
                        .map(|t| t.view.clone())
                        .ok_or_else(|| "no focused terminal to select".into()),
                };
                let result = view.and_then(|view| {
                    view.update(cx, |view, cx| view.selection_command(name, a, cx))
                });
                if let Err(error) = result {
                    return self.fail(error);
                }
            }
            "terminal.scroll" => {
                if let Err(error) = self.scroll_terminal(a, window, cx) {
                    self.fail(error);
                }
            }
            "agent.rename" => {
                let terminal = Self::arg(a, "terminal").unwrap_or_default();
                let Some(name) = Self::arg(a, "name") else {
                    return self.fail("agent.rename needs name (empty: automatic)");
                };
                if !self.inventory.live.contains_key(terminal) {
                    return self.fail(format!("no running terminal {terminal:?}"));
                }
                self.change_agent_label(
                    terminal,
                    Self::AGENT_NAME_LABEL,
                    name.trim(),
                    None,
                    window,
                    cx,
                );
            }
            "agent.focus" => {
                let t = Self::arg(a, "terminal").unwrap_or_default().to_owned();
                if !self.inventory.live.contains_key(&t) {
                    return self.fail(format!("no running terminal {t:?}"));
                }
                self.focus_agent(&t);
            }
            "agent.next" | "agent.prev" => {
                let order = self.agent_order();
                if order.is_empty() {
                    return;
                }
                let current = self.shown_agent().map(|a| self.root_agent(&a));
                let n = order.len();
                let next = match current.and_then(|c| order.iter().position(|a| *a == c)) {
                    Some(i) if name == "agent.next" => (i + 1) % n,
                    Some(i) => (i + n - 1) % n,
                    None if name == "agent.next" => 0,
                    None => n - 1,
                };
                let addr = order[next].clone();
                self.focus_agent(&addr);
            }
            "agent.select" => {
                let Some(index) = a
                    .get("index")
                    .and_then(Value::as_u64)
                    .and_then(|i| i.checked_sub(1))
                else {
                    return self.fail("agent.select needs an index (1 = first)");
                };
                let Some(addr) = usize::try_from(index)
                    .ok()
                    .and_then(|i| self.agent_order().into_iter().nth(i))
                else {
                    return self.fail("no such agent");
                };
                self.focus_agent(&addr);
            }
            "mod.clone" => {
                let name = Self::arg(a, "name").unwrap_or_default();
                let to = Self::owned(a, "as").unwrap_or_else(|| format!("{name}-copy"));
                if let Err(e) = crate::workspace::clone_mod(name, &to) {
                    return self.fail(format!("cannot clone mod: {e}"));
                }
                self.sync_folders(window, cx);
            }
            "layout.set" if self.layout_name == crate::workspace::MAIN => {
                let n = match serde_json::from_value::<Node>(
                    a.get("layout").cloned().unwrap_or_default(),
                ) {
                    Ok(n) => n,
                    Err(e) => return self.fail(format!("layout: {e}")),
                };
                if layout_sync::without_clicks(&self.chrome, &n) != self.chrome {
                    return self.fail("Only click state can be changed on the main layout");
                }
                let state = layout_sync::State::between(&self.file_chrome, &n);
                self.reset_divider_interaction();
                *self.chrome_mut() = self.file_chrome.clone();
                state.apply(self.chrome_mut());
                self.apply_look(window, cx);
            }
            // A deliberate edit: the file becomes this tree, clicks start over.
            "layout.set" => {
                match serde_json::from_value::<Node>(a.get("layout").cloned().unwrap_or_default()) {
                    Ok(mut n) => {
                        fill_ids(&mut n, &mut self.model);
                        let text = layout_sync::text_of(&n);
                        if !write_atomic(&layout_path(&self.layout_name), &text) {
                            return self
                                .fail(format!("cannot write layouts/{}.json", self.layout_name));
                        }
                        if text != self.written_layout {
                            self.links.failed_enrollments.clear();
                        }
                        self.written_layout = text;
                        self.layout_file_ok = true;
                        self.reset_divider_interaction();
                        self.report_skipped_layout_options(&n);
                        self.file_chrome = n.clone();
                        *self.chrome_mut() = n;
                        self.write_state(&layout_sync::State::default());
                        self.apply_look(window, cx);
                    }
                    Err(e) => return self.fail(format!("layout: {e}")),
                }
            }
            "layout.toggle" | "layout.show" | "layout.hide" => {
                let id = Self::arg(a, "id").unwrap_or_default();
                if let Some(mod_name) = self
                    .option_projection
                    .as_ref()
                    .and_then(|p| p.missing_mod(id))
                {
                    return self.fail(format!("{id:?} needs the mod {mod_name}"));
                }
                if self.option_binds(id, "hidden") {
                    return self.fail(format!(
                        "{id:?} visibility is controlled by a layout option in settings.json"
                    ));
                }
                let Some(n) = self.chrome_mut().find_mut(id) else {
                    return self.fail(format!("no node {id:?} in the shown layout"));
                };
                n.hidden = match name {
                    "layout.toggle" => !n.hidden,
                    "layout.show" => false,
                    _ => true,
                };
            }
            "layout.resize" => {
                let id = Self::arg(a, "id").unwrap_or_default();
                if self.option_binds(id, "size") {
                    return self.fail(format!(
                        "{id:?} size is controlled by a layout option in settings.json"
                    ));
                }
                let Some(n) = self.find_node_mut(id) else {
                    return self.fail(format!("no node {id:?}"));
                };
                if let Some(px) = a.get("px").and_then(Value::as_f64) {
                    n.size = Some(Span::Px { px: px as f32 });
                } else if let Some(w) = a.get("weight").and_then(Value::as_f64) {
                    n.size = Some(Span::Weight { weight: w as f32 });
                }
            }
            "layout.reset" => {
                let name = Self::owned(a, "name").unwrap_or_else(|| self.layout_name.clone());
                if name != crate::workspace::MAIN {
                    return self.fail(format!("{name:?} isn't a layout Herdr ships"));
                }
                if let Err(e) = herdr_storage::move_aside(&layout_path(&name), "old")
                    && e.kind() != std::io::ErrorKind::NotFound
                {
                    return self.fail(format!("cannot set layouts/{name}.json aside: {e}"));
                }
                if !write_atomic(&layout_path(&name), crate::workspace::MAIN_JSON) {
                    return self.fail(format!("cannot write layouts/{name}.json"));
                }
                let _ = std::fs::remove_file(state_path(&name));
                if name == self.layout_name {
                    self.load_layout(&name);
                    self.apply_look(window, cx);
                }
            }
            "layout.select" => {
                let (s, ch) = (
                    Self::arg(a, "stack").unwrap_or_default(),
                    Self::arg(a, "child").unwrap_or_default(),
                );
                if !self.chrome_mut().select(s, ch) {
                    return self.fail(format!("no stack {s:?} with a child {ch:?}"));
                }
            }
            "mod.open" => {
                let name = Self::arg(a, "name").unwrap_or_default();
                let Some(f) = self.view_mod(name) else {
                    return self.fail(format!("no mod folder {name:?}"));
                };
                let mut spec = mod_overlay(&f.dir);
                spec["mod"] = json!(name);
                // One popup per mod: running mod.open again toggles it, like app.settings.
                let id = format!("mod-{name}");
                if self.overlays.iter().any(|o| o.id == id) {
                    self.close_overlay(&id, window, cx);
                } else {
                    self.open_overlay(id, spec, window, cx);
                }
            }
            "overlay.close" => {
                let id = Self::owned(a, "id").or_else(|| {
                    self.overlays
                        .iter()
                        .rev()
                        .find(|o| o.kind.modal_keys())
                        .map(|o| o.id.clone())
                });
                if let Some(id) = id {
                    self.close_overlay(&id, window, cx);
                }
                return;
            }
            "app.welcome" => {
                self.open_welcome(window, cx);
                return;
            }
            "app.settings" => {
                let section = Self::owned(a, "section");
                if self.overlays.iter().any(|o| o.id == "settings") {
                    self.raise_window("settings", cx);
                    if let Some(copy) = self.copies.get("overlay:settings") {
                        let command = section
                            .map_or_else(|| "focus".into(), |section| format!("section:{section}"));
                        mods::send_command_to(copy.id, &command);
                    }
                } else {
                    let width = (f32::from(window.viewport_size().width) / settings::zoom() - 24.0)
                        .clamp(1.0, 920.0);
                    let spec = json!({ "mod": "frame-settings", "kind": "window", "key": "settings", "frame": true,
                    "width": width, "props": { "section": section } });
                    self.open_overlay("settings".into(), spec, window, cx);
                }
                return;
            }
            "app.test_notification" => {
                cx.show_system_notification(crate::platform::notifications::test_notification())
            }
            "app.help" => {
                if self.overlays.iter().any(|o| o.id == "help") {
                    self.close_overlay("help", window, cx);
                } else {
                    let spec =
                        json!({ "mod": "help", "kind": "dialog", "width": 640, "height": 520 });
                    self.open_overlay("help".into(), spec, window, cx);
                }
                return;
            }
            "app.reset" => self.reset(window, cx),
            "app.quit" => cx.quit(),
            "app.restart" => {
                if !crate::platform::spawn::relaunch() {
                    return self.fail("cannot restart Herdr. Close and reopen it to switch.");
                }
                self.drain_documents(window, cx);
                cx.quit();
            }
            "window.close" | "window.minimize" | "window.maximize" => {
                return self.window_command(name, window, cx);
            }
            // Hiding apps is macOS's (bound natively there).
            "app.hide" | "app.hide_others" | "app.show_all" => return,
            other => {
                tracing::warn!("command {other:?} is listed but not handled");
                return;
            }
        }
        if let Some((old, target)) = before {
            self.history.record(
                name,
                old,
                &self.model,
                target.as_deref(),
                &self.inventory.live,
            );
        } else if matches!(name, "tab.new" | "space.new")
            && let Some(space) = self.reply.as_ref().and_then(|v| v["space"].as_str())
        {
            self.history
                .push(format!("New session · {space} · processes started"), None);
        }
        self.sync(window, cx);
    }
}
