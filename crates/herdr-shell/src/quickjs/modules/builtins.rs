use crate::quickjs::modules::exports;
use rquickjs::loader::{BuiltinResolver, ModuleLoader};
use rquickjs::module::{Declarations, Exports, ModuleDef};
use rquickjs::{Ctx, Object, Result as JsResult, Value};

macro_rules! builtin_modules {
    ($(($module:ident, $specifier:literal, $names:expr)),+ $(,)?) => {
        $(
            struct $module;

            impl $module {
                const SPECIFIER: &'static str = $specifier;
                const NAMES: &'static [&'static str] = $names;
            }

            impl ModuleDef for $module {
                fn declare(declarations: &Declarations) -> JsResult<()> {
                    for name in Self::NAMES {
                        declarations.declare(*name)?;
                    }
                    Ok(())
                }

                fn evaluate<'js>(ctx: &Ctx<'js>, exports: &Exports<'js>) -> JsResult<()> {
                    let module: Object = ctx.globals().get("__gpui")?;
                    for name in Self::NAMES {
                        let value: Value = module.get(*name)?;
                        exports.export(*name, value)?;
                    }
                    Ok(())
                }
            }
        )+

        pub(in crate::quickjs) fn builtin_resolver() -> BuiltinResolver {
            BuiltinResolver::default()$(.with_module($module::SPECIFIER))+
        }

        pub(in crate::quickjs) fn builtin_specifiers() -> String {
            [$($module::SPECIFIER),+, crate::DEFAULT_COMPONENT_MODULE]
                .map(|specifier| format!("`{specifier}`"))
                .join(", ")
        }

        pub(in crate::quickjs) fn builtin_loader() -> ModuleLoader {
            ModuleLoader::default()$(.with_module($module::SPECIFIER, $module))+
        }

        #[cfg(test)]
        pub(in crate::quickjs) fn builtin_specifier_list() -> Vec<&'static str> {
            vec![$($module::SPECIFIER),+, crate::DEFAULT_COMPONENT_MODULE]
        }

        #[cfg(test)]
        pub(in crate::quickjs) fn module_exporting(name: &str) -> Option<&'static str> {
            $(
                if $module::NAMES.contains(&name) {
                    return Some($module::SPECIFIER);
                }
            )+
            None
        }
    };
}

builtin_modules![
    (GpuiModule, "gpui-kit", exports::GPUI),
    (GpuiAliasModule, "gpui", exports::GPUI),
    (GpuiBaseModule, "gpui-base", exports::GPUI_BASE),
    (GpuiShellModule, "gpui-shell", exports::GPUI_SHELL),
    (GpuiFpsModule, "gpui-fps", exports::GPUI_FPS),
];
