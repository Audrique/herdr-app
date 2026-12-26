use super::FrozenComponentRegistry;

impl FrozenComponentRegistry {
    pub(crate) fn javascript_module_source(&self, state_proof: &str) -> String {
        let mut source = format!(
            "const __stateHandles = new WeakMap();\nconst __stateProof = {state_proof:?};\n\
             function __unwrapState(value) {{\n\
               if (__stateHandles.has(value)) return {{ __componentStateHandle: __stateHandles.get(value), __componentStateProof: __stateProof }};\n\
               if (Array.isArray(value)) return value.map(__unwrapState);\n\
               return value;\n\
             }}\n"
        );
        for state in self.states() {
            source.push_str("function ");
            source.push_str(state.export());
            source.push_str("(...args) { const handle = globalThis.__gpui_components[");
            source.push_str(&format!("{:?}", state.export()));
            source.push_str("](args); const value = Object.freeze({");
            for method in state.methods() {
                source.push_str(&format!("{:?}: (...args) => globalThis.__gpui_components[{:?}](__stateProof, handle, args),", method.name(), format!("{}.{}", state.export(), method.name())));
            }
            source.push_str("}); __stateHandles.set(value, handle); return value; }\nexport { ");
            source.push_str(state.export());
            source.push_str(" };\n");
        }
        for descriptor in self.descriptors() {
            for constructor in descriptor.constructors() {
                source.push_str("function ");
                source.push_str(constructor.export());
                source.push_str(
                    "(...args) { return globalThis.__gpui.__element(globalThis.__gpui_components[",
                );
                source.push_str(&format!("{:?}", constructor.export()));
                source.push_str("](args.map(__unwrapState))); }\nexport { ");
                source.push_str(constructor.export());
                source.push_str(" };\n");
            }
        }
        source
    }
}
