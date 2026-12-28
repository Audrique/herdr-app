use super::motion::{Animation, Motion};
use super::{Component, SpecArena, SpecId, SpecOp, TextViewFormat};

impl SpecArena {
    /// A stable textual dump, used by snapshot tests. Rendering never needs a
    /// GPU to be verified: the description is plain data.
    pub fn debug_tree(&self, root: SpecId) -> String {
        let mut out = String::new();
        self.write_tree(root, 0, &mut out);
        out
    }

    fn write_tree(&self, id: SpecId, depth: usize, out: &mut String) {
        let Some(node) = self.node(id) else {
            return;
        };
        let component = node.component();
        out.push_str(&"  ".repeat(depth));
        out.push_str(component.name());
        match component {
            Component::Module(spec) => out.push_str(&format!(
                " {}.{} {:?} props={:?}",
                spec.module, spec.component, spec.id, spec.props
            )),
            Component::TextView(spec) => out.push_str(&format!(
                " {} {:?} {:?}",
                match spec.format {
                    TextViewFormat::Html => "html",
                    TextViewFormat::Markdown => "markdown",
                },
                spec.id,
                spec.text,
            )),
            Component::Text(value)
            | Component::Button(value)
            | Component::Link(value, _)
            | Component::Checkbox(value)
            | Component::Switch(value)
            | Component::Svg(value)
            | Component::Image(value)
            | Component::Tabs(value)
            | Component::Tab(value)
            | Component::Progress(value)
            | Component::Radio(value)
            | Component::Toggle(value)
            | Component::RadioGroup(value)
            | Component::ToggleGroup(value)
            | Component::Popover(value)
            | Component::HoverCard(value)
            | Component::Popup(value)
            | Component::Select(value)
            | Component::Combobox(value) => out.push_str(&format!(" {value:?}")),
            Component::DatePicker(value, handle) => out.push_str(&format!(" {value:?} #{handle}")),
            Component::Table(value)
            | Component::TableHeader(value)
            | Component::TableBody(value)
            | Component::TableCaption(value) => out.push_str(&format!(" {value:?}")),
            Component::Resizable(value, _) => out.push_str(&format!(" {value:?}")),
            Component::TableRow(value, index)
            | Component::TableHead(value, index)
            | Component::TableCell(value, index) => out.push_str(&format!(" {value:?} #{index}")),
            Component::Scrollbar(value) => out.push_str(&format!(" {value:?}")),
            Component::Pagination(value) => out.push_str(&format!(" {value:?}")),
            Component::Accordion(value) | Component::AccordionTrigger(value) => {
                out.push_str(&format!(" {value:?}"))
            }
            Component::AvatarImage(path) => out.push_str(&format!(" {path:?}")),
            Component::List(spec) => out.push_str(&format!(
                " {:?} \u{d7}{}",
                &*spec.id,
                spec.layout.item_count()
            )),
            Component::ChildView(spec) => out.push_str(&format!(" #{}", spec.handle())),
            Component::Slider(handle)
            | Component::SliderTrack(handle)
            | Component::SliderIndicator(handle)
            | Component::SliderThumb(handle) => out.push_str(&format!(" #{handle}")),
            Component::Input(handle)
            | Component::Textarea(handle)
            | Component::Editor(handle)
            | Component::NumberInput(handle)
            | Component::OtpInput(handle) => out.push_str(&format!(" #{handle}")),
            _ => {}
        }
        for op in node.ops() {
            match op {
                SpecOp::NullaryStyle(index) => out.push_str(&format!(
                    " .{}",
                    crate::components::style::nullary_name(*index)
                )),
                SpecOp::ParamStyle(param, value) => {
                    out.push_str(&format!(" .{}[{value:?}]", param.name))
                }
                SpecOp::Motion(Animation::Track(track)) => {
                    let property = track.property().channel();
                    let ms = |time: std::time::Duration| time.as_secs_f64() * 1000.0;
                    match track {
                        Motion::Transition {
                            duration,
                            delay,
                            easing,
                            ..
                        } => out.push_str(&format!(
                            " :transition({property}, {}ms, {}ms, {})",
                            ms(*duration),
                            ms(*delay),
                            easing.name()
                        )),
                        Motion::Spring {
                            response,
                            damping,
                            epsilon,
                            ..
                        } => out.push_str(&format!(
                            " :spring({property}, {}ms, {damping}, {epsilon})",
                            ms(*response)
                        )),
                    }
                }
                SpecOp::Motion(Animation::Loop(animation)) => out.push_str(&format!(
                    " :loop({}, {}, {}, {}ms, {})",
                    animation.property.channel(),
                    animation.from,
                    animation.to,
                    animation.period,
                    animation.easing.name()
                )),
                SpecOp::Motion(Animation::Spin(period)) => {
                    out.push_str(&format!(" :spin({period:?})"))
                }
                SpecOp::Motion(Animation::Frames(ms, frames)) => {
                    out.push_str(&format!(" :frames({ms}ms, {frames:?})"))
                }
                SpecOp::Property(name, args) => out.push_str(&format!(" :{name}{args:?}")),
                SpecOp::Path(name, args) => out.push_str(&format!(" :{name}{args:?}")),
                SpecOp::Mouse(name, button, _) => out.push_str(&format!(
                    " :{name}_{}(fn)",
                    crate::components::mouse::name(*button)
                )),
                SpecOp::Dock(action) => out.push_str(&format!(" :{action:?}")),
                SpecOp::Chrome(name, _) => out.push_str(&format!(" :{name}(fn)")),
                SpecOp::Callback(name, _) => out.push_str(&format!(" :{name}(fn)")),
                SpecOp::ActionCallback(id, _) => out.push_str(&format!(" :on_action({id}, fn)")),
                SpecOp::StateStyle(name, node) => {
                    out.push_str(&format!(" :{name}("));
                    match self.node(*node) {
                        Some(state) => {
                            for op in state.ops() {
                                match op {
                                    SpecOp::NullaryStyle(index) => out.push_str(&format!(
                                        ".{}",
                                        crate::components::style::nullary_name(*index)
                                    )),
                                    SpecOp::ParamStyle(param, value) => {
                                        out.push_str(&format!(".{}[{value:?}]", param.name))
                                    }
                                    _ => {}
                                }
                            }
                        }
                        None => out.push('?'),
                    }
                    out.push(')');
                }
                SpecOp::Slot(..) => {}
            }
        }
        out.push('\n');
        for op in node.ops() {
            if let SpecOp::Slot(name, slot) = op {
                out.push_str(&"  ".repeat(depth + 1));
                out.push_str(&format!("@{name}\n"));
                self.write_tree(*slot, depth + 2, out);
            }
        }
        for child in node.children() {
            self.write_tree(*child, depth + 1, out);
        }
    }
}
