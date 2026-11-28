//! Connect's HTTPS API (docs/CONNECT.md#the-gate-and-connect): what it is,
//! the records, carrying admission requests, and the invite page a link
//! opens in a browser. Served with its certificate-authority certificate.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use flaq_proto::admit::Request;
use flaq_proto::id::looks_like_id;
use flaq_proto::tls;
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto;
use hyper_util::service::TowerToHyperService;
use serde_json::json;
use tokio_rustls::TlsAcceptor;

use crate::Connect;
use crate::gates::Admitted;
use crate::names;

/// Admission requests one address may make a minute.
const MOST_ASKS: u32 = 30;

type Shared = State<Arc<Connect>>;

#[derive(Clone, Copy)]
struct Peer(IpAddr);

fn error(status: StatusCode, text: &str) -> Response {
    (status, Json(json!({"error": text}))).into_response()
}

async fn well_known(State(c): Shared) -> Response {
    let c = &c.config;
    Json(json!({"kind": "connect", "version": 1, "quic_port": c.quic_port, "operator": c.operator,
                "policy_url": c.policy_url}))
    .into_response()
}

async fn record(State(c): Shared, Path(id): Path<String>) -> Response {
    match c.store.record(&id) {
        Some((record, _)) => Json(record).into_response(),
        None => error(StatusCode::NOT_FOUND, "No server with that id is listed here."),
    }
}

static ASKS: LazyLock<Mutex<HashMap<IpAddr, (Instant, u32)>>> = LazyLock::new(Mutex::default);

fn too_many(ip: IpAddr) -> bool {
    let now = Instant::now();
    let mut asks = ASKS.lock().unwrap();
    asks.retain(|_, (since, _)| now.duration_since(*since) < Duration::from_secs(60));
    let (_, count) = asks.entry(ip).or_insert((now, 0));
    *count += 1;
    *count > MOST_ASKS
}

async fn admit(
    State(c): Shared,
    Extension(peer): Extension<Peer>,
    Path(id): Path<String>,
    body: Json<Request>,
) -> Response {
    let Json(request) = body;
    if request.id != id {
        return error(StatusCode::BAD_REQUEST, "The request is for another server.");
    }
    if too_many(peer.0) {
        return error(StatusCode::TOO_MANY_REQUESTS, "Too many attempts. Wait a minute and try again.");
    }
    match c.gates.admit(request).await {
        Admitted::Answer(sealed) => Json(sealed).into_response(),
        Admitted::Refused => error(
            StatusCode::FORBIDDEN,
            "That invite link no longer works, or this app may no longer reach the server.",
        ),
        Admitted::Offline if c.store.record(&id).is_some() => {
            (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"offline": true, "error": "That server is offline."})))
                .into_response()
        }
        Admitted::Offline => error(StatusCode::NOT_FOUND, "No server with that id is listed here."),
    }
}

const INVITE_PAGE: &str = include_str!("invite.html");

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

async fn name(State(c): Shared, Path(name): Path<String>) -> Response {
    match names::lookup(&c.store, &name) {
        Some(id) => Json(json!({"id": id})).into_response(),
        None => error(StatusCode::NOT_FOUND, "No server goes by that name here."),
    }
}

/// The invite page for a name: `https://connect.example/ana#k=…`.
async fn named(state: Shared, Path(name): Path<String>) -> Response {
    let Some(id) = names::lookup(&state.0.store, &name) else {
        return (StatusCode::NOT_FOUND, Html("No server goes by that name here.")).into_response();
    };
    invite(state, Path(id)).await
}

async fn invite(State(c): Shared, Path(id): Path<String>) -> Response {
    if !looks_like_id(&id) {
        return (StatusCode::NOT_FOUND, Html("Not a Flaq invite link.")).into_response();
    }
    let page = INVITE_PAGE
        .replace("{{id}}", &id)
        .replace("{{host}}", &escape(&c.config.host))
        .replace("{{download}}", &escape(&c.config.download_url));
    let mut resp = Html(page).into_response();
    let policy = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; base-uri 'none'";
    resp.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(policy));
    resp.headers_mut().insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    resp
}

pub fn router(connect: Arc<Connect>) -> Router {
    Router::new()
        .route("/.well-known/flaq", get(well_known))
        .route("/v1/servers/{id}", get(record))
        .route("/v1/servers/{id}/admit", post(admit))
        .route("/v1/names/{name}", get(name))
        .route("/s/{id}", get(invite))
        .route("/{name}", get(named))
        .layer(DefaultBodyLimit::max(8 * 1024))
        .with_state(connect)
}

pub async fn serve(connect: Arc<Connect>) {
    let config = tls::server(connect.config.certs[0].clone(), connect.config.key.clone_key(), &[b"http/1.1"]);
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = match tokio::net::TcpListener::bind(connect.config.https_bind).await {
        Ok(l) => l,
        Err(err) => return eprintln!("flaq-connect: can't listen on {}: {err}", connect.config.https_bind),
    };
    let app = router(connect);
    loop {
        let Ok((tcp, from)) = listener.accept().await else { continue };
        let (acceptor, app) = (acceptor.clone(), app.clone());
        tokio::spawn(async move {
            let Ok(stream) = acceptor.accept(tcp).await else { return };
            let service = TowerToHyperService::new(app.layer(Extension(Peer(canonical(from)))));
            let _ = auto::Builder::new(TokioExecutor::new()).serve_connection(TokioIo::new(stream), service).await;
        });
    }
}

fn canonical(from: SocketAddr) -> IpAddr {
    from.ip().to_canonical()
}
