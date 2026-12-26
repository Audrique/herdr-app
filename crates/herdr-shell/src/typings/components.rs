use crate::{FrozenComponentRegistry, components::registry::REGISTERED_COMMON_BEHAVIORS};

pub(super) fn append(out: &mut String, components: &FrozenComponentRegistry) {
    for state in components.states() {
        push_jsdoc(out, state.documentation(), None, "  ");
        out.push_str("  export interface ");
        out.push_str(state.kind());
        out.push_str(" { readonly __gpuiComponentState: unique symbol");
        for method in state.methods() {
            out.push_str(";\n    ");
            out.push_str(method.name());
            out.push_str(method.signature());
        }
        out.push_str(" }\n");
        push_jsdoc(out, state.documentation(), None, "  ");
        out.push_str("  export function ");
        out.push_str(state.export());
        out.push('(');
        push_arguments(out, state.arguments());
        out.push_str("): ");
        out.push_str(state.kind());
        out.push_str(";\n");
    }
    for descriptor in components.descriptors() {
        push_jsdoc(out, descriptor.documentation(), None, "  ");
        out.push_str("  export type ");
        out.push_str(descriptor.name());
        out.push_str("Element = ");
        // Registered methods replace native signatures. The remaining gated methods must be uncallable.
        let declared = descriptor
            .methods()
            .iter()
            .map(|method| method.name())
            .collect::<Vec<_>>();
        let withheld = REGISTERED_COMMON_BEHAVIORS
            .iter()
            .copied()
            // These native behaviors are not dispatched for registered
            // components unless supplied by their own descriptor.
            .chain(["role", "transition"])
            .filter(|behavior| !declared.contains(behavior))
            .collect::<Vec<_>>();
        let removed = declared
            .iter()
            .copied()
            .chain(withheld.iter().copied())
            .collect::<Vec<_>>();
        if removed.is_empty() {
            out.push_str("NativeElement & {\n");
        } else {
            out.push_str("Omit<NativeElement, ");
            for (index, name) in removed.iter().enumerate() {
                if index != 0 {
                    out.push_str(" | ");
                }
                out.push('"');
                out.push_str(name);
                out.push('"');
            }
            out.push_str("> & {\n");
        }
        for method in descriptor.methods() {
            push_jsdoc(out, method.documentation(), None, "    ");
            out.push_str("    ");
            out.push_str(method.name());
            out.push('(');
            push_arguments(out, method.arguments());
            out.push_str("): ");
            out.push_str(descriptor.name());
            out.push_str("Element;\n");
        }
        // Keep unavailable behaviors visible with their explanation while a
        // `never` parameter refuses every call, including after fluent methods.
        for behavior in &withheld {
            out.push_str("    /**\n     * Not available on this component: `");
            out.push_str(descriptor.name());
            out.push_str("` does not declare `");
            out.push_str(behavior);
            out.push_str("`, and the runtime refuses it.\n     */\n    ");
            out.push_str(behavior);
            out.push_str("(unavailable: never): never;\n");
        }
        out.push_str("  }\n");
        for constructor in descriptor.constructors() {
            push_jsdoc(
                out,
                descriptor.documentation(),
                constructor
                    .deprecation()
                    .as_ref()
                    .map(|entry| entry.message()),
                "  ",
            );
            out.push_str("  export const ");
            out.push_str(constructor.export());
            out.push_str(": { new(");
            push_arguments(out, constructor.arguments());
            out.push_str("): ");
            out.push_str(descriptor.name());
            out.push_str("Element };\n");
        }
    }
}
fn push_arguments(out: &mut String, arguments: &[crate::ArgumentDescriptor]) {
    for (index, argument) in arguments.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        out.push_str(argument.name());
        if matches!(argument.schema(), crate::ArgumentSchema::Optional(_)) {
            out.push('?');
        }
        out.push_str(": ");
        out.push_str(&argument_type(argument.schema()));
    }
}

fn argument_type(schema: &crate::ArgumentSchema) -> String {
    match schema {
        crate::ArgumentSchema::String => "string".into(),
        crate::ArgumentSchema::Number => "number".into(),
        crate::ArgumentSchema::Boolean => "boolean".into(),
        crate::ArgumentSchema::Element => "Element".into(),
        crate::ArgumentSchema::Entity(kind) => (*kind).into(),
        crate::ArgumentSchema::Callback(signature) => (*signature).into(),
        crate::ArgumentSchema::Enum(values) => values
            .iter()
            .map(|value| format!("{value:?}"))
            .collect::<Vec<_>>()
            .join(" | "),
        crate::ArgumentSchema::Array(item) => format!("Array<{}>", argument_type(item)),
        crate::ArgumentSchema::Optional(item) => argument_type(item),
    }
}

fn push_jsdoc(
    out: &mut String,
    documentation: Option<&str>,
    deprecated: Option<&str>,
    indent: &str,
) {
    if documentation.is_none() && deprecated.is_none() {
        return;
    }
    out.push_str(indent);
    out.push_str("/**\n");
    if let Some(documentation) = documentation {
        for line in documentation.lines() {
            out.push_str(indent);
            out.push_str(" * ");
            out.push_str(line);
            out.push('\n');
        }
    }
    if let Some(message) = deprecated {
        out.push_str(indent);
        out.push_str(" * @deprecated ");
        out.push_str(message);
        out.push('\n');
    }
    out.push_str(indent);
    out.push_str(" */\n");
}
