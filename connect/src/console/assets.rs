//! The console's files, built into the binary. The stylesheets, fonts,
//! icons and the api.js and toast.js modules are the Messaging Server's own
//! (server/flaq/static), so both consoles look and work alike; console.js,
//! theme.js and connect.css are the console's.

use axum::extract::Path;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

macro_rules! server {
    ($path:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../server/flaq/static/", $path))
    };
}

const CSS: &str = "text/css; charset=utf-8";
const JS: &str = "text/javascript; charset=utf-8";

const FILES: &[(&str, &[u8], &str)] = &[
    ("css/tokens.css", server!("css/tokens.css"), CSS),
    ("css/base.css", server!("css/base.css"), CSS),
    ("css/pages.css", server!("css/pages.css"), CSS),
    ("css/console.css", server!("css/console.css"), CSS),
    ("css/admin.css", server!("css/admin.css"), CSS),
    ("css/connect.css", include_bytes!("static/connect.css"), CSS),
    ("fonts/InterVariable.woff2", server!("fonts/InterVariable.woff2"), "font/woff2"),
    ("fonts/InterVariable-Italic.woff2", server!("fonts/InterVariable-Italic.woff2"), "font/woff2"),
    ("img/icon-64.png", server!("img/icon-64.png"), "image/png"),
    ("img/icon-128.png", server!("img/icon-128.png"), "image/png"),
    ("js/api.js", server!("js/api.js"), JS),
    ("js/toast.js", server!("js/toast.js"), JS),
    ("js/i18n.js", server!("js/i18n.js"), JS),
    ("js/e2e-codec.js", server!("js/e2e-codec.js"), JS),
    ("js/e2e-identity.js", server!("js/e2e-identity.js"), JS),
    ("js/reset.js", include_bytes!("static/reset.js"), JS),
    ("js/console.js", include_bytes!("static/console.js"), JS),
    ("js/theme.js", include_bytes!("static/theme.js"), JS),
];

/// The scripts whose `_()` text a page's catalog carries (catalog.rs): every
/// one but i18n.js, which only reads the catalog.
pub fn scripts() -> impl Iterator<Item = &'static str> {
    let marking = FILES.iter().filter(|(path, _, _)| path.ends_with(".js") && *path != "js/i18n.js");
    marking.filter_map(|(_, body, _)| std::str::from_utf8(body).ok())
}

pub async fn serve(Path(path): Path<String>) -> Response {
    let Some((_, body, kind)) = FILES.iter().find(|(p, _, _)| *p == path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut resp = body.to_vec().into_response();
    resp.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=3600"));
    resp
}
