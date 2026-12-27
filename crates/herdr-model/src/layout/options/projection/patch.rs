use super::Node;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Patch {
    pub(super) id: String,
    fields: Vec<Field>,
}

impl Patch {
    pub(super) fn read(id: &str, raw: &Value) -> Result<Self, String> {
        let mut fields = Vec::new();
        read_fields(raw, &mut Vec::new(), &mut fields)?;
        Ok(Self {
            id: id.into(),
            fields,
        })
    }

    pub(super) fn binds(&self, field: &str) -> bool {
        self.fields.iter().any(|(path, _)| path[0] == field)
    }

    pub(super) fn hidden(&self) -> Option<bool> {
        self.fields
            .iter()
            .find(|(path, _)| path[0] == "hidden")
            .and_then(|(_, value)| value.as_bool())
    }
    pub(super) fn edit(&self, target: &mut Node) -> Result<(), String> {
        let children = target.children_mut().map(std::mem::take);
        let options = target.options.take();
        let edited = (|| {
            let mut json = serde_json::to_value(&*target).map_err(|error| error.to_string())?;
            for (path, value) in &self.fields {
                if path.len() > 1 && json.pointer("/content/pane").is_none() {
                    return Err(
                        "content.pane requires an existing pane style on a tab block".into(),
                    );
                }
                if path.len() == 4 && json.pointer("/content/pane/header").is_none() {
                    return Err("content.pane.header requires an existing pane header".into());
                }
                put(&mut json, path, value.clone());
            }
            serde_json::from_value::<Node>(json).map_err(|error| error.to_string())
        })();
        let result = edited.map(|node| *target = node);
        if let (Some(children), Some(slot)) = (children, target.children_mut()) {
            *slot = children;
        }
        target.options = options;
        result
    }

    pub(super) fn apply(&self, root: &mut Node) {
        if let Some(target) = root.find_mut(&self.id) {
            let result = self.edit(target);
            debug_assert!(result.is_ok(), "{result:?}");
        }
    }
}

fn put(value: &mut Value, path: &[String], replacement: Value) {
    let (key, parents) = path.split_last().unwrap();
    let mut parent = value;
    for segment in parents {
        parent = parent
            .get_mut(segment)
            .expect("patch parents were validated");
    }
    if replacement.is_null() {
        if let Some(object) = parent.as_object_mut() {
            object.remove(key);
        }
    } else {
        parent[key] = replacement;
    }
}

type Field = (Vec<String>, Value);

fn read_fields(raw: &Value, path: &mut Vec<String>, fields: &mut Vec<Field>) -> Result<(), String> {
    let object = raw.as_object().ok_or_else(|| {
        if path.is_empty() {
            "node fields must be an object".into()
        } else {
            format!("{} must be an object", path.join("."))
        }
    })?;
    for (name, value) in object {
        let parents: Vec<&str> = path.iter().map(String::as_str).collect();
        let branch = matches!(
            (parents.as_slice(), name.as_str()),
            ([], "content") | (["content"], "pane") | (["content", "pane"], "header")
        );
        let allowed = matches!(
            (parents.as_slice(), name.as_str()),
            (
                [],
                "hidden"
                    | "size"
                    | "min"
                    | "max"
                    | "background"
                    | "border"
                    | "radius"
                    | "corners"
                    | "shadow"
                    | "padding"
                    | "focus"
                    | "gap"
                    | "divider"
                    | "font"
                    | "font_size"
                    | "font_weight"
                    | "font_weight_bold"
                    | "terminal_line_height"
                    | "terminal_cell_width"
                    | "terminal_scroll_speed"
                    | "ui_font"
                    | "terminal_padding"
                    | "terminal_opacity",
            ) | (
                ["content", "pane"],
                "gap"
                    | "background"
                    | "shadow"
                    | "border"
                    | "focus"
                    | "focus_lone"
                    | "veil"
                    | "radius"
                    | "corners"
                    | "lone",
            ) | (
                ["content", "pane", "header"],
                "height" | "position" | "reveal" | "program_background",
            )
        );
        path.push(name.clone());
        if branch {
            if value.as_object().is_none_or(|object| object.is_empty()) {
                return Err(format!("{} must contain fields", path.join(".")));
            }
            read_fields(value, path, fields)?;
        } else if allowed {
            if value.is_null() && matches!(name.as_str(), "hidden" | "lone" | "program_background")
            {
                return Err(format!("{} must be a boolean", path.join(".")));
            }
            validate_literal(path, value)
                .map_err(|error| format!("{}: {error}", path.join(".")))?;
            fields.push((path.clone(), value.clone()));
        } else {
            return Err(format!("field {} cannot be set", path.join(".")));
        }
        path.pop();
    }
    Ok(())
}

fn validate_literal(path: &[String], value: &Value) -> Result<(), &'static str> {
    let field = path.last().unwrap().as_str();
    let number_in = |value: &Value, min: f64, max: f64| {
        value
            .as_f64()
            .is_some_and(|number| (min..=max).contains(&number))
    };
    let nonnegative = |value: &Value| number_in(value, 0.0, f64::from(f32::MAX));
    if value.is_null() {
        return Ok(());
    }
    let valid = match field {
        "min" | "max" | "radius" | "gap" | "height" => nonnegative(value),
        "terminal_line_height" | "terminal_cell_width" | "terminal_scroll_speed" => {
            number_in(value, -f64::from(f32::MAX), f64::from(f32::MAX))
        }
        "font_size" => number_in(value, 6.0, 72.0),
        "font_weight" | "font_weight_bold" => number_in(value, 100.0, 900.0),
        "terminal_opacity" | "veil" => number_in(value, 0.0, 1.0),
        "padding" | "terminal_padding" => value.as_array().map_or_else(
            || nonnegative(value),
            |values| values.iter().all(nonnegative),
        ),
        _ => true,
    };
    if !valid {
        return Err("number is outside the allowed range");
    }
    let Some(object) = value.as_object() else {
        return Ok(());
    };
    if let Some(px) = object.get("px")
        && !nonnegative(px)
    {
        return Err("px must be finite and nonnegative");
    }
    if let Some(weight) = object.get("weight")
        && !weight
            .as_f64()
            .is_some_and(|weight| (weight as f32).is_finite() && (weight as f32) > 0.0)
    {
        return Err("weight must be finite and positive");
    }
    if let Some(angle) = object.get("angle")
        && !number_in(angle, -f64::from(f32::MAX), f64::from(f32::MAX))
    {
        return Err("angle must be finite");
    }
    if let Some(width) = object.get("width")
        && !nonnegative(width)
    {
        return Err("width must be finite and nonnegative");
    }
    if field == "corners"
        && !object
            .get("radii")
            .and_then(Value::as_array)
            .is_some_and(|radii| radii.len() == 4 && radii.iter().all(nonnegative))
    {
        return Err("corner radii must be four finite nonnegative numbers");
    }
    let allowed: &[&str] = match field {
        "size" if object.len() == 1 => &["px", "weight"],
        "background" if object.contains_key("gradient") => &["gradient", "angle"],
        "background" if object.contains_key("image") => &["image", "fit"],
        "border" => &["width", "color"],
        "focus" if path.len() == 1 => {
            if let Some(border) = object.get("border") {
                validate_literal(&["border".into()], border)?;
            }
            &["border", "background"]
        }
        "focus" => &["width", "color"],
        "corners" => &["radii", "outside"],
        "divider" => &["width", "color", "hover", "active"],
        _ => return Err("invalid object"),
    };
    if object.keys().all(|key| allowed.contains(&key.as_str())) {
        Ok(())
    } else {
        Err("unknown field or incompatible fields")
    }
}
