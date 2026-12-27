//! A mod copy keeps its grant across callbacks, awaits and reloads. Calls
//! enter the view's policy even when other copies share the same VM.

use std::{
    cell::RefCell,
    collections::BTreeMap,
    path::PathBuf,
    rc::{Rc, Weak},
};

use crate::{
    application::storage::Storage,
    host::capability::Capabilities,
    host::modules::{HostModule, HostModules},
};

type Store = RefCell<Storage>;

thread_local! {
    static SHARED_STORES: RefCell<BTreeMap<PathBuf, Weak<Store>>> = const { RefCell::new(BTreeMap::new()) };
    static DEFAULT: RefCell<Rc<Policy>> = RefCell::new(Rc::new(Policy::new()));
}

fn open_store(path: PathBuf) -> Rc<Store> {
    let mut store = Storage::new(path);
    // Warm the cache at mount time. The first script read can be in render.
    store.warm = Some(store.load());
    Rc::new(RefCell::new(store))
}

/// Permissions, named imports, dock namespace and storage for a single mount.
#[cfg_attr(test, derive(Clone))]
pub struct Policy {
    application: Rc<str>,
    capabilities: Capabilities,
    modules: Rc<RefCell<Rc<HostModules>>>,
    store: Option<Rc<Store>>,
    session: Rc<Store>,
}

impl Default for Policy {
    fn default() -> Self {
        Self::new()
    }
}

impl Policy {
    /// Start with no grants. Only in-memory session storage is always present.
    pub fn new() -> Self {
        Self {
            application: Rc::from("app"),
            capabilities: Capabilities::default(),
            modules: Rc::default(),
            store: None,
            session: Rc::new(RefCell::new(Storage::in_memory())),
        }
    }

    /// Prefix persisted panel names to keep applications sharing a dock distinct.
    pub fn with_application(mut self, name: impl AsRef<str>) -> Self {
        let name = name.as_ref().trim();
        self.application = Rc::from(if name.is_empty() { "app" } else { name });
        self
    }

    pub fn application(&self) -> &str {
        &self.application
    }

    pub fn with_capabilities(mut self, capabilities: Capabilities) -> Self {
        self.capabilities = capabilities;
        self
    }

    pub fn capabilities(&self) -> &Capabilities {
        &self.capabilities
    }

    /// Load a private localStorage cache for this mount.
    pub fn with_storage_path(mut self, path: PathBuf) -> Self {
        self.store = Some(open_store(path));
        self
    }

    /// All live copies writing to one file must share a cache and a write queue.
    pub fn with_shared_storage_path(mut self, path: PathBuf) -> Self {
        self.store = Some(SHARED_STORES.with_borrow_mut(|stores| {
            if let Some(store) = stores.get(&path).and_then(Weak::upgrade) {
                return store;
            }
            stores.retain(|_, store| store.strong_count() > 0);
            let store = open_store(path.clone());
            stores.insert(path, Rc::downgrade(&store));
            store
        }));
        self
    }

    /// Validate the script import and its declarations before installing it.
    pub fn with_host_module(self, module: HostModule) -> Result<Self, crate::HostError> {
        module.validate()?;
        Ok(self.with_module_unchecked(module))
    }

    pub(crate) fn with_module_unchecked(self, module: HostModule) -> Self {
        // A call already in flight must retain its snapshot of the module table.
        Rc::make_mut(&mut self.modules.borrow_mut()).insert(module);
        self
    }

    #[cfg(test)]
    pub(crate) fn without_host_modules(self) -> Self {
        *self.modules.borrow_mut() = Rc::default();
        self
    }

    pub(crate) fn modules(&self) -> Rc<HostModules> {
        self.modules.borrow().clone()
    }

    pub(crate) fn with_local_storage<R>(&self, body: impl FnOnce(&mut Storage) -> R) -> Option<R> {
        self.store
            .as_ref()
            .map(|store| body(&mut store.borrow_mut()))
    }

    pub(crate) fn with_session_storage<R>(&self, body: impl FnOnce(&mut Storage) -> R) -> R {
        body(&mut self.session.borrow_mut())
    }
}

/// Calls with no owning view or grant fall back to an unprivileged policy.
pub(crate) fn default() -> Rc<Policy> {
    DEFAULT.with_borrow(Rc::clone)
}

#[cfg(test)]
pub(crate) fn set_default(policy: Policy) {
    DEFAULT.with(|current| current.replace(Rc::new(policy)));
}

#[cfg(test)]
pub(crate) fn update_default(edit: impl FnOnce(Policy) -> Policy) {
    set_default(edit((*default()).clone()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::capability::Capabilities;
    use gpui::IntoElement as _;

    fn reading(root: &str) -> Policy {
        Policy::new().with_capabilities(Capabilities::new().read_roots([PathBuf::from(root)]))
    }

    /// Two plugins loaded at once hold two grants. This is the whole point.
    #[test]
    fn two_policies_do_not_share_a_grant() {
        let plugin = Rc::new(reading("/tmp/plugin"));
        let application = Rc::new(Policy::new());

        assert!(plugin.capabilities().has_read_access());
        assert!(!application.capabilities().has_read_access());
    }

    /// Editing the default while a view holds it must not change what that view
    /// was granted — otherwise a host that grants a second application something
    /// silently widens the first.
    #[test]
    fn editing_the_default_does_not_widen_a_grant_already_handed_out() {
        set_default(Policy::new());
        let held = default();
        assert!(!held.capabilities().has_read_access());

        update_default(|policy| {
            policy.with_capabilities(Capabilities::new().read_roots([PathBuf::from("/tmp")]))
        });

        assert!(
            !held.capabilities().has_read_access(),
            "the grant a view is holding is frozen"
        );
        assert!(default().capabilities().has_read_access());
    }

    /// The deliberate exception. A module closure holds GPUI entity handles, so
    /// a host tearing itself down has to be able to revoke — leaving them
    /// registered is a leak GPUI reports at shutdown.
    #[test]
    fn revoking_a_module_reaches_a_policy_already_handed_out() {
        set_default(Policy::new());
        let held = default();

        update_default(|policy| policy.with_module_unchecked(crate::HostModule::new("market")));

        assert!(
            Rc::ptr_eq(&held.modules(), &default().modules()),
            "the registry is one live handle, not a copy per holder"
        );
    }

    #[test]
    fn two_policies_do_not_share_components() {
        let first = Policy::new()
            .with_host_module(
                crate::HostModule::new("cards")
                    .component("Quote", |_, _, _| gpui::div().into_any_element()),
            )
            .expect("first policy");
        let second = Policy::new();

        assert!(first.modules().get("cards").is_ok());
        assert!(second.modules().get("cards").is_err());
    }

    /// One file, one cache, one write queue. Two would answer `get` differently
    /// and race each other through the same temporary file.
    #[test]
    fn a_copy_of_a_policy_shares_its_store() {
        let temp = crate::tests::TempTree::new("policy");
        let path = temp.path().join("store.json");
        set_default(Policy::new().with_storage_path(path));
        let held = default();

        update_default(|policy| policy.with_capabilities(Capabilities::new()));

        held.with_local_storage(|store| store.touch());
        assert!(
            default()
                .with_local_storage(|store| store.is_dirty())
                .expect("the copy has the same store"),
            "the two handles are one store"
        );
    }
}
