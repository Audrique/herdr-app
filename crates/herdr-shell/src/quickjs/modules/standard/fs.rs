use rquickjs::{
    Ctx, Object, Result, Value,
    function::Func,
    module::{Declarations, Exports, ModuleDef},
};

const EXPORTS: &[&str] = &[
    "readFile",
    "writeFile",
    "readdir",
    "exists",
    "unlink",
    "rmdir",
    "mkdir",
];

pub(super) struct FsModule;

impl ModuleDef for FsModule {
    fn declare(declarations: &Declarations) -> Result<()> {
        declarations.declare("default")?;
        for name in EXPORTS {
            declarations.declare(*name)?;
        }
        Ok(())
    }

    fn evaluate<'js>(ctx: &Ctx<'js>, exports: &Exports<'js>) -> Result<()> {
        let fs = Object::new(ctx.clone())?;
        fs.set(
            "readFile",
            Func::from(crate::quickjs::bindings::host::read_file),
        )?;
        fs.set(
            "writeFile",
            Func::from(crate::quickjs::bindings::host::write_file),
        )?;
        fs.set(
            "readdir",
            Func::from(crate::quickjs::bindings::host::list_dir),
        )?;
        fs.set("exists", Func::from(crate::quickjs::bindings::host::exists))?;
        fs.set(
            "unlink",
            Func::from(crate::quickjs::bindings::host::remove_file),
        )?;
        fs.set(
            "rmdir",
            Func::from(crate::quickjs::bindings::host::remove_dir),
        )?;
        fs.set("mkdir", Func::from(crate::quickjs::bindings::host::mkdir))?;
        exports.export("default", Value::from_object(fs.clone()))?;
        for name in EXPORTS {
            exports.export(*name, fs.get::<_, Value>(*name)?)?;
        }
        Ok(())
    }
}
