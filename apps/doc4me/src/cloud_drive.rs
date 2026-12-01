//! Google Drive and OneDrive access for File › Open. OAuth uses the system browser, a loopback
//! callback and PKCE. The user supplies public client IDs; no client secret or token is saved.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use base64::Engine;
use doc4me_ui_egui::cloud_drive::{
    CloudDriveAction, CloudDriveAnswer, CloudDriveHook, CloudDriveRequest, CloudDriveResponse, CloudFile, CloudProvider,
};
use doc4me_ui_egui::net::FetchRequest;
use serde_json::Value;
use sha2::{Digest, Sha256};
use url::Url;

const MAX_DOCUMENT_BYTES: u64 = 128 * 1024 * 1024;
const MAX_API_BYTES: u64 = 2 * 1024 * 1024;
const OAUTH_TIMEOUT: Duration = Duration::from_secs(300);
const GOOGLE_DOC: &str = "application/vnd.google-apps.document";
const GOOGLE_DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

struct OAuthToken {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: Instant,
    client_id: String,
    scope: String,
    share_links: bool,
}

#[derive(Default)]
struct Manager {
    tokens: Mutex<HashMap<CloudProvider, OAuthToken>>,
}

pub fn hook(ctx: &egui::Context) -> CloudDriveHook {
    let manager = Arc::new(Manager::default());
    let ctx = ctx.clone();
    Box::new(move |request| {
        let (tx, rx) = mpsc::channel();
        let worker = manager.clone();
        let repaint = ctx.clone();
        if let Err(error) = std::thread::Builder::new().name("cloud-drive".into()).spawn(move || {
            let _ = tx.send(worker.run(request));
            repaint.request_repaint();
        }) {
            log::warn!("couldn't start cloud file request: {error}");
        }
        rx
    })
}

impl Manager {
    fn run(&self, request: CloudDriveRequest) -> CloudDriveAnswer {
        match &request.action {
            CloudDriveAction::List(provider) => {
                let provider = *provider;
                let client_id = client_id(provider, &request)?;
                let token = self.access_token(provider, client_id, false)?;
                let files = match provider {
                    CloudProvider::GoogleDrive => google_files(&token)?,
                    CloudProvider::OneDrive => onedrive_files(&token)?,
                };
                Ok(CloudDriveResponse::Files { provider, files })
            }
            CloudDriveAction::Download(file) => {
                let provider = file.provider;
                let client_id = client_id(provider, &request)?;
                let token = self.access_token(provider, client_id, false)?;
                let (name, bytes) = match provider {
                    CloudProvider::GoogleDrive => google_download(&token, &file.id, file.mime_type.as_deref(), Some(&file.name), None)?,
                    CloudProvider::OneDrive => onedrive_download_item(&token, &file.id, &file.name)?,
                };
                Ok(CloudDriveResponse::Document { name, bytes })
            }
            CloudDriveAction::OpenLink(link) => open_link(self, &request, link),
        }
    }

    fn access_token(&self, provider: CloudProvider, client_id: &str, share_links: bool) -> Result<String, String> {
        let client_id = validate_client_id(provider, client_id)?;
        let refresh = {
            let tokens = self.tokens.lock().map_err(|_| "OAuth token storage is unavailable".to_string())?;
            if let Some(token) = tokens.get(&provider)
                && token.client_id == client_id
                && (!share_links || token.share_links)
                && token.expires_at > Instant::now() + Duration::from_secs(30)
            {
                return Ok(token.access_token.clone());
            }
            tokens.get(&provider).and_then(|token| {
                (token.client_id == client_id && (!share_links || token.share_links))
                    .then(|| token.refresh_token.clone().map(|refresh| (refresh, token.scope.clone())))
                    .flatten()
            })
        };

        if let Some((refresh_token, scope)) = refresh
            && let Ok(token) = refresh_access_token(provider, &client_id, &refresh_token, &scope)
        {
            let access = token.access_token.clone();
            self.tokens.lock().map_err(|_| "OAuth token storage is unavailable".to_string())?.insert(provider, token);
            return Ok(access);
        }

        let token = authorize(provider, &client_id, share_links)?;
        let access = token.access_token.clone();
        self.tokens.lock().map_err(|_| "OAuth token storage is unavailable".to_string())?.insert(provider, token);
        Ok(access)
    }
}

fn client_id(provider: CloudProvider, request: &CloudDriveRequest) -> Result<&str, String> {
    match provider {
        CloudProvider::GoogleDrive => Ok(&request.google_client_id),
        CloudProvider::OneDrive => Ok(&request.onedrive_client_id),
    }
}

fn validate_client_id(provider: CloudProvider, client_id: &str) -> Result<String, String> {
    let client_id = client_id.trim();
    if client_id.is_empty() {
        let provider_name = match provider {
            CloudProvider::GoogleDrive => "Google Drive",
            CloudProvider::OneDrive => "OneDrive",
        };
        return Err(format!("Enter a {provider_name} OAuth client ID in File › Options › Trust Center before opening private files."));
    }
    if client_id.len() > 1024 || client_id.chars().any(char::is_control) {
        return Err("The OAuth client ID is not valid.".into());
    }
    Ok(client_id.to_string())
}

fn authorize(provider: CloudProvider, client_id: &str, share_links: bool) -> Result<OAuthToken, String> {
    let (listener4, listener6, redirect_uri) = loopback(provider)?;
    let verifier = random_url_token(32)?;
    let state = random_url_token(32)?;
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let scope = match provider {
        CloudProvider::GoogleDrive => "https://www.googleapis.com/auth/drive.readonly".to_string(),
        CloudProvider::OneDrive if share_links => "openid profile offline_access https://graph.microsoft.com/Files.ReadWrite".to_string(),
        CloudProvider::OneDrive => "openid profile offline_access https://graph.microsoft.com/Files.Read".to_string(),
    };
    let mut auth = Url::parse(match provider {
        CloudProvider::GoogleDrive => "https://accounts.google.com/o/oauth2/v2/auth",
        CloudProvider::OneDrive => "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
    })
    .map_err(|e| format!("couldn't prepare OAuth sign-in: {e}"))?;
    {
        let mut query = auth.query_pairs_mut();
        query
            .append_pair("client_id", client_id)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", &scope)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &state);
        match provider {
            CloudProvider::GoogleDrive => {
                query.append_pair("access_type", "offline").append_pair("prompt", "consent");
            }
            CloudProvider::OneDrive => {
                query.append_pair("response_mode", "query").append_pair("prompt", "select_account");
            }
        }
    }
    open::that(auth.as_str()).map_err(|e| format!("couldn't open the system browser for OAuth sign-in: {e}"))?;
    let code = wait_for_callback(&listener4, listener6.as_ref(), &state)?;
    exchange_code(provider, client_id, &redirect_uri, &code, &verifier, &scope, share_links)
}

fn loopback(provider: CloudProvider) -> Result<(TcpListener, Option<TcpListener>, String), String> {
    let listener4 = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| format!("couldn't start the local OAuth callback: {e}"))?;
    let port = listener4.local_addr().map_err(|e| format!("couldn't read the local OAuth port: {e}"))?.port();
    let listener6 = TcpListener::bind(("::1", port)).ok();
    listener4.set_nonblocking(true).map_err(|e| format!("couldn't prepare the local OAuth callback: {e}"))?;
    if let Some(listener) = &listener6 {
        listener.set_nonblocking(true).map_err(|e| format!("couldn't prepare the local OAuth callback: {e}"))?;
    }
    let redirect = match provider {
        CloudProvider::GoogleDrive => format!("http://127.0.0.1:{port}"),
        CloudProvider::OneDrive => format!("http://localhost:{port}"),
    };
    Ok((listener4, listener6, redirect))
}

fn random_url_token(bytes: usize) -> Result<String, String> {
    let mut data = vec![0u8; bytes];
    getrandom::fill(&mut data).map_err(|e| format!("couldn't create a secure OAuth request: {e}"))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(data))
}

fn wait_for_callback(listener4: &TcpListener, listener6: Option<&TcpListener>, expected_state: &str) -> Result<String, String> {
    let deadline = Instant::now() + OAUTH_TIMEOUT;
    loop {
        if let Some(result) = accept_callback(listener4, expected_state)? {
            return result;
        }
        if let Some(listener) = listener6
            && let Some(result) = accept_callback(listener, expected_state)?
        {
            return result;
        }
        if Instant::now() >= deadline {
            return Err("OAuth sign-in timed out. Try connecting again.".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn accept_callback(listener: &TcpListener, expected_state: &str) -> Result<Option<Result<String, String>>, String> {
    let (mut stream, _) = match listener.accept() {
        Ok(accepted) => accepted,
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Ok(None),
        Err(e) => return Err(format!("OAuth callback failed: {e}")),
    };
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok();
    let mut request = [0u8; 16 * 1024];
    let count = match stream.read(&mut request) {
        Ok(count) => count,
        Err(e) => return Err(format!("couldn't read the OAuth callback: {e}")),
    };
    let request = String::from_utf8_lossy(&request[..count]);
    let target = request.lines().next().and_then(|line| line.split_whitespace().nth(1)).unwrap_or("");
    let callback = match Url::parse(&format!("http://localhost{target}")) {
        Ok(url) if url.path() == "/" => url,
        _ => {
            reply_to_browser(&mut stream, false);
            return Ok(None);
        }
    };
    let values: HashMap<String, String> = callback.query_pairs().into_owned().collect();
    if values.get("state").map(String::as_str) != Some(expected_state) {
        reply_to_browser(&mut stream, false);
        return Ok(None);
    }
    if let Some(error) = values.get("error") {
        reply_to_browser(&mut stream, false);
        let detail = values.get("error_description").map(String::as_str).unwrap_or(error);
        return Ok(Some(Err(format!("OAuth sign-in was declined or failed: {}", detail.chars().take(240).collect::<String>()))));
    }
    let Some(code) = values.get("code").filter(|code| !code.is_empty()) else {
        reply_to_browser(&mut stream, false);
        return Ok(Some(Err("OAuth sign-in did not return an authorization code.".into())));
    };
    reply_to_browser(&mut stream, true);
    Ok(Some(Ok(code.clone())))
}

fn reply_to_browser(stream: &mut TcpStream, success: bool) {
    let body = if success {
        "<html><body><h2>Sign-in complete</h2><p>Return to Doc4Me.</p></body></html>"
    } else {
        "<html><body><h2>Sign-in was not completed</h2><p>Return to Doc4Me.</p></body></html>"
    };
    let response =
        format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
    let _ = stream.write_all(response.as_bytes());
}

fn exchange_code(
    provider: CloudProvider,
    client_id: &str,
    redirect_uri: &str,
    code: &str,
    verifier: &str,
    scope: &str,
    share_links: bool,
) -> Result<OAuthToken, String> {
    let endpoint = token_endpoint(provider);
    let mut fields = vec![
        ("client_id", client_id),
        ("code", code),
        ("code_verifier", verifier),
        ("grant_type", "authorization_code"),
        ("redirect_uri", redirect_uri),
    ];
    if provider == CloudProvider::OneDrive {
        fields.push(("scope", scope));
    }
    let value = post_form(endpoint, &fields)?;
    token_from_response(value, provider, client_id, scope, share_links, None)
}

fn refresh_access_token(provider: CloudProvider, client_id: &str, refresh_token: &str, scope: &str) -> Result<OAuthToken, String> {
    let mut fields = vec![("client_id", client_id), ("refresh_token", refresh_token), ("grant_type", "refresh_token")];
    if provider == CloudProvider::OneDrive {
        fields.push(("scope", scope));
    }
    let value = post_form(token_endpoint(provider), &fields)?;
    let share_links = scope.contains("Files.ReadWrite");
    token_from_response(value, provider, client_id, scope, share_links, Some(refresh_token))
}

fn token_endpoint(provider: CloudProvider) -> &'static str {
    match provider {
        CloudProvider::GoogleDrive => "https://oauth2.googleapis.com/token",
        CloudProvider::OneDrive => "https://login.microsoftonline.com/common/oauth2/v2.0/token",
    }
}

fn post_form(endpoint: &str, fields: &[(&str, &str)]) -> Result<Value, String> {
    let mut form = url::form_urlencoded::Serializer::new(String::new());
    for (key, value) in fields {
        form.append_pair(key, value);
    }
    let mut request = FetchRequest::get(endpoint, MAX_API_BYTES);
    request.body = Some(("application/x-www-form-urlencoded".into(), form.finish().into_bytes()));
    request.headers.push(("Accept".into(), "application/json".into()));
    let bytes = crate::fetch::fetch(&request).map_err(|e| format!("OAuth token request failed: {e}"))?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|e| format!("OAuth returned an unreadable response: {e}"))?;
    if let Some(message) = value.get("error_description").and_then(Value::as_str).or_else(|| value.get("error").and_then(Value::as_str)) {
        return Err(format!("OAuth token request failed: {}", message.chars().take(240).collect::<String>()));
    }
    Ok(value)
}

fn token_from_response(
    value: Value,
    provider: CloudProvider,
    client_id: &str,
    scope: &str,
    share_links: bool,
    old_refresh: Option<&str>,
) -> Result<OAuthToken, String> {
    let access_token =
        value.get("access_token").and_then(Value::as_str).filter(|token| !token.is_empty()).ok_or("OAuth did not return an access token")?;
    let refresh_token = value
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(str::to_string)
        .or_else(|| old_refresh.map(str::to_string));
    let expires = value.get("expires_in").and_then(Value::as_u64).unwrap_or(3600).clamp(60, 24 * 60 * 60);
    let granted_scope = value.get("scope").and_then(Value::as_str).unwrap_or(scope).to_string();
    let share_links = share_links || (provider == CloudProvider::OneDrive && granted_scope.contains("Files.ReadWrite"));
    Ok(OAuthToken {
        access_token: access_token.to_string(),
        refresh_token,
        expires_at: Instant::now() + Duration::from_secs(expires),
        client_id: client_id.to_string(),
        scope: granted_scope,
        share_links,
    })
}

fn open_link(manager: &Manager, request: &CloudDriveRequest, link: &str) -> CloudDriveAnswer {
    let url = parse_cloud_url(link)?;
    let provider = provider_for_url(&url).ok_or("Use a Google Drive or OneDrive document link.")?;
    match provider {
        CloudProvider::GoogleDrive => {
            let (id, resource_key) = google_id(&url)?;
            if let Ok(bytes) = google_public_download(&id, resource_key.as_deref())
                && !looks_like_html(&bytes)
            {
                let name = infer_document_name(name_hint(&url), &bytes, "GoogleDrive")?;
                return Ok(CloudDriveResponse::Document { name, bytes });
            }
            let client_id = client_id(provider, request)?;
            let token = manager.access_token(provider, client_id, false)?;
            let (name, bytes) = google_download(&token, &id, None, None, resource_key.as_deref())?;
            Ok(CloudDriveResponse::Document { name, bytes })
        }
        CloudProvider::OneDrive => {
            if let Ok(bytes) = onedrive_public_download(&url)
                && !looks_like_html(&bytes)
            {
                let name = infer_document_name(name_hint(&url), &bytes, "OneDrive")?;
                return Ok(CloudDriveResponse::Document { name, bytes });
            }
            let client_id = client_id(provider, request)?;
            let token = manager.access_token(provider, client_id, true)?;
            let (name, bytes) = onedrive_download_share(&token, url.as_str())?;
            Ok(CloudDriveResponse::Document { name, bytes })
        }
    }
}

fn parse_cloud_url(link: &str) -> Result<Url, String> {
    let link = link.trim();
    if link.len() > 8192 {
        return Err("The cloud link is too long.".into());
    }
    let has_scheme =
        link.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("https://")) || link.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("http://"));
    let normalized = if has_scheme { link.to_string() } else { format!("https://{link}") };
    let mut url = Url::parse(&normalized).map_err(|_| "Enter a valid Google Drive or OneDrive link.".to_string())?;
    if url.scheme() != "https" {
        return Err("Cloud links must use HTTPS.".into());
    }
    if !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return Err("Cloud links cannot contain a username, password, or custom port.".into());
    }
    url.set_fragment(None);
    if provider_for_url(&url).is_none() {
        return Err("Use a Google Drive or OneDrive document link.".into());
    }
    Ok(url)
}

fn provider_for_url(url: &Url) -> Option<CloudProvider> {
    let host = url.host_str()?.to_ascii_lowercase();
    if matches!(host.as_str(), "drive.google.com" | "docs.google.com") {
        Some(CloudProvider::GoogleDrive)
    } else if host == "1drv.ms" || host == "onedrive.live.com" || host.ends_with(".sharepoint.com") {
        Some(CloudProvider::OneDrive)
    } else {
        None
    }
}

fn google_id(url: &Url) -> Result<(String, Option<String>), String> {
    if url.host_str() == Some("docs.google.com") && !url.path().starts_with("/document/") {
        return Err("Doc4Me can open Google Docs documents, but not Google Sheets or Slides.".into());
    }
    let segments: Vec<_> = url.path_segments().into_iter().flatten().collect();
    let path_id = segments.windows(2).find(|pair| pair[0] == "d").map(|pair| pair[1].to_string());
    let id = path_id
        .or_else(|| url.query_pairs().find(|(key, _)| key == "id").map(|(_, value)| value.into_owned()))
        .ok_or("The Google Drive link doesn't contain a supported file ID.")?;
    if id.is_empty() || id.len() > 512 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) {
        return Err("The Google Drive link doesn't contain a supported file ID.".into());
    }
    let resource_key = url.query_pairs().find(|(key, _)| key == "resourcekey").map(|(_, value)| value.into_owned());
    Ok((id, resource_key))
}

fn google_public_download(id: &str, resource_key: Option<&str>) -> Result<Vec<u8>, String> {
    let mut url = Url::parse(&format!("https://drive.usercontent.google.com/download?id={}&export=download&authuser=0&confirm=t", query_escape(id)))
        .map_err(|e| format!("couldn't prepare the Google Drive download: {e}"))?;
    if let Some(key) = resource_key {
        url.query_pairs_mut().append_pair("resourcekey", key);
    }
    let req = FetchRequest::get(url.as_str(), MAX_DOCUMENT_BYTES);
    crate::fetch::fetch(&req)
}

fn google_files(token: &str) -> Result<Vec<CloudFile>, String> {
    let q = "trashed = false and mimeType != 'application/vnd.google-apps.folder'";
    let url = format!(
        "https://www.googleapis.com/drive/v3/files?pageSize=100&orderBy=modifiedTime%20desc&fields=files(id,name,mimeType)&q={}",
        query_escape(q)
    );
    let value = get_json(&url, token, &[])?;
    let files = value
        .get("files")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|file| {
            let id = file.get("id")?.as_str()?.to_string();
            let mime = file.get("mimeType").and_then(Value::as_str).map(str::to_string);
            let mut name = file.get("name")?.as_str()?.to_string();
            if mime.as_deref() == Some(GOOGLE_DOC) && !name.to_ascii_lowercase().ends_with(".docx") {
                name.push_str(".docx");
            }
            supported_name(&name).then_some(CloudFile { provider: CloudProvider::GoogleDrive, id, name, mime_type: mime })
        })
        .collect();
    Ok(files)
}

fn google_download(
    token: &str,
    id: &str,
    known_mime: Option<&str>,
    known_name: Option<&str>,
    resource_key: Option<&str>,
) -> Result<(String, Vec<u8>), String> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) {
        return Err("The Google Drive file ID is not valid.".into());
    }
    let (mime, name) = if let (Some(mime), Some(name)) = (known_mime, known_name) {
        (mime.to_string(), name.to_string())
    } else {
        let mut url = format!("https://www.googleapis.com/drive/v3/files/{}?fields=id,name,mimeType&supportsAllDrives=true", query_escape(id));
        if let Some(key) = resource_key {
            url.push_str("&resourceKey=");
            url.push_str(&query_escape(key));
        }
        let headers = resource_key.map(|key| vec![("X-Goog-Drive-Resource-Keys".into(), format!("{id}/{key}"))]).unwrap_or_default();
        let value = get_json(&url, token, &headers)?;
        (
            value.get("mimeType").and_then(Value::as_str).unwrap_or("").to_string(),
            value.get("name").and_then(Value::as_str).unwrap_or("GoogleDrive").to_string(),
        )
    };
    let url = if mime == GOOGLE_DOC {
        format!("https://www.googleapis.com/drive/v3/files/{}/export?mimeType={}", query_escape(id), query_escape(GOOGLE_DOCX))
    } else {
        format!("https://www.googleapis.com/drive/v3/files/{}?alt=media&supportsAllDrives=true", query_escape(id))
    };
    let mut headers = vec![("Authorization".into(), format!("Bearer {token}"))];
    if let Some(key) = resource_key {
        headers.push(("X-Goog-Drive-Resource-Keys".into(), format!("{id}/{key}")));
    }
    let bytes = get_bytes(&url, MAX_DOCUMENT_BYTES, &headers)?;
    if looks_like_html(&bytes) {
        return Err("Google Drive returned a sign-in page instead of a document.".into());
    }
    let name = infer_document_name(Some(&name), &bytes, "GoogleDrive")?;
    Ok((name, bytes))
}

fn onedrive_files(token: &str) -> Result<Vec<CloudFile>, String> {
    let url = "https://graph.microsoft.com/v1.0/me/drive/root/children?$top=100&$select=id,name,file,webUrl,lastModifiedDateTime";
    let value = get_json(url, token, &[])?;
    let files = value
        .get("value")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|file| {
            let id = file.get("id")?.as_str()?.to_string();
            let mime = file.get("file").and_then(|f| f.get("mimeType")).and_then(Value::as_str).map(str::to_string);
            let name = file.get("name")?.as_str()?.to_string();
            (file.get("file").is_some() && supported_name(&name)).then_some(CloudFile {
                provider: CloudProvider::OneDrive,
                id,
                name,
                mime_type: mime,
            })
        })
        .collect();
    Ok(files)
}

fn onedrive_download_item(token: &str, id: &str, name: &str) -> Result<(String, Vec<u8>), String> {
    if id.is_empty() || id.len() > 1024 || id.chars().any(char::is_control) {
        return Err("The OneDrive file ID is not valid.".into());
    }
    let url = format!("https://graph.microsoft.com/v1.0/me/drive/items/{}?$select=id,name,file,@microsoft.graph.downloadUrl", path_escape(id));
    let metadata = get_json(&url, token, &[])?;
    if metadata.get("file").is_none() {
        return Err("That OneDrive item isn't a document.".into());
    }
    let name = metadata.get("name").and_then(Value::as_str).unwrap_or(name);
    let bytes = microsoft_download(&metadata)?;
    let name = infer_document_name(Some(name), &bytes, "OneDrive")?;
    Ok((name, bytes))
}

fn onedrive_download_share(token: &str, link: &str) -> Result<(String, Vec<u8>), String> {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let share_id = format!("u!{}", URL_SAFE_NO_PAD.encode(link.as_bytes()));
    let encoded = path_escape(&share_id);
    let meta_url = format!("https://graph.microsoft.com/v1.0/shares/{encoded}/driveItem?$select=id,name,file,@microsoft.graph.downloadUrl");
    let headers = vec![("Authorization".into(), format!("Bearer {token}")), ("Prefer".into(), "redeemSharingLink".into())];
    let metadata = get_json(&meta_url, token, &headers[1..])?;
    if metadata.get("file").is_none() {
        return Err("That OneDrive link points to a folder, not a document.".into());
    }
    let name = metadata.get("name").and_then(Value::as_str).unwrap_or("OneDrive");
    let bytes = microsoft_download(&metadata)?;
    let name = infer_document_name(Some(name), &bytes, "OneDrive")?;
    Ok((name, bytes))
}

/// Microsoft Graph's temporary download URL avoids forwarding the OAuth bearer token through its
/// redirect to a SharePoint or OneDrive content host.
fn microsoft_download(item: &Value) -> Result<Vec<u8>, String> {
    let url = item.get("@microsoft.graph.downloadUrl").and_then(Value::as_str).ok_or("Microsoft Graph didn't return a temporary download link.")?;
    let parsed = Url::parse(url).map_err(|_| "Microsoft Graph returned an invalid download link.")?;
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    let trusted_host = host.ends_with(".sharepoint.com")
        || host.ends_with(".sharepoint-df.com")
        || host.ends_with(".sharepointonline.com")
        || host.ends_with(".1drv.com")
        || host.ends_with(".1drv.ms")
        || host == "onedrive.live.com"
        || host == "api.onedrive.com";
    if parsed.scheme() != "https" || !trusted_host || !parsed.username().is_empty() || parsed.password().is_some() || parsed.port().is_some() {
        return Err("Microsoft Graph returned an untrusted download host.".into());
    }
    get_bytes(parsed.as_str(), MAX_DOCUMENT_BYTES, &[])
}

fn onedrive_public_download(url: &Url) -> Result<Vec<u8>, String> {
    let mut direct = url.clone();
    direct.query_pairs_mut().append_pair("download", "1");
    let req = FetchRequest::get(direct.as_str(), MAX_DOCUMENT_BYTES);
    let bytes = crate::fetch::fetch(&req)?;
    if looks_like_html(&bytes) {
        return Err("The OneDrive link returned a sign-in page.".into());
    }
    Ok(bytes)
}

fn get_json(url: &str, token: &str, extra: &[(String, String)]) -> Result<Value, String> {
    let mut headers = vec![("Authorization".into(), format!("Bearer {token}")), ("Accept".into(), "application/json".into())];
    headers.extend_from_slice(extra);
    let bytes = get_bytes(url, MAX_API_BYTES, &headers)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|e| format!("cloud service returned unreadable data: {e}"))?;
    if let Some(message) = value.pointer("/error/message").and_then(Value::as_str) {
        return Err(format!("cloud service request failed: {}", message.chars().take(240).collect::<String>()));
    }
    Ok(value)
}

fn get_bytes(url: &str, max_bytes: u64, headers: &[(String, String)]) -> Result<Vec<u8>, String> {
    let mut request = FetchRequest::get(url, max_bytes);
    request.headers.extend_from_slice(headers);
    crate::fetch::fetch(&request)
}

fn supported_name(name: &str) -> bool {
    let extension = std::path::Path::new(name).extension().and_then(|ext| ext.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(
        extension.as_str(),
        "docx" | "docm" | "dotx" | "dotm" | "doc" | "dot" | "odt" | "rtf" | "txt" | "md" | "html" | "htm" | "tex" | "json" | "xml"
    )
}

fn name_hint(url: &Url) -> Option<&str> {
    url.path_segments()?.next_back().filter(|name| supported_name(name))
}

fn infer_document_name(hint: Option<&str>, bytes: &[u8], fallback: &str) -> Result<String, String> {
    if looks_like_html(bytes) {
        return Err("The cloud link returned a web page instead of a document.".into());
    }
    let mut name = hint.map(|name| name.rsplit(['/', '\\']).next().unwrap_or(name).to_string()).unwrap_or_default();
    if name.is_empty() {
        name = fallback.to_string();
    }
    if !supported_name(&name) {
        if std::path::Path::new(&name).extension().is_some() {
            return Err("That cloud file format isn't supported by Doc4Me.".into());
        }
        let extension = if bytes.starts_with(b"PK\x03\x04") {
            "docx"
        } else if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
            "doc"
        } else if bytes.starts_with(b"{\\rtf") {
            "rtf"
        } else if std::str::from_utf8(bytes).is_ok() {
            "txt"
        } else {
            return Err("Doc4Me couldn't identify a supported document in this cloud file.".into());
        };
        name.push('.');
        name.push_str(extension);
    }
    if name.chars().any(char::is_control) || name.len() > 240 {
        return Err("The cloud file has an invalid name.".into());
    }
    Ok(name)
}

fn looks_like_html(bytes: &[u8]) -> bool {
    let start = bytes.iter().take(256).copied().skip_while(u8::is_ascii_whitespace).take(24).collect::<Vec<_>>();
    let start = String::from_utf8_lossy(&start).to_ascii_lowercase();
    start.starts_with("<html") || start.starts_with("<!doctype") || start.starts_with("<head")
}

fn query_escape(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

fn path_escape(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}
