//! A mod copy keeps its grant across callbacks, awaits and reloads. Calls
//! enter the view's policy even when other copies share the same VM.

use std::{
    cell::RefCell,
    collections::BTreeMap,
    path::PathBuf,
    rc::{Rc, Weak},
};

use super::{
    capability::Capabilities,
    modules::{HostModule, HostModules},
};

type UrlOpener = Rc<dyn Fn(&str) -> bool>;
type ExitHandler = Rc<dyn Fn(i32, &mut gpui::Window, &mut gpui::App)>;
pub(crate) type ModCache = herdr_storage::store::Cache<Box<dyn FnOnce(Result<(), String>)>>;
pub(crate) type SharedCache = Rc<RefCell<ModCache>>;

thread_local! {
    static SHARED_STORES: RefCell<BTreeMap<PathBuf, Weak<RefCell<ModCache>>>> = const { RefCell::new(BTreeMap::new()) };
    static DEFAULT: RefCell<Rc<Policy>> = RefCell::new(Rc::new(Policy::new()));
}

fn open_store(path: PathBuf) -> SharedCache {
    Rc::new(RefCell::new(ModCache::open(path)))
}

/// Permissions, named imports, dock namespace and storage for a single mount.
pub struct Policy {
    application: Rc<str>,
    capabilities: Capabilities,
    modules: RefCell<Rc<HostModules>>,
    exit: RefCell<Option<ExitHandler>>,
    opener: RefCell<Option<UrlOpener>>,
    store: Option<SharedCache>,
    session: SharedCache,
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
            modules: RefCell::default(),
            exit: RefCell::default(),
            opener: RefCell::default(),
            store: None,
            session: Rc::new(RefCell::new(ModCache::in_memory())),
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
    pub fn with_host_module(mut self, module: HostModule) -> Result<Self, crate::HostError> {
        Rc::make_mut(self.modules.get_mut()).insert(module)?;
        Ok(self)
    }

    /// Offer validated web links to the owning window before the platform opener.
    pub fn with_url_opener(mut self, opener: impl Fn(&str) -> bool + 'static) -> Self {
        *self.opener.get_mut() = Some(Rc::new(opener));
        self
    }

    pub(crate) fn open_url(&self, url: &str, cx: &gpui::App) {
        let opener = self.opener.borrow().clone();
        if !opener.is_some_and(|open| open(url)) {
            cx.open_url(url);
        }
    }

    /// Handle a granted `process.exit` request for this copy. The grant is separate.
    pub fn with_exit_handler(
        mut self,
        handler: impl Fn(i32, &mut gpui::Window, &mut gpui::App) + 'static,
    ) -> Self {
        *self.exit.get_mut() = Some(Rc::new(handler));
        self
    }

    pub(crate) fn exit_handler(&self) -> Option<ExitHandler> {
        self.exit.borrow().clone()
    }

    pub(crate) fn revoke_host(&self) {
        self.exit.borrow_mut().take();
        self.opener.borrow_mut().take();
        *self.modules.borrow_mut() = Rc::default();
    }

    pub(crate) fn modules(&self) -> Rc<HostModules> {
        self.modules.borrow().clone()
    }

    pub(crate) fn local_storage(&self) -> Option<SharedCache> {
        self.store.clone()
    }

    pub(crate) fn session_storage(&self) -> SharedCache {
        self.session.clone()
    }
}

/// Calls with no owning view or grant fall back to an unprivileged policy.
pub(crate) fn default() -> Rc<Policy> {
    DEFAULT.with_borrow(Rc::clone)
}

/// Bare QuickJS tests exercise host functions without a GPUI call scope.
#[cfg(test)]
pub(crate) fn test_scope(policy: Policy) -> impl Drop {
    struct Restore(Rc<Policy>);
    impl Drop for Restore {
        fn drop(&mut self) {
            DEFAULT.with_borrow_mut(|current| std::mem::swap(current, &mut self.0));
        }
    }
    Restore(DEFAULT.with(|slot| slot.replace(Rc::new(policy))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_copies_using_the_shared_path_see_the_same_pending_write() {
        let temp = crate::tests::TempTree::new("policy");
        let path = temp.path().join("store.json");
        let first = Policy::new().with_shared_storage_path(path.clone());
        let second = Policy::new().with_shared_storage_path(path.clone());
        let private = Policy::new().with_storage_path(path);

        let shared = first.local_storage().unwrap();
        shared
            .borrow_mut()
            .set("key".into(), serde_json::Value::from("new"))
            .unwrap();
        assert_eq!(
            second.local_storage().unwrap().borrow().values().unwrap()["key"],
            "new"
        );
        assert!(
            private
                .local_storage()
                .unwrap()
                .borrow()
                .values()
                .unwrap()
                .is_empty()
        );
    }
}
