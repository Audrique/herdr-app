use super::{
    ExportKind, HostArguments, HostError, HostFuture, HostModule, HostResult, HostValue,
    builder::{Export, RegisteredModule},
    list,
};
use std::{cell::Cell, collections::BTreeMap};

#[derive(Clone, Default)]
pub(crate) struct HostModules(BTreeMap<String, RegisteredModule>);

impl HostModules {
    pub(in crate::host) fn insert(&mut self, builder: HostModule) -> Result<(), HostError> {
        let module = builder.finish()?;
        self.0.insert(module.name().to_owned(), module);
        Ok(())
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &RegisteredModule> {
        self.0.values()
    }

    pub(crate) fn get(&self, name: &str) -> Result<&RegisteredModule, HostError> {
        if let Some(module) = self.0.get(name) {
            return Ok(module);
        }

        Err(HostError::new(if self.0.is_empty() {
            format!(
                "HostModule `{name}` is not available: this Host registered none. \
                 HostModule access is granted by the embedding application, with \
                 Policy::with_host_module(...)."
            )
        } else {
            format!(
                "unknown HostModule `{name}`; this Host registered: {}",
                list(&self.0.keys().map(String::as_str).collect::<Vec<_>>())
            )
        }))
    }

    pub(crate) fn call(&self, module: &str, function: &str, args: &HostArguments) -> HostResult {
        let _guard = CallGuard::enter(module, function)?;
        let found = self.get(module)?;
        match found.export(function) {
            Some(Export::Function(body)) => body(args),
            _ => Err(no_such_function(found, function)),
        }
    }

    pub(crate) fn begin(
        &self,
        module: &str,
        function: &str,
        args: &HostArguments,
    ) -> Result<(HostFuture, Option<HostValue>), HostError> {
        let _guard = CallGuard::enter(module, function)?;
        let found = self.get(module)?;
        match found.export(function) {
            Some(Export::Async { start, cancelled }) => Ok((start(args)?, cancelled.clone())),
            _ => Err(no_such_function(found, function)),
        }
    }
}

fn no_such_function(found: &RegisteredModule, function: &str) -> HostError {
    let names: Vec<_> = found
        .exports()
        .filter_map(|(name, kind)| (kind != ExportKind::Component).then_some(name))
        .collect();
    HostError::new(format!(
        "HostModule `{}` has no function `{function}`; it provides: {}",
        found.name(),
        list(&names)
    ))
}

// A synchronous body must never reenter the script engine, even through a
// different mount. Async work starts under this guard and runs after it drops.
thread_local! {static IN_CALL:Cell<bool>=const{Cell::new(false)};}
struct CallGuard;

impl CallGuard {
    fn enter(module: &str, function: &str) -> Result<Self, HostError> {
        if IN_CALL.with(|busy| busy.replace(true)) {
            return Err(HostError::new(format!(
                "`{module}.{function}` was reached from inside another host call: a host function may not call back into the script engine"
            )));
        }
        Ok(Self)
    }
}

impl Drop for CallGuard {
    fn drop(&mut self) {
        IN_CALL.with(|busy| busy.set(false));
    }
}
