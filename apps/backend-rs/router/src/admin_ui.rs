//! The admin screen's files (`apps/ai-router-admin`, built with Vite), served
//! from the directory the configuration names (`admin_ui_dir`), under `/ui/`.
//!
//! The files need no token: they are the program, not what the router holds,
//! and the page asks for the admin's token before it calls anything under
//! `/admin/...`, which the token layer guards (`admin`). With no
//! `admin_ui_dir` the router serves no screen at all.
//!
//! The page is held to a policy that lets it run its own scripts and nothing
//! else's ([`CONTENT_SECURITY_POLICY`]; the build writes no inline script, as
//! the web app's does not: spa-csp-2026-10-05.md), and nothing outside the
//! directory can be reached ([`resolve`]).

use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::Router;
use std::path::{Component, PathBuf};
use std::sync::Arc;

/// What the screen may load: its own scripts, styles, images and fonts, and
/// call its own origin. Styles may be inline (a component's computed
/// values), scripts never.
pub const CONTENT_SECURITY_POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// The most one file may be: far above a built screen's largest script.
const MAX_FILE_BYTES: u64 = 32 << 20;

/// The routes of the screen, with nothing to serve without a directory.
pub fn routes(dir: Option<PathBuf>) -> Router {
    let Some(dir) = dir else {
        return Router::new();
    };
    Router::new()
        .route("/", get(|| async { Redirect::temporary("/ui/") }))
        .merge(spa_routes("/ui", "admin_ui_dir", dir))
}

/// The routes of the beta screen (`/beta/`), with nothing to serve without a directory.
pub fn beta_routes(dir: Option<PathBuf>) -> Router {
    let Some(dir) = dir else {
        return Router::new();
    };
    spa_routes("/beta", "admin_ui_beta_dir", dir)
}

fn spa_routes(prefix: &str, setting: &str, dir: PathBuf) -> Router {
    // The directory as the file names it: the setup publishes a new build by
    // pointing a link (`current`) at a new directory, so each request looks at
    // where it leads now (`serve`), and the router need not be restarted.
    let trailing = format!("{prefix}/");
    if !dir.join("index.html").is_file() {
        tracing::warn!(dir = %dir.display(), "{setting} has no index.html: {trailing} will answer not found until the screen is built there");
    }
    let root = Arc::new(dir);
    let redirect = trailing.clone();
    Router::new()
        .route(prefix, get(move || async move { Redirect::temporary(&redirect) }))
        .route(&trailing, get(index))
        .route(&format!("{prefix}/*path"), get(file))
        .with_state(root)
}

async fn index(State(root): State<Arc<PathBuf>>) -> Response {
    serve(&root, "index.html").await
}

async fn file(State(root): State<Arc<PathBuf>>, Path(path): Path<String>) -> Response {
    let last = path.rsplit('/').next().unwrap_or_default();
    let served = serve(&root, &path).await;
    // A place of the screen (`/ui/tokens`) is the page itself; a missing file
    // (`/ui/assets/x.js`) is not found.
    if served.status() == StatusCode::NOT_FOUND && !last.contains('.') {
        return serve(&root, "index.html").await;
    }
    served
}

/// The file `relative` names under `root`, if it is a file inside it: no
/// `..`, no hidden name, no link that leaves the directory.
fn resolve(root: &std::path::Path, relative: &str) -> Option<PathBuf> {
    let mut path = root.to_path_buf();
    for part in relative.split('/').filter(|part| !part.is_empty()) {
        let component = std::path::Path::new(part).components().next();
        if part.starts_with('.') || part.contains(['\\', '\0']) || !matches!(component, Some(Component::Normal(_))) {
            return None;
        }
        path.push(part);
    }
    let real = std::fs::canonicalize(&path).ok()?;
    (real.starts_with(root) && real.is_file()).then_some(real)
}

async fn serve(root: &Arc<PathBuf>, relative: &str) -> Response {
    let (root, relative) = (root.clone(), relative.to_string());
    let found = tokio::task::spawn_blocking(move || {
        // The directory as it is now: a link inside it that leads out is found by
        // comparing with this (`resolve`).
        let root = std::fs::canonicalize(&*root).ok()?;
        let path = resolve(&root, &relative)?;
        let size = std::fs::metadata(&path).ok()?.len();
        (size <= MAX_FILE_BYTES).then(|| std::fs::read(&path).ok().map(|bytes| (path, bytes)))?
    })
    .await
    .ok()
    .flatten();
    let Some((path, bytes)) = found else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    // Vite names a built file by its content under `assets/`: it never changes.
    let hashed = path.parent().and_then(|parent| parent.file_name()).is_some_and(|parent| parent == "assets");
    let mut response = (StatusCode::OK, bytes).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type(name)));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(if hashed { "public, max-age=31536000, immutable" } else { "no-cache" }));
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(CONTENT_SECURITY_POLICY));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    response
}

/// What a built screen holds. A name this does not know is sent as plain
/// bytes, which `nosniff` keeps a browser from taking for a page.
fn content_type(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).as_deref() {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Env;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    struct Screen {
        dir: PathBuf,
        app: Router,
        outside: PathBuf,
    }

    impl Screen {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("ai-router-ui-{}", uuid::Uuid::new_v4()));
            let outside = dir.join("outside.txt");
            let ui = dir.join("dist");
            std::fs::create_dir_all(ui.join("assets")).unwrap();
            std::fs::write(ui.join("index.html"), "<!doctype html><title>AI-Router</title><script type=\"module\" src=\"/ui/assets/app-1.js\"></script>").unwrap();
            std::fs::write(ui.join("assets/app-1.js"), "console.log(1)").unwrap();
            std::fs::write(ui.join("assets/app-1.css"), "body{}").unwrap();
            std::fs::write(ui.join(".secret"), "hidden").unwrap();
            std::fs::write(&outside, "outside").unwrap();
            std::os::unix::fs::symlink(&outside, ui.join("link.txt")).unwrap();
            let env = Env::new(serde_json::json!([]));
            let app = crate::api::router(env.state.clone()).merge(routes(Some(ui)));
            Self { dir, app, outside }
        }

        async fn get(&self, path: &str) -> (StatusCode, axum::http::HeaderMap, String) {
            let response = self.app.clone().oneshot(Request::builder().uri(path).body(Body::empty()).unwrap()).await.unwrap();
            let (parts, body) = response.into_parts();
            let bytes = axum::body::to_bytes(body, 1 << 20).await.unwrap();
            (parts.status, parts.headers, String::from_utf8_lossy(&bytes).into_owned())
        }
    }

    impl Drop for Screen {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// The files need no token, carry the policy, and a built file never
    /// changes while the page does.
    #[tokio::test]
    async fn the_screen_is_served_without_a_token_under_its_policy() {
        let screen = Screen::new();
        let (status, headers, body) = screen.get("/ui/").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("AI-Router"));
        assert_eq!(headers[header::CONTENT_TYPE], "text/html; charset=utf-8");
        assert_eq!(headers[header::CACHE_CONTROL], "no-cache");
        let policy = headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap().to_string();
        assert!(policy.contains("script-src 'self';") && !policy.contains("script-src 'self' 'unsafe"), "{policy}");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY");

        let (status, headers, _) = screen.get("/ui/assets/app-1.js").await;
        assert_eq!((status, headers[header::CONTENT_TYPE].to_str().unwrap()), (StatusCode::OK, "text/javascript; charset=utf-8"));
        assert!(headers[header::CACHE_CONTROL].to_str().unwrap().contains("immutable"));
        assert_eq!(screen.get("/ui/assets/app-1.css").await.1[header::CONTENT_TYPE], "text/css; charset=utf-8");
        assert_eq!(screen.get("/ui/index.html").await.0, StatusCode::OK);
        let (status, headers, _) = screen.get("/").await;
        assert_eq!((status, headers[header::LOCATION].to_str().unwrap()), (StatusCode::TEMPORARY_REDIRECT, "/ui/"));
        assert_eq!(screen.get("/ui").await.0, StatusCode::TEMPORARY_REDIRECT);
    }

    /// A place of the screen is the page; a file that is not there is not found.
    #[tokio::test]
    async fn a_place_of_the_screen_is_the_page_and_a_missing_file_is_not_found() {
        let screen = Screen::new();
        let (status, _, body) = screen.get("/ui/tokens").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("AI-Router"), "the page, for the screen's own routing");
        assert_eq!(screen.get("/ui/a/b").await.0, StatusCode::OK);
        assert_eq!(screen.get("/ui/assets/missing.js").await.0, StatusCode::NOT_FOUND);
        assert_eq!(screen.get("/ui/missing.png").await.0, StatusCode::NOT_FOUND);
    }

    /// Nothing outside the directory, no hidden file and no link out of it.
    #[tokio::test]
    async fn nothing_outside_the_directory_is_reached() {
        let screen = Screen::new();
        for path in ["/ui/../outside.txt", "/ui/%2e%2e/outside.txt", "/ui/..%2foutside.txt", "/ui/assets/..%2f..%2foutside.txt", "/ui/assets/../../outside.txt", "/ui/.secret", "/ui/assets/%2e%2e%2f.secret", "/ui/link.txt", "/ui/%5c..%5coutside.txt"] {
            let (status, _, body) = screen.get(path).await;
            assert!(!body.contains("outside") && !body.contains("hidden"), "{path} gave a file from outside");
            assert!(status == StatusCode::NOT_FOUND || body.contains("AI-Router"), "{path} {status}");
        }
        assert!(screen.outside.is_file());
        assert_eq!(screen.get("/ui/link.txt").await.0, StatusCode::NOT_FOUND, "a link that leaves the directory is not followed");
    }

    /// The setup publishes a new build by pointing a link at a new directory and
    /// removing the old one: the next request is served from the new one, with
    /// the router running as it was.
    #[tokio::test]
    async fn a_build_published_by_moving_a_link_is_served_without_a_restart() {
        let dir = std::env::temp_dir().join(format!("ai-router-ui-link-{}", uuid::Uuid::new_v4()));
        for (name, text) in [("site.one", "first"), ("site.two", "second")] {
            std::fs::create_dir_all(dir.join(name)).unwrap();
            std::fs::write(dir.join(name).join("index.html"), format!("<title>{text}</title>")).unwrap();
        }
        let current = dir.join("current");
        std::os::unix::fs::symlink(dir.join("site.one"), &current).unwrap();
        let env = Env::new(serde_json::json!([]));
        let app = crate::api::router(env.state.clone()).merge(routes(Some(current.clone())));
        let get = |app: Router| async move {
            let response = app.oneshot(Request::builder().uri("/ui/").body(Body::empty()).unwrap()).await.unwrap();
            let status = response.status();
            (status, String::from_utf8_lossy(&axum::body::to_bytes(response.into_body(), 1 << 20).await.unwrap()).into_owned())
        };
        assert_eq!(get(app.clone()).await, (StatusCode::OK, "<title>first</title>".to_string()));
        std::os::unix::fs::symlink(dir.join("site.two"), dir.join("current.new")).unwrap();
        std::fs::rename(dir.join("current.new"), &current).unwrap();
        std::fs::remove_dir_all(dir.join("site.one")).unwrap();
        assert_eq!(get(app).await, (StatusCode::OK, "<title>second</title>".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The files are public; what the router holds is not, and with no
    /// directory there is no screen.
    #[tokio::test]
    async fn the_admin_api_stays_behind_its_token_and_no_directory_means_no_screen() {
        let screen = Screen::new();
        assert_eq!(screen.get("/admin/tokens").await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(screen.get("/v1/capabilities").await.0, StatusCode::UNAUTHORIZED);
        let env = Env::new(serde_json::json!([]));
        let app = crate::api::router(env.state.clone()).merge(routes(None));
        let response = app.oneshot(Request::builder().uri("/ui/").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "no screen, and a path the router does not have asks for a token");
    }

    #[test]
    fn what_a_built_screen_holds_has_a_type() {
        for (name, kind) in [("a.js", "text/javascript; charset=utf-8"), ("a.css", "text/css; charset=utf-8"), ("a.svg", "image/svg+xml"), ("A.PNG", "image/png"), ("a.woff2", "font/woff2"), ("a.bin", "application/octet-stream"), ("noext", "application/octet-stream")] {
            assert_eq!(content_type(name), kind, "{name}");
        }
    }

    #[tokio::test]
    async fn beta_screen_is_served_under_beta_independently_of_ui() {
        let dir = std::env::temp_dir().join(format!("ai-router-beta-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("index.html"), "<!doctype html><title>Beta</title>").unwrap();
        std::fs::write(dir.join("assets/beta-1.js"), "console.log('beta');").unwrap();
        let app = beta_routes(Some(dir.clone()));

        let res = app.clone().oneshot(Request::builder().uri("/beta").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!((res.status(), res.headers()[header::LOCATION].to_str().unwrap()), (StatusCode::TEMPORARY_REDIRECT, "/beta/"));

        let res = app.clone().oneshot(Request::builder().uri("/beta/").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers()[header::CONTENT_SECURITY_POLICY], CONTENT_SECURITY_POLICY);

        let res = app.clone().oneshot(Request::builder().uri("/beta/engines").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let res = app.clone().oneshot(Request::builder().uri("/beta/assets/beta-1.js").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let res = app.oneshot(Request::builder().uri("/beta/assets/missing.js").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
