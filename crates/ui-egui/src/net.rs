//! Requests to free web services: Insert › Online Pictures (Openverse), Review › Translate
//! (MyMemory or a LibreTranslate server), Insert › Get Add-ins (the add-in catalog in Doc4Me's
//! repository) and Dictate's speech model. The host makes them ([`crate::Services::fetch`]: the
//! desktop app through the system's `curl`, the web app through the browser) on its own thread
//! and answers on a channel, waking the UI. Only `https` addresses are asked for, every answer is
//! capped in size, and what comes back is checked by whoever asked for it.

use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::{Receiver, TryRecvError};

/// A request to a web service.
pub struct FetchRequest {
    /// An `https` address.
    pub url: String,
    /// HTTP method. A body with `Get` is sent as `Post`.
    pub method: HttpMethod,
    /// Request body and content type.
    pub body: Option<(String, Vec<u8>)>,
    /// Additional HTTP headers. The desktop host keeps these out of the curl command line because
    /// OAuth bearer tokens must not be visible in process listings.
    pub headers: Vec<(String, String)>,
    /// Return HTTP error response bodies to the caller instead of asking curl to suppress them.
    /// OAuth token endpoints return useful JSON diagnostics this way.
    pub capture_http_errors: bool,
    /// The most bytes taken: a longer answer is an error.
    pub max_bytes: u64,
    /// Desktop: write the answer to this file instead of handing it over (large downloads);
    /// the answer is then empty. Unset on the web.
    pub to_file: Option<std::path::PathBuf>,
    /// Bytes received so far, for a progress bar.
    pub progress: Option<Arc<AtomicU64>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Patch,
}

impl FetchRequest {
    /// GET `url`, at most `max_bytes`.
    pub fn get(url: impl Into<String>, max_bytes: u64) -> FetchRequest {
        FetchRequest {
            url: url.into(),
            method: HttpMethod::Get,
            body: None,
            headers: Vec::new(),
            capture_http_errors: false,
            max_bytes,
            to_file: None,
            progress: None,
        }
    }
}

/// The host's response body, or the transport error. Requests can opt to receive HTTP error
/// response bodies so the caller can parse a provider's structured error.
pub type FetchAnswer = Result<Vec<u8>, String>;

/// Whether `url` may be requested: `https` only, no spaces or control characters, a host.
pub fn allowed(url: &str) -> bool {
    let Some(rest) = url.get(..8).filter(|s| s.eq_ignore_ascii_case("https://")).map(|_| &url[8..]) else { return false };
    url.len() <= 8192 && !rest.is_empty() && !rest.starts_with(['/', '?', '#']) && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Send `req` through the host. An error when there is no web access here or the address
/// isn't allowed.
pub(crate) fn start(app: &crate::WordApp, req: FetchRequest) -> Result<Receiver<FetchAnswer>, String> {
    // File › Options › Trust Center: every request Doc4Me makes comes through here.
    if !app.ui.online_services {
        return Err(tl!("Online services are turned off (File › Options › Trust Center).").to_string());
    }
    if !allowed(&req.url) {
        return Err(tl!("only https addresses can be used").to_string());
    }
    let fetch = app.services.fetch.as_ref().ok_or_else(|| tl!("web access isn't available here").to_string())?;
    Ok(fetch(req))
}

/// A request in flight, polled once a frame.
pub(crate) struct Pending(Receiver<FetchAnswer>);

impl Pending {
    pub(crate) fn new(rx: Receiver<FetchAnswer>) -> Pending {
        Pending(rx)
    }

    /// The answer once it has come (`None` while waiting); a host that dropped the request
    /// without answering counts as an error.
    pub(crate) fn poll(&self) -> Option<FetchAnswer> {
        match self.0.try_recv() {
            Ok(answer) => Some(answer),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("the request was dropped".into())),
        }
    }
}

/// `s` escaped for a URL query value (RFC 3986 unreserved characters kept).
pub fn query_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_addresses_are_requested() {
        assert!(allowed("https://api.openverse.org/v1/images/?q=cat"));
        assert!(allowed("HTTPS://example.com"));
        for bad in
            ["http://example.com", "file:///etc/passwd", "https://", "https:///x", "https://a b", "https://a\nb", "ftp://x", "javascript:alert(1)"]
        {
            assert!(!allowed(bad), "{bad}");
        }
        assert_eq!(query_escape("แมว & dog/1"), "%E0%B9%81%E0%B8%A1%E0%B8%A7%20%26%20dog%2F1");
    }

    #[test]
    fn no_host_service_means_no_request() {
        let app = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
        assert!(start(&app, FetchRequest::get("https://example.com", 10)).is_err());
        let services = crate::Services { fetch: Some(Box::new(|_| std::sync::mpsc::channel().1)), ..Default::default() };
        let app = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), services);
        assert!(start(&app, FetchRequest::get("http://example.com", 10)).is_err(), "not https");
        let rx = start(&app, FetchRequest::get("https://example.com", 10)).unwrap();
        assert!(Pending::new(rx).poll().is_some_and(|a| a.is_err()), "dropped by the host");
    }

    /// dlg-214: File › Options › Trust Center turns every connection off, and back on.
    #[test]
    fn trust_center_turns_online_services_off() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let asked = std::sync::Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        let services = crate::Services {
            fetch: Some(Box::new(move |_| {
                count.fetch_add(1, Ordering::SeqCst);
                std::sync::mpsc::channel().1
            })),
            ..Default::default()
        };
        let mut app = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), services);
        app.ui.online_services = false;
        let refused = start(&app, FetchRequest::get("https://api.openverse.org/v1/images/?q=cat", 10));
        assert!(refused.is_err_and(|e| e.contains("Trust Center")));
        assert_eq!(asked.load(Ordering::SeqCst), 0, "the host was never asked");
        app.ui.online_services = true;
        assert!(start(&app, FetchRequest::get("https://api.openverse.org/v1/images/?q=cat", 10)).is_ok());
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        // The pane opens by name, as File › Options › Trust Center.
        app.run("file.options", serde_json::json!({"pane": "trustCenter"})).unwrap();
        assert!(app.ui.backstage && app.ui.options_pane == "trustCenter");
    }
}
