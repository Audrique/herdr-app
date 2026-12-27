use crate::quickjs::ShellRuntime;
use anyhow::Result;
#[cfg(test)]
use rquickjs_jit::JitConfig;

struct JitSuspension<'a> {
    jit: &'a rquickjs_jit::Jit,
    active: bool,
}

impl JitSuspension<'_> {
    fn begin(jit: &rquickjs_jit::Jit) -> Result<JitSuspension<'_>> {
        let active = !jit.is_suspended();
        if active {
            jit.suspend()?;
        }
        Ok(JitSuspension { jit, active })
    }

    fn finish(mut self) -> Result<()> {
        if self.active {
            self.jit.resume()?;
        }
        self.active = false;
        Ok(())
    }
}

impl Drop for JitSuspension<'_> {
    fn drop(&mut self) {
        if self.active {
            let _ = self.jit.resume();
        }
    }
}

#[cfg(test)]
pub(in crate::quickjs) fn shell_jit_config() -> Result<JitConfig> {
    let builder = JitConfig::builder();

    // Debug builds exercise many short-lived runtimes concurrently. Keep them on
    // the interpreter tier: native compilation currently crashes inside the JIT
    // backend on Linux and Windows under that workload. Release builds retain the
    // production thresholds and continue to tier hot functions up to native code.
    #[cfg(debug_assertions)]
    let builder = builder.call_threshold(u32::MAX).loop_threshold(u32::MAX);

    builder
        .build()
        .map_err(|error| anyhow::anyhow!("invalid JavaScript JIT configuration: {error}"))
}

impl ShellRuntime {
    pub(in crate::quickjs) fn with_jit_suspended<T>(
        &self,
        operation: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        if !self.js_runtime.has_jit() {
            return operation();
        }
        let jit = self.js_runtime.jit();
        let suspension = JitSuspension::begin(jit)?;
        let result = operation();
        suspension.finish()?;
        result
    }
}
