//! Windows browser policy. The address, including any query string, stays
//! in the native helper. Test these invariants without a web engine or GUI.

use url::Url;

pub(crate) const MAX_ADDRESS: usize = 16384;

pub(crate) fn address(text: &str, complete: bool) -> Option<String> {
    if text.is_empty()
        || text.len() > MAX_ADDRESS
        || text
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return None;
    }
    let (scheme, tail) = match text.split_once("://") {
        Some((scheme, tail))
            if matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https") =>
        {
            (scheme, tail)
        }
        None if complete => ("https", text),
        _ => return None,
    };
    let authority = tail.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let mut url = Url::parse(&format!("{scheme}://{tail}")).ok()?;
    if !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port() == Some(0)
    {
        return None;
    }
    if complete
        && !text.contains("://")
        && matches!(url.host_str()?, "localhost" | "127.0.0.1" | "[::1]")
    {
        // Parse again so an explicitly typed :443 survives the http default.
        url = Url::parse(&format!("http://{tail}")).ok()?;
    }
    (url.as_str().len() <= MAX_ADDRESS).then(|| url.into())
}

#[derive(Default)]
pub(crate) struct Navigation {
    pub(crate) committed: Option<String>,
    pub(crate) pending: Option<(u64, String)>,
    pub(crate) retry: Option<String>,
}

impl Navigation {
    pub(crate) fn start(&mut self, id: u64, url: String) {
        self.retry = None;
        self.pending = Some((id, url));
    }

    pub(crate) fn finish(&mut self, id: u64, source: Option<String>) -> bool {
        if self.pending.as_ref().map(|p| p.0) != Some(id) {
            return false;
        }
        let (_, target) = self.pending.take().unwrap();
        self.retry = source.is_none().then_some(target);
        self.committed = source;
        true
    }

    pub(crate) fn external(&self, visible: &str, actual: &str) -> Option<String> {
        if self.pending.is_some() || self.retry.is_some() || visible != actual {
            return None;
        }
        self.committed.clone().filter(|url| url == visible)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_typed_addresses_can_omit_the_scheme() {
        for (input, expected) in [
            ("example.test/a?b=c#d", "https://example.test/a?b=c#d"),
            ("localhost:8080", "http://localhost:8080/"),
            ("127.0.0.1:443", "http://127.0.0.1:443/"),
            ("[::1]:8080", "http://[::1]:8080/"),
        ] {
            assert_eq!(address(input, true).as_deref(), Some(expected));
            assert!(address(input, false).is_none());
        }
    }

    #[test]
    fn rejects_credentials_and_non_web_handoffs() {
        for input in [
            "https://user:secret@example.test",
            "https://@example.test",
            "https://a%40b/",
            "https://example.test\\@other.test",
            "file:///C:/Windows",
            "javascript:alert(1)",
            "data:text/html,hi",
            "https://",
            "https:///extra",
            "https://x:0",
            "https://example.test/\n--flag",
            "https://example.test:99999",
        ] {
            assert!(address(input, false).is_none(), "{input}");
            assert!(address(input, true).is_none(), "{input}");
        }
        assert!(address(&"x".repeat(MAX_ADDRESS + 1), true).is_none());
    }

    #[test]
    fn handoff_requires_visible_committed_source_even_on_redirect_failure_or_stale_completion() {
        let mut nav = Navigation::default();
        let a = "https://one.test/";
        let b = "https://two.test/";
        nav.start(1, a.into());
        assert!(nav.finish(1, Some(a.into())));
        assert_eq!(nav.external(a, a).as_deref(), Some(a));
        assert!(nav.external(b, a).is_none());
        assert!(nav.external(a, b).is_none());
        nav.start(2, a.into());
        assert!(nav.external(a, a).is_none());
        nav.start(3, b.into());
        assert!(!nav.finish(2, Some(a.into())));
        assert!(nav.finish(3, None));
        assert_eq!(nav.retry.as_deref(), Some(b));
        assert!(nav.external(a, a).is_none());
        nav.start(4, b.into());
        assert!(nav.finish(4, Some(a.into())));
        assert_eq!(nav.external(a, a).as_deref(), Some(a));
    }
}
