//! The console's files, built into the binary. The stylesheets, fonts,
//! icons, the api.js and toast.js modules and the reset page's script are the Flaq Server's own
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
    ("ui/fonts/InterVariable.woff2", server!("ui/fonts/InterVariable.woff2"), "font/woff2"),
    ("ui/fonts/InterVariable-Italic.woff2", server!("ui/fonts/InterVariable-Italic.woff2"), "font/woff2"),
    ("img/icon-64.png", server!("img/icon-64.png"), "image/png"),
    ("img/icon-128.png", server!("img/icon-128.png"), "image/png"),
    ("js/api.js", server!("js/api.js"), JS),
    ("js/toast.js", server!("js/toast.js"), JS),
    ("js/i18n.js", server!("js/i18n.js"), JS),
    ("js/e2e-codec.js", server!("js/e2e-codec.js"), JS),
    ("js/e2e-identity.js", server!("js/e2e-identity.js"), JS),
    ("js/dom.js", server!("js/dom.js"), JS),
    ("js/e2e-form.js", server!("js/e2e-form.js"), JS),
    ("js/reset.js", server!("js/reset.js"), JS),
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

#[cfg(test)]
mod tests {
    use super::FILES;

    /// The console's own files; every other one is the Flaq Server's.
    const OWN: &[&str] = &["css/connect.css", "js/console.js", "js/theme.js"];

    /// Every file taken from the server is let into Connect's image build
    /// (Dockerfile.dockerignore), or the image doesn't build.
    #[test]
    fn the_image_build_has_every_file_from_the_server() {
        let ignore = include_str!("../../Dockerfile.dockerignore");
        let allowed: Vec<&str> = ignore.lines().filter_map(|l| l.strip_prefix("!server/flaq/static/")).collect();
        for (path, _, _) in FILES.iter().filter(|(p, _, _)| !OWN.contains(p)) {
            let let_in = allowed.iter().any(|a| path == a || path.starts_with(&format!("{a}/")));
            assert!(let_in, "connect/Dockerfile.dockerignore leaves out server/flaq/static/{path}");
        }
    }

    /// What `text` imports: each `from "..."` and bare `import "..."`.
    fn imports(text: &str) -> Vec<&str> {
        let starts = text.match_indices("from \"").chain(text.match_indices("import \""));
        starts.filter_map(|(at, word)| text[at + word.len()..].split('"').next()).collect()
    }

    /// Every module a served script imports is served too, so a shared
    /// script that gains an import can't break a console page.
    #[test]
    fn every_import_is_served() {
        for (path, body, _) in FILES.iter().filter(|(p, _, _)| p.ends_with(".js")) {
            for spec in imports(std::str::from_utf8(body).unwrap()) {
                let name = spec.trim_start_matches("/admin/static/").trim_start_matches("./");
                let wanted = if name.starts_with("js/") { name.to_owned() } else { format!("js/{name}") };
                assert!(FILES.iter().any(|(p, _, _)| *p == wanted), "{path} imports {spec}, which is not served");
            }
        }
    }
}
