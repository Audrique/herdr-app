use crate::mods::check;
use std::path::Path;

const CHECK: &str = "Usage: herdr-app check <mod folder> [--print-spec]
Validate link handlers and load the view once in a hidden window.
--print-spec also prints the view’s element tree.";

const TYPES: &str = "Usage: herdr-app types <mod folder>
Write gpui-kit.d.ts and set up editor support in the mod folder.";

pub(super) fn run(args: &[String]) -> i32 {
    let (command, options) = args.split_first().expect("mod command");
    let checking = command == "check";
    let help = if checking { CHECK } else { TYPES };
    if options
        .iter()
        .any(|arg| matches!(arg.as_str(), "-h" | "--help"))
    {
        println!("{help}");
        return 0;
    }
    if options
        .iter()
        .any(|arg| matches!(arg.as_str(), "-V" | "--version"))
    {
        super::version();
        return 0;
    }
    let (path, print_spec) = match parse(options, checking) {
        Ok(request) => request,
        Err(error) => {
            eprintln!("herdr-app {command}: {error}\n{help}");
            return 2;
        }
    };
    let result = if checking {
        #[cfg(target_os = "macos")]
        crate::platform::macos::check::submit_if_needed(args);
        check::run(path, print_spec)
    } else {
        check::write_types(path)
    };
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("herdr-app {command}: {error:#}");
            1
        }
    }
}

fn parse(args: &[String], checking: bool) -> Result<(&Path, bool), String> {
    let mut path = None;
    let mut print_spec = false;
    for arg in args {
        match arg.as_str() {
            "--print-spec" if checking => print_spec = true,
            flag if flag.starts_with('-') => return Err(format!("unknown flag `{flag}`")),
            directory if path.is_none() => path = Some(Path::new(directory)),
            other => return Err(format!("unexpected argument `{other}`")),
        }
    }
    Ok((path.ok_or("expected a mod folder")?, print_spec))
}
