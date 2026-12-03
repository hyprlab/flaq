//! The HTTP side of docs/API.md: JSON in and out, a bearer token, and
//! refusals as the server words them.

pub use reqwest::Method;
use reqwest::StatusCode;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// A request that didn't succeed: the server's own words when it gave them
/// (`{"error": "..."}`, written for a person), or what went wrong on the way.
#[derive(Clone, Debug, thiserror::Error)]
#[error("{message}")]
pub struct ApiError {
    pub status: Option<u16>,
    pub message: String,
}

impl ApiError {
    pub fn new(message: impl Into<String>) -> Self {
        Self { status: None, message: message.into() }
    }

    pub fn is(&self, status: u16) -> bool {
        self.status == Some(status)
    }
}

impl From<reqwest::Error> for ApiError {
    fn from(err: reqwest::Error) -> Self {
        let message = if err.is_connect() || err.is_timeout() {
            tr!("Cannot reach the server. Check the address and your connection.")
        } else if err.is_builder() {
            not_an_address()
        } else if err.is_decode() {
            garbled()
        } else {
            tr!("Something went wrong talking to the server: {err}", err = err)
        };
        Self { status: err.status().map(|s| s.as_u16()), message }
    }
}

impl From<crate::Refused> for ApiError {
    fn from(err: crate::Refused) -> Self {
        Self::new(err.to_string())
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

fn not_an_address() -> String {
    tr!("That is not a server address. It looks like chat.example.com.")
}

/// What a server says that isn't the JSON asked for.
fn garbled() -> String {
    tr!("The server's answer did not make sense. Is this a Flaq server?")
}

#[derive(Clone)]
pub struct Client {
    /// The address the account is known by: the server's own, or a Connect
    /// address (crate::reach), whose requests go to a bridge on loopback.
    label: String,
    /// Where requests go.
    base: String,
    token: Option<String>,
    http: reqwest::Client,
}

/// The address someone typed, as a base URL: https:// unless they said
/// otherwise, with no trailing slash.
pub fn normalize_server(input: &str) -> String {
    let trimmed = input.trim().trim_end_matches('/');
    if trimmed.contains("://") { trimmed.to_owned() } else { format!("https://{trimmed}") }
}

static USER_AGENT: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// A client builder for the servers and Connects: the extra roots, and the
/// app's language (flaq_i18n::set_language, at start), which they answer
/// their messages in when they can.
pub(crate) fn client_builder() -> reqwest::ClientBuilder {
    let language = flaq_i18n::language().replace('_', "-");
    let mut headers = reqwest::header::HeaderMap::new();
    if let Ok(value) = reqwest::header::HeaderValue::from_str(&language) {
        headers.insert(reqwest::header::ACCEPT_LANGUAGE, value);
    }
    extra_roots(reqwest::Client::builder().default_headers(headers))
}

/// Trusts the roots in the PEM file FLAQ_CONNECT_ROOTS names besides the
/// system's: for a development Connect or server with its own certificate.
fn extra_roots(mut builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    let pem = std::env::var("FLAQ_CONNECT_ROOTS").ok().and_then(|p| std::fs::read(p).ok());
    for cert in pem.and_then(|pem| reqwest::Certificate::from_pem_bundle(&pem).ok()).unwrap_or_default() {
        builder = builder.add_root_certificate(cert);
    }
    builder
}

/// What the app calls itself to servers ("Flaq-Desktop/0.2.0"), set once at
/// start; the core's own name and version until then.
pub fn set_user_agent(agent: String) {
    let _ = USER_AGENT.set(agent);
}

impl Client {
    pub fn new(server: &str, token: Option<String>) -> Self {
        let agent =
            USER_AGENT.get().cloned().unwrap_or_else(|| concat!("flaq-core/", env!("CARGO_PKG_VERSION")).into());
        let http = client_builder()
            .user_agent(agent)
            .connect_timeout(std::time::Duration::from_secs(10))
            .build()
            .expect("the HTTP client builds");
        let label = normalize_server(server);
        let base = crate::reach::base_for(&label).unwrap_or_else(|| label.clone());
        Self { label, base, token, http }
    }

    /// The address the account is known by, and saved under.
    pub fn server(&self) -> &str {
        &self.label
    }

    /// Where requests go: the server itself, or the bridge to it.
    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    pub fn with_token(&self, token: String) -> Self {
        Self { token: Some(token), ..self.clone() }
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }

    async fn send(&self, method: Method, path: &str, body: Option<&Value>) -> ApiResult<reqwest::Response> {
        let mut req = self.http.request(method, self.url(path)).header("Accept", "application/json");
        if let Some(token) = &self.token {
            req = req.bearer_auth(token);
        }
        if let Some(body) = body {
            req = req.json(body);
        }
        let resp = req.send().await?;
        if resp.status().is_success() {
            return Ok(resp);
        }
        Err(refusal(resp).await)
    }

    pub async fn call<T: DeserializeOwned>(&self, method: Method, path: &str, body: Option<&Value>) -> ApiResult<T> {
        Ok(self.send(method, path, body).await?.json().await?)
    }

    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> ApiResult<T> {
        self.call(Method::GET, path, None).await
    }

    pub async fn post<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize) -> ApiResult<T> {
        let body = serde_json::to_value(body).map_err(|e| ApiError::new(e.to_string()))?;
        self.call(Method::POST, path, Some(&body)).await
    }

    pub async fn put<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize) -> ApiResult<T> {
        let body = serde_json::to_value(body).map_err(|e| ApiError::new(e.to_string()))?;
        self.call(Method::PUT, path, Some(&body)).await
    }

    /// A request whose answer doesn't matter beyond succeeding.
    pub async fn act(&self, method: Method, path: &str, body: Option<&Value>) -> ApiResult<()> {
        self.send(method, path, body).await.map(|_| ())
    }

    pub async fn bytes(&self, path: &str) -> ApiResult<Vec<u8>> {
        Ok(self.send(Method::GET, path, None).await?.bytes().await?.to_vec())
    }

    /// A multipart POST (a file), answered with JSON.
    pub async fn upload<T: DeserializeOwned>(&self, path: &str, form: reqwest::multipart::Form) -> ApiResult<T> {
        let mut req = self.http.post(self.url(path)).header("Accept", "application/json").multipart(form);
        if let Some(token) = &self.token {
            req = req.bearer_auth(token);
        }
        let resp = req.send().await?;
        if !resp.status().is_success() {
            return Err(refusal(resp).await);
        }
        Ok(resp.json().await?)
    }
}

/// What someone typed in the address box, once its origin has answered
/// `/.well-known/flaq`: the origin to talk to, the rest of the URL (a name or
/// an invite, for a Connect), and what it is.
pub struct Probed {
    pub origin: String,
    pub path: String,
    pub fragment: Option<String>,
    pub answer: crate::models::WellKnown,
}

fn not_flaq() -> ApiError {
    if crate::reach::CONNECT {
        return ApiError::new(tr!("That is not a Flaq server or a Flaq Connect address."));
    }
    ApiError::new(tr!("That is not a Flaq server's address."))
}

/// Asks an address what it is (docs/CONNECT.md, "The addresses people type").
pub async fn probe(typed: &str) -> ApiResult<Probed> {
    let url = reqwest::Url::parse(&normalize_server(typed)).map_err(|_| ApiError::new(not_an_address()))?;
    if !matches!(url.scheme(), "https" | "http") || url.host_str().is_none() {
        return Err(ApiError::new(not_an_address()));
    }
    let origin = url.origin().ascii_serialization();
    let client = Client::new(&origin, None);
    let answer = match client.get("/.well-known/flaq").await {
        Ok(answer) => answer,
        // A server from before 2.0 has no /.well-known/flaq; it can only be
        // signed in to, since it has no sign-up for apps either.
        Err(err) if err.is(404) => match client.get("/api/v1/server").await {
            Ok(info) => crate::models::WellKnown::Server(info),
            Err(_) => return Err(not_flaq()),
        },
        // A server not set up yet says so in its own words.
        Err(err) if err.is(503) => return Err(err),
        Err(err) if err.status.is_some() || err.message == garbled() => return Err(not_flaq()),
        Err(err) => return Err(err),
    };
    let path = url.path().trim_matches('/').to_owned();
    Ok(Probed { origin, path, fragment: url.fragment().map(str::to_owned), answer })
}

#[derive(serde::Deserialize)]
struct ConsoleLink {
    url: String,
}

/// The admin console's address, signed in already when the server can hand
/// an app a link for that (POST /api/v1/admin/session, from 2.0), else its
/// sign-in page. `page` is the console page it opens at, such as `security`.
pub async fn admin_console(client: &Client, page: &str) -> String {
    match client.post::<ConsoleLink>("/api/v1/admin/session", &serde_json::json!({"page": page})).await {
        Ok(link) => link.url,
        Err(_) => format!("{}/admin", client.server()),
    }
}

async fn refusal(resp: reqwest::Response) -> ApiError {
    let status = resp.status();
    let said = resp.json::<Value>().await.ok().and_then(|v| v["error"].as_str().map(str::to_owned));
    let message = said.unwrap_or_else(|| match status {
        StatusCode::UNAUTHORIZED => tr!("You have been signed out. Sign in again."),
        StatusCode::NOT_FOUND => tr!("That is not there, or this is not a Flaq server."),
        StatusCode::TOO_MANY_REQUESTS => tr!("Too many attempts. Wait a minute and try again."),
        s => tr!("The server answered {status}.", status = s),
    });
    ApiError { status: Some(status.as_u16()), message }
}

/// Text made safe for a URL's query.
pub(crate) fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}
