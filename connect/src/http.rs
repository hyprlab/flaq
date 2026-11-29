//! Connect's HTTPS API (docs/CONNECT.md#the-gate-and-connect): what it is,
//! the records, carrying admission requests, and the invite page a link
//! opens in a browser. Served with its certificate-authority certificate,
//! each answer in the asker's language (i18n.rs).

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{DefaultBodyLimit, FromRequestParts, Path, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use flaq_i18n::tr;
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
use crate::{names, pages, stats};

/// Admission requests one address may make a minute.
const MOST_ASKS: u32 = 30;

type Shared = State<Arc<Connect>>;

#[derive(Clone, Copy)]
struct Peer(IpAddr);

/// Who is asking: the connection's address or, behind a reverse proxy the
/// operator trusts (CONNECT_TRUST_PROXY), the last address it added to
/// X-Forwarded-For.
pub struct Client(pub IpAddr);

impl FromRequestParts<Arc<Connect>> for Client {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, connect: &Arc<Connect>) -> Result<Self, Self::Rejection> {
        let peer = parts.extensions.get::<Peer>().map_or(IpAddr::from([0, 0, 0, 0]), |p| p.0);
        if !connect.config.trust_proxy {
            return Ok(Client(peer));
        }
        let forwarded = parts.headers.get_all("x-forwarded-for").iter().filter_map(|v| v.to_str().ok());
        let last = forwarded.flat_map(|v| v.split(',')).filter_map(|a| a.trim().parse::<IpAddr>().ok()).next_back();
        Ok(Client(last.map_or(peer, |ip| ip.to_canonical())))
    }
}

fn error(status: StatusCode, text: &str) -> Response {
    (status, Json(json!({"error": text}))).into_response()
}

async fn well_known(State(c): Shared, headers: axum::http::HeaderMap) -> Response {
    if let Some(listed) = listed_home(&c, &headers) {
        return listed;
    }
    let face = pages::Face::of(&c);
    Json(json!({"kind": "connect", "version": 1, "quic_port": c.config.quic_port, "operator": face.operator,
                "policy_url": face.policy_url, "home": crate::homes::home_json(&c),
                "sign_ups": crate::homes::taking(&c.store)}))
    .into_response()
}

/// At `<name>.<host>`: the server listed under that name, as the home of
/// its accounts' handles (docs/IDENTITY.md#handles), with the key its
/// record carries, which signs their passports.
fn listed_home(c: &Connect, headers: &axum::http::HeaderMap) -> Option<Response> {
    let asked = headers.get("host")?.to_str().ok()?.to_lowercase();
    let host = asked.split(':').next()?;
    let name = host.strip_suffix(&format!(".{}", c.config.host))?;
    let now = chrono::Utc::now();
    let found = names::lookup(&c.store, name)
        .and_then(|id| c.store.record(&id))
        .and_then(|(record, _)| flaq_proto::record::open(&record, &Default::default(), now).ok());
    let Some(body) = found else {
        return Some(error(StatusCode::NOT_FOUND, &tr!("No server goes by that name here now.")));
    };
    let home = json!({"domain": host, "key": body.key, "passports": true});
    Some(Json(json!({"kind": "listed", "id": body.id, "name": body.name, "home": home})).into_response())
}

async fn record(State(c): Shared, Path(id): Path<String>) -> Response {
    match c.store.record(&id) {
        Some((record, _)) => Json(record).into_response(),
        None => error(StatusCode::NOT_FOUND, &tr!("No server with that id is listed here.")),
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

async fn admit(State(c): Shared, Client(ip): Client, Path(id): Path<String>, body: Json<Request>) -> Response {
    let Json(request) = body;
    if request.id != id {
        return error(StatusCode::BAD_REQUEST, &tr!("The request is for another server."));
    }
    if too_many(ip) {
        return error(StatusCode::TOO_MANY_REQUESTS, &tr!("Too many attempts. Wait a minute and try again."));
    }
    let admitted = c.gates.admit(request).await;
    let kind = match admitted {
        Admitted::Answer(_) => stats::ADMITTED,
        Admitted::Refused => stats::REFUSED,
        Admitted::Offline => stats::OFFLINE,
    };
    stats::count(&c.store, kind);
    match admitted {
        Admitted::Answer(sealed) => Json(sealed).into_response(),
        Admitted::Refused => error(
            StatusCode::FORBIDDEN,
            &tr!("That invite link no longer works, or this app may no longer reach the server."),
        ),
        Admitted::Offline if c.store.record(&id).is_some() => {
            let error = tr!("That server is offline.");
            (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"offline": true, "error": error}))).into_response()
        }
        Admitted::Offline => error(StatusCode::NOT_FOUND, &tr!("No server with that id is listed here.")),
    }
}

async fn name(State(c): Shared, Path(name): Path<String>) -> Response {
    match names::lookup(&c.store, &name) {
        Some(id) => Json(json!({"id": id})).into_response(),
        None => error(StatusCode::NOT_FOUND, &tr!("No server goes by that name here.")),
    }
}

/// The invite page for a name: `https://connect.example/ana#k=…`.
async fn named(state: Shared, Path(name): Path<String>) -> Response {
    let Some(id) = names::lookup(&state.0.store, &name) else {
        return pages::not_found(&tr!("No server goes by that name here. Check the invite link you were given."));
    };
    invite(state, Path(id)).await
}

async fn invite(State(c): Shared, Path(id): Path<String>) -> Response {
    if !looks_like_id(&id) {
        return pages::not_found(&tr!("That is not a Flaq invite link."));
    }
    pages::invite(&pages::Face::of(&c), &id)
}

async fn home(State(c): Shared) -> Response {
    pages::home(&pages::Face::of(&c))
}

pub fn router(connect: Arc<Connect>) -> Router {
    Router::new()
        .route("/", get(home))
        .route("/.well-known/flaq", get(well_known))
        .route("/v1/servers/{id}", get(record))
        .route("/v1/servers/{id}/admit", post(admit))
        .route("/v1/names/{name}", get(name))
        .route("/s/{id}", get(invite))
        .nest("/admin", crate::console::router())
        .merge(crate::homes::router())
        .route("/{name}", get(named))
        .fallback(|| async { pages::not_found(&tr!("There is no page at this address.")) })
        .layer(DefaultBodyLimit::max(8 * 1024))
        .layer(axum::middleware::from_fn(crate::i18n::in_their_language))
        .with_state(connect)
}

pub async fn serve(connect: Arc<Connect>) {
    let config = tls::server(connect.config.certs.clone(), connect.config.key.clone_key(), &[b"http/1.1"]);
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
