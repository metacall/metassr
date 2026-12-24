use anyhow::Result;
use axum::{
    extract::{Path, Query},
    http::StatusCode,
    response::{Html, IntoResponse},
    routing::get,
};
use metassr_build::{
    rebuilder::{RebuildType, Rebuilder},
    server::renderer::page::PageRenderer,
};
use metassr_fs_analyzer::{
    dist_dir::{DistDir, PageEntry},
    DirectoryAnalyzer,
};
use metassr_utils::routes::{resolve_duplicates, DuplicateRoutesPolicy, RouteCandidate, RouteKind};
use std::{
    collections::HashMap,
    fs::read_to_string,
    path::{Path as FsPath, PathBuf},
    sync::{Arc, RwLock},
};
use tokio::sync::broadcast;
#[cfg(test)]
use tokio::sync::{mpsc, oneshot};
use tracing::{debug, error, info, warn};

use crate::RunningType;

use super::router::RouterMut;

/// How a registered page route produces its HTML body.
#[derive(Clone)]
enum PageSource {
    /// Pre-rendered HTML read from disk (SSG).
    Static(String),
    /// Renderer re-invoked on every request (SSR).
    Dynamic(Arc<PageRenderer>),
}

pub struct PagesHandler<'a, S: Clone + Send + Sync + 'static> {
    pub app: &'a mut RouterMut<S>,
    pub pages: HashMap<String, PageEntry>,
    pub dist_dir: PathBuf,
    pub running_type: RunningType,
    pub duplicate_policy: DuplicateRoutesPolicy,
    pub root_path: PathBuf,
    pub rebuilder: Option<Arc<Rebuilder>>,
    #[cfg(test)]
    rebuild_rx: Option<broadcast::Receiver<RebuildType>>,
    #[cfg(test)]
    reload_tx: Option<mpsc::UnboundedSender<Result<String, String>>>,
    #[cfg(test)]
    listener_done_tx: Option<oneshot::Sender<()>>,
}

/// A page route candidate that keeps both the manifest key (used by the
/// renderer) and the axum route (used for registration).
struct PageCandidate {
    key: String,
    route_path: String,
    entry: PageEntry,
}

impl RouteCandidate for PageCandidate {
    fn route_path(&self) -> &str {
        &self.route_path
    }

    fn file_path(&self) -> &FsPath {
        &self.entry.path
    }
}

fn render_page(
    cell: &RwLock<PageSource>,
    params: &HashMap<String, String>,
    query: &HashMap<String, String>,
    status: StatusCode,
) -> axum::response::Response {
    let source = match cell.read() {
        Ok(guard) => guard.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };

    match source {
        PageSource::Static(html) => (status, Html(html)).into_response(),
        PageSource::Dynamic(renderer) => match renderer.render_with_context(params, query) {
            Ok(html) => (status, Html(html)).into_response(),
            Err(e) => {
                error!("SSR render failed: {e:?}");
                (StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error").into_response()
            }
        },
    }
}

/// Convert a page manifest key (`#root`, `blog/$article`) to an axum route.
fn page_route(key: &str) -> String {
    match key {
        "#root" => "/".to_string(),
        route => format!("/{}", route.replace('\\', "/").replace('$', ":")),
    }
}

impl<'a, S: Clone + Send + Sync + 'static> PagesHandler<'a, S> {
    pub fn new(
        app: &'a mut RouterMut<S>,
        dist_dir: &str,
        running_type: RunningType,
        duplicate_policy: DuplicateRoutesPolicy,
        root_path: &FsPath,
    ) -> Result<Self> {
        Ok(Self {
            app,
            pages: DistDir::new(&dist_dir)?.analyze()?.pages,
            dist_dir: PathBuf::from(dist_dir),
            running_type,
            duplicate_policy,
            root_path: root_path.to_path_buf(),
            rebuilder: None,
            #[cfg(test)]
            rebuild_rx: None,
            #[cfg(test)]
            reload_tx: None,
            #[cfg(test)]
            listener_done_tx: None,
        })
    }

    pub fn with_rebuilder(mut self, rebuilder: Option<Arc<Rebuilder>>) -> Self {
        self.rebuilder = rebuilder;
        self
    }

    #[cfg(test)]
    pub fn with_rebuild_rx(mut self, rx: broadcast::Receiver<RebuildType>) -> Self {
        self.rebuild_rx = Some(rx);
        self
    }

    #[cfg(test)]
    pub fn with_reload_tx(mut self, tx: mpsc::UnboundedSender<Result<String, String>>) -> Self {
        self.reload_tx = Some(tx);
        self
    }

    #[cfg(test)]
    pub fn with_listener_done_tx(mut self, tx: oneshot::Sender<()>) -> Self {
        self.listener_done_tx = Some(tx);
        self
    }

    pub fn build(&mut self) -> Result<()> {
        let candidates: Vec<PageCandidate> = self
            .pages
            .iter()
            .map(|(key, entry)| PageCandidate {
                key: key.clone(),
                route_path: page_route(key),
                entry: entry.clone(),
            })
            .collect();

        let resolved = resolve_duplicates(
            candidates,
            self.duplicate_policy,
            RouteKind::Page,
            &self.root_path,
        )?;

        // Subscribe before loading initial SSR bundles so any rebuild emitted
        // concurrently while routes initialize is queued in `rx` rather than lost.
        let rx_opt = if matches!(self.running_type, RunningType::ServerSideRendering) {
            #[cfg(test)]
            {
                self.rebuild_rx
                    .take()
                    .or_else(|| self.rebuilder.as_ref().map(|r| r.subscribe()))
            }
            #[cfg(not(test))]
            {
                self.rebuilder.as_ref().map(|r| r.subscribe())
            }
        } else {
            None
        };

        let mut sources = HashMap::new();

        for candidate in resolved {
            let PageCandidate {
                key,
                route_path,
                entry: entries,
            } = candidate;

            let initial_source = match self.running_type {
                RunningType::StaticSiteGeneration => {
                    PageSource::Static(read_to_string(entries.path.join("index.html"))?)
                }
                RunningType::ServerSideRendering => PageSource::Dynamic(Arc::new(
                    PageRenderer::from_manifest(&self.dist_dir, &key)?,
                )),
            };

            let source_cell = Arc::new(RwLock::new(initial_source));
            sources.insert(key.clone(), Arc::clone(&source_cell));

            let cell = Arc::clone(&source_cell);
            let handler =
                move |Query(query): Query<HashMap<String, String>>,
                      Path(params): Path<HashMap<String, String>>| {
                    let cell = Arc::clone(&cell);
                    async move { render_page(&cell, &params, &query, StatusCode::OK) }
                };

            self.app.route(&route_path, get(handler));
        }

        if matches!(self.running_type, RunningType::ServerSideRendering) {
            // Share the route cell so rebuilds update both handlers.
            let missing = sources.get("_notfound").cloned();
            self.app.fallback(
                move |Query(query): Query<HashMap<String, String>>| async move {
                    match missing {
                        Some(cell) => {
                            render_page(&cell, &HashMap::new(), &query, StatusCode::NOT_FOUND)
                        }
                        None => (StatusCode::NOT_FOUND, crate::Fallback::default().to_html())
                            .into_response(),
                    }
                },
            );
        }

        if let Some(mut rx) = rx_opt {
            let sources = Arc::new(sources);
            let dist_dir = self.dist_dir.clone();
            let routes: Vec<String> = sources.keys().cloned().collect();
            #[cfg(test)]
            let reload_tx = self.reload_tx.clone();
            #[cfg(test)]
            let listener_done_tx = self.listener_done_tx.take();

            tokio::spawn(async move {
                loop {
                    let rebuild_type = match rx.recv().await {
                        Ok(event) => event,
                        Err(broadcast::error::RecvError::Lagged(skipped)) => {
                            warn!(
                                "Rebuild notification channel lagged ({skipped} events skipped); reloading SSR routes"
                            );
                            for route in &routes {
                                reload_route_renderer(
                                    &dist_dir,
                                    route,
                                    &sources,
                                    #[cfg(test)]
                                    reload_tx.as_ref(),
                                );
                            }
                            continue;
                        }
                        Err(broadcast::error::RecvError::Closed) => break,
                    };

                    let page_path = match rebuild_type {
                        RebuildType::Page(ref path) => path,
                        _ => continue,
                    };

                    let route = match find_route_for_page_path(&routes, page_path) {
                        Some(r) => r,
                        None => {
                            debug!("No route found matching page path: {page_path:?}");
                            continue;
                        }
                    };

                    reload_route_renderer(
                        &dist_dir,
                        &route,
                        &sources,
                        #[cfg(test)]
                        reload_tx.as_ref(),
                    );
                }

                #[cfg(test)]
                if let Some(tx) = listener_done_tx {
                    let _ = tx.send(());
                }
            });
        }

        Ok(())
    }
}

fn reload_route_renderer(
    dist_dir: &FsPath,
    route: &str,
    sources: &HashMap<String, Arc<RwLock<PageSource>>>,
    #[cfg(test)] reload_tx: Option<&mpsc::UnboundedSender<Result<String, String>>>,
) {
    let Some(source_cell) = sources.get(route) else {
        debug!("Route {route} not found in registered sources");
        return;
    };

    match PageRenderer::reload_from_manifest(dist_dir, route) {
        Ok(renderer) => {
            let previous_source = {
                let mut guard = match source_cell.write() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                std::mem::replace(&mut *guard, PageSource::Dynamic(Arc::new(renderer)))
            };
            drop(previous_source);
            info!("Reloaded page renderer for route: {route}");
            #[cfg(test)]
            if let Some(tx) = reload_tx {
                let _ = tx.send(Ok(route.to_string()));
            }
        }
        Err(e) => {
            error!("Failed to reload page renderer for route {route}: {e:?}");
            #[cfg(test)]
            if let Some(tx) = reload_tx {
                let _ = tx.send(Err(route.to_string()));
            }
        }
    }
}

pub(crate) fn find_route_for_page_path<'a>(
    routes: impl IntoIterator<Item = &'a String>,
    path: &FsPath,
) -> Option<String> {
    let normalized = path.to_string_lossy().replace('\\', "/");
    let after_pages = if let Some(idx) = normalized.find("src/pages/") {
        &normalized[idx + "src/pages/".len()..]
    } else if let Some(stripped) = normalized.strip_prefix("src/pages") {
        stripped.trim_start_matches('/')
    } else {
        normalized.trim_start_matches("./")
    };

    let without_ext = match after_pages.rsplit_once('.') {
        Some((base, _ext)) => base,
        None => after_pages,
    };

    let candidate = match without_ext {
        "" | "index" => "#root".to_string(),
        other => {
            if let Some(prefix) = other.strip_suffix("/index") {
                prefix.to_string()
            } else {
                other.to_string()
            }
        }
    };

    for r in routes {
        let norm_r = r.replace('\\', "/");
        if norm_r == candidate
            || (candidate != "#root" && norm_r == format!("{candidate}/index"))
            || (candidate == "#root" && (norm_r == "index" || norm_r == "#root"))
        {
            return Some(r.clone());
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{to_bytes, Body},
        http::{Request, StatusCode},
        Router,
    };
    use std::fs;
    use tower_service::Service;

    fn write_page(pages: &std::path::Path, route: &str, body: &str) {
        let page = pages.join(route);
        fs::create_dir_all(&page).unwrap();
        fs::write(page.join("index.js"), "// script").unwrap();
        fs::write(
            page.join("index.html"),
            format!("<html><body>{body}</body></html>"),
        )
        .unwrap();
    }

    #[tokio::test]
    async fn build_registers_root_and_nested_routes() {
        let tmp = tempfile::TempDir::new().unwrap();
        let dist_dir = tmp.path();
        let root_pages = dist_dir.join("pages");
        let home_page = root_pages.join("home");

        fs::create_dir_all(&home_page).unwrap();
        fs::write(root_pages.join("index.js"), "// root script").unwrap();
        fs::write(
            root_pages.join("index.html"),
            "<html><body>root</body></html>",
        )
        .unwrap();
        fs::write(home_page.join("index.js"), "// home script").unwrap();
        fs::write(
            home_page.join("index.html"),
            "<html><body>home</body></html>",
        )
        .unwrap();

        let mut router = RouterMut::from(Router::new());
        let mut handler = PagesHandler::new(
            &mut router,
            dist_dir.to_str().unwrap(),
            RunningType::StaticSiteGeneration,
            DuplicateRoutesPolicy::Error,
            dist_dir,
        )
        .unwrap();
        handler.build().unwrap();

        let mut app = router.app();

        let root_response = Service::call(
            &mut app,
            Request::builder().uri("/").body(Body::empty()).unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(root_response.status(), StatusCode::OK);
        let root_body = to_bytes(root_response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&root_body).contains("root"));

        let home_response = Service::call(
            &mut app,
            Request::builder().uri("/home").body(Body::empty()).unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(home_response.status(), StatusCode::OK);
        let home_body = to_bytes(home_response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&home_body).contains("home"));
    }

    #[tokio::test]
    async fn build_rejects_parameter_name_collision_in_error_mode() {
        let tmp = tempfile::TempDir::new().unwrap();
        let pages = tmp.path().join("pages");
        write_page(&pages, "blog/$article", "article");
        write_page(&pages, "blog/$slug", "slug");

        let mut router: RouterMut<()> = RouterMut::from(Router::new());
        let mut handler = PagesHandler::new(
            &mut router,
            tmp.path().to_str().unwrap(),
            RunningType::StaticSiteGeneration,
            DuplicateRoutesPolicy::Error,
            tmp.path(),
        )
        .unwrap();

        let error = handler
            .build()
            .expect_err("colliding parameter names must fail the build");
        let message = error.to_string();
        assert!(message.contains("$article"), "{message}");
        assert!(message.contains("$slug"), "{message}");
    }

    #[tokio::test]
    async fn build_keeps_first_parameter_route_in_warn_mode() {
        let tmp = tempfile::TempDir::new().unwrap();
        let pages = tmp.path().join("pages");
        write_page(&pages, "blog/$article", "article");
        write_page(&pages, "blog/$slug", "slug");

        let mut router = RouterMut::from(Router::new());
        let mut handler = PagesHandler::new(
            &mut router,
            tmp.path().to_str().unwrap(),
            RunningType::StaticSiteGeneration,
            DuplicateRoutesPolicy::Warn,
            tmp.path(),
        )
        .unwrap();
        handler.build().unwrap();

        let mut app = router.app();
        let response = Service::call(
            &mut app,
            Request::builder()
                .uri("/blog/hello")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        // `:article` sorts before `:slug`, so the first route is kept.
        assert!(String::from_utf8_lossy(&body).contains("article"));
    }

    #[test]
    fn test_find_route_for_page_path() {
        let routes = vec![
            "#root".to_string(),
            "about".to_string(),
            "users/$id".to_string(),
            "blog/index".to_string(),
        ];

        assert_eq!(
            find_route_for_page_path(&routes, FsPath::new("src/pages/index.tsx")),
            Some("#root".to_string())
        );
        assert_eq!(
            find_route_for_page_path(&routes, FsPath::new("src/pages/index.jsx")),
            Some("#root".to_string())
        );
        assert_eq!(
            find_route_for_page_path(&routes, FsPath::new(r"src\pages\index.tsx")),
            Some("#root".to_string())
        );
        assert_eq!(
            find_route_for_page_path(&routes, FsPath::new("src/pages/about.tsx")),
            Some("about".to_string())
        );
        assert_eq!(
            find_route_for_page_path(&routes, FsPath::new("src/pages/about/index.tsx")),
            Some("about".to_string())
        );
        assert_eq!(
            find_route_for_page_path(&routes, FsPath::new("src/pages/users/$id.tsx")),
            Some("users/$id".to_string())
        );
        assert_eq!(
            find_route_for_page_path(&routes, FsPath::new("src/pages/blog/index.tsx")),
            Some("blog/index".to_string())
        );
        assert_eq!(
            find_route_for_page_path(&routes, FsPath::new("src/components/header.tsx")),
            None
        );
        assert_eq!(
            find_route_for_page_path(&routes, FsPath::new("src/pages/contact.tsx")),
            None
        );
    }

    static METACALL_INIT: std::sync::Once = std::sync::Once::new();

    fn init_test_metacall() {
        METACALL_INIT.call_once(|| {
            if !metacall::is_initialized() {
                let destroy = metacall::initialize()
                    .expect("Failed to initialize process-global MetaCall runtime for tests");
                std::mem::forget(destroy);
            }
            // Ensure the NodeJS loader is also initialized once before parallel tests
            // call `from_single_file` / `from_memory` concurrently.
            let mut warmup = metacall::load::Handle::new();
            metacall::load::from_memory(
                metacall::load::Tag::NodeJS,
                "module.exports = {};",
                Some(&mut warmup),
            )
            .expect("Failed to warm up NodeJS loader for tests");
        });
    }

    fn write_ssr_fixture(
        dist_dir: &FsPath,
        head_src: &FsPath,
        cache_dir: &FsPath,
        routes: &[(&str, i64, &str)],
    ) {
        use metassr_build::server::manifest::{GlobalEntry, Manifest};

        let server_pages_dir = dist_dir.join("server").join("pages");
        fs::create_dir_all(&server_pages_dir).unwrap();

        let dist_info = DistDir::new(dist_dir).unwrap().analyze().unwrap();
        let global = GlobalEntry::new(head_src, cache_dir).unwrap();
        let mut manifest = Manifest::new(global);

        for &(route, render_id, marker) in routes {
            let file_stem = if route == "#root" { "root" } else { route };
            let renderer_path = server_pages_dir.join(format!("{file_stem}.js"));
            fs::write(
                &renderer_path,
                format!(
                    "function render_{render_id}(ctx) {{\n\
                     \treturn '<main>{marker}:' + ctx + '</main>';\n\
                     }}\n\
                     module.exports = {{ render_{render_id} }};\n"
                ),
            )
            .unwrap();

            let page_entry = dist_info.pages.get(route).unwrap();
            manifest.insert(route, render_id, page_entry, renderer_path);
        }

        manifest.write(dist_dir).unwrap();
    }

    fn setup_ssr_dist(root_dir: &FsPath) -> (PathBuf, PathBuf, PathBuf) {
        let dist_dir = root_dir.join("dist");
        let client_pages = dist_dir.join("pages");
        let home_pages = client_pages.join("home");
        let server_dir = dist_dir.join("server");
        let cache_dir = dist_dir.join("cache");
        let src_dir = root_dir.join("src");

        fs::create_dir_all(&home_pages).unwrap();
        fs::create_dir_all(&server_dir).unwrap();
        fs::create_dir_all(&cache_dir).unwrap();
        fs::create_dir_all(&src_dir).unwrap();

        fs::write(client_pages.join("index.js"), "// client").unwrap();
        fs::write(home_pages.join("index.js"), "// home client").unwrap();
        let head_src = src_dir.join("_head.tsx");
        fs::write(&head_src, "// head").unwrap();
        fs::write(
            server_dir.join("head.js"),
            "function render_head() { return '<title>SSR Test</title>'; }\n\
             module.exports = { render_head };\n",
        )
        .unwrap();

        (dist_dir, head_src, cache_dir)
    }

    #[tokio::test]
    async fn ssr_missing_route() {
        init_test_metacall();
        for custom in [true, false] {
            let tmp = tempfile::TempDir::new().unwrap();
            let (dist, head, cache) = setup_ssr_dist(tmp.path());
            let write_pages = |id, marker| {
                let mut routes = vec![("#root", 23901, "welcome"), ("home", 23903, "home")];
                if custom {
                    routes.push(("_notfound", id, marker));
                }
                write_ssr_fixture(&dist, &head, &cache, &routes);
            };
            if custom {
                write_page(&dist.join("pages"), "_notfound", "static");
            }
            write_pages(23902, "missing");
            let (rebuild_tx, rebuild_rx) = broadcast::channel(8);
            let (reload_tx, mut reload_rx) = mpsc::unbounded_channel();
            let mut router = RouterMut::from(Router::new());
            let mut handler = PagesHandler::new(
                &mut router,
                dist.to_str().unwrap(),
                RunningType::ServerSideRendering,
                DuplicateRoutesPolicy::Error,
                tmp.path(),
            )
            .unwrap()
            .with_rebuild_rx(rebuild_rx)
            .with_reload_tx(reload_tx);
            handler.build().unwrap();

            let mut app = router.app();
            assert_get_contains(&mut app, "/", "welcome:").await;
            if custom {
                assert_get_contains(&mut app, "/_notfound", "missing:").await;
            }
            let html = get_missing_page(&mut app).await;
            if !custom {
                assert!(html.contains("Service not found."), "{html}");
                continue;
            }

            let context = html
                .split_once("<main>missing:")
                .unwrap()
                .1
                .split_once("</main>")
                .unwrap()
                .0;
            let context: serde_json::Value = serde_json::from_str(context).unwrap();
            assert_eq!(
                context,
                serde_json::json!({"params": {}, "query": {"probe": "kept"}})
            );

            let reload = || {
                rebuild_tx
                    .send(RebuildType::Page(PathBuf::from("src/pages/_notfound.tsx")))
                    .unwrap()
            };
            write_pages(23904, "updated");
            reload();
            recv_reload(&mut reload_rx, "_notfound").await;
            assert!(get_missing_page(&mut app).await.contains("<main>updated:"));

            // Load a valid module that fails only when the fallback invokes it.
            write_pages(23905, "unused");
            fs::write(
                dist.join("server/pages/_notfound.js"),
                "function render_23905(ctx) { throw new Error('forced'); } module.exports = { render_23905 };",
            ).unwrap();
            reload();
            recv_reload(&mut reload_rx, "_notfound").await;
            let req = Request::builder()
                .uri("/unknown")
                .body(Body::empty())
                .unwrap();
            let res = Service::call(&mut app, req).await.unwrap();
            assert_eq!(res.status(), StatusCode::INTERNAL_SERVER_ERROR);
        }
    }

    async fn get_missing_page(app: &mut Router) -> String {
        let req = Request::builder()
            .uri("/unknown?probe=kept")
            .body(Body::empty())
            .unwrap();
        let res = Service::call(app, req).await.unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        assert!(!res.headers().contains_key("location"));
        let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        String::from_utf8_lossy(&body).into_owned()
    }

    async fn assert_get_contains(app: &mut Router, uri: &str, expected: &str) {
        let res = Service::call(
            app,
            Request::builder().uri(uri).body(Body::empty()).unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        let html = String::from_utf8_lossy(&body);
        assert!(
            html.contains(expected),
            "GET {uri} should contain {expected:?}, got: {html}"
        );
    }

    async fn recv_reload(
        reload_rx: &mut mpsc::UnboundedReceiver<Result<String, String>>,
        expected_route: &str,
    ) {
        let reloaded = tokio::time::timeout(std::time::Duration::from_secs(3), reload_rx.recv())
            .await
            .expect("SSR page reload timed out")
            .expect("reload channel closed unexpectedly");
        assert_eq!(reloaded, Ok(expected_route.to_string()));
    }

    async fn recv_reload_err(
        reload_rx: &mut mpsc::UnboundedReceiver<Result<String, String>>,
        expected_route: &str,
    ) {
        let reloaded = tokio::time::timeout(std::time::Duration::from_secs(3), reload_rx.recv())
            .await
            .expect("SSR page reload error timed out")
            .expect("reload channel closed unexpectedly");
        assert_eq!(reloaded, Err(expected_route.to_string()));
    }

    #[tokio::test]
    async fn rebuild_reloads_ssr_page_dynamically_without_server_restart() {
        init_test_metacall();

        let tmp = tempfile::TempDir::new().unwrap();
        let root_dir = tmp.path();
        let (dist_dir, head_src, cache_dir) = setup_ssr_dist(root_dir);

        write_ssr_fixture(
            &dist_dir,
            &head_src,
            &cache_dir,
            &[("#root", 1001, "ssr-v1"), ("home", 2001, "home-v1")],
        );

        let (rebuild_tx, rebuild_rx) = broadcast::channel(8);
        let (reload_tx, mut reload_rx) = mpsc::unbounded_channel();

        // Queue a rebuild before `build()` spawns the listener to verify startup notifications are not lost.
        rebuild_tx
            .send(RebuildType::Page(PathBuf::from("src/pages/index.tsx")))
            .unwrap();

        let mut router = RouterMut::from(Router::new());
        let mut handler = PagesHandler::new(
            &mut router,
            dist_dir.to_str().unwrap(),
            RunningType::ServerSideRendering,
            DuplicateRoutesPolicy::Error,
            root_dir,
        )
        .unwrap()
        .with_rebuild_rx(rebuild_rx)
        .with_reload_tx(reload_tx);
        handler.build().unwrap();
        recv_reload(&mut reload_rx, "#root").await;

        let mut app = router.app();
        assert_get_contains(&mut app, "/home?step=init", "home-v1:").await;
        assert_get_contains(&mut app, "/?step=1", "ssr-v1:").await;

        // Identical-content reload must succeed while initial handles remain valid.
        rebuild_tx
            .send(RebuildType::Page(PathBuf::from("src/pages/index.tsx")))
            .unwrap();
        recv_reload(&mut reload_rx, "#root").await;
        assert_get_contains(&mut app, "/?step=2", "ssr-v1:").await;

        // Updated content must appear without restarting the server.
        write_ssr_fixture(
            &dist_dir,
            &head_src,
            &cache_dir,
            &[("#root", 1002, "ssr-v2"), ("home", 2001, "home-v1")],
        );
        rebuild_tx
            .send(RebuildType::Page(PathBuf::from("src/pages/index.tsx")))
            .unwrap();
        recv_reload(&mut reload_rx, "#root").await;
        assert_get_contains(&mut app, "/?step=3", "ssr-v2:").await;

        // Concurrent HTTP requests during replacement (`ssr-v2` -> `ssr-v3`) must succeed.
        write_ssr_fixture(
            &dist_dir,
            &head_src,
            &cache_dir,
            &[("#root", 1003, "ssr-v3"), ("home", 2001, "home-v1")],
        );
        let mut req_tasks = Vec::new();
        for i in 0..8 {
            let mut app_clone = router.app();
            req_tasks.push(tokio::spawn(async move {
                let res = Service::call(
                    &mut app_clone,
                    Request::builder()
                        .uri(format!("/?concurrent={i}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
                assert_eq!(res.status(), StatusCode::OK);
                let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
                let html = String::from_utf8_lossy(&body).to_string();
                assert!(
                    html.contains("ssr-v2:") || html.contains("ssr-v3:"),
                    "unexpected concurrent response: {html}"
                );
            }));
        }
        rebuild_tx
            .send(RebuildType::Page(PathBuf::from("src/pages/index.tsx")))
            .unwrap();
        recv_reload(&mut reload_rx, "#root").await;
        for task in req_tasks {
            task.await.unwrap();
        }
        assert_get_contains(&mut app, "/?step=concurrent", "ssr-v3:").await;

        // Broken replacement must preserve the last working renderer (`ssr-v3`).
        fs::write(
            dist_dir.join("server").join("pages").join("root.js"),
            "function render_1004( { invalid syntax",
        )
        .unwrap();
        rebuild_tx
            .send(RebuildType::Page(PathBuf::from("src/pages/index.tsx")))
            .unwrap();
        recv_reload_err(&mut reload_rx, "#root").await;
        assert_get_contains(&mut app, "/?step=broken", "ssr-v3:").await;

        // Broadcast lag recovery: overflow capacity-8 channel so `RecvError::Lagged`
        // reloads healthy `#root` while preserving broken `home`.
        write_ssr_fixture(
            &dist_dir,
            &head_src,
            &cache_dir,
            &[("#root", 1005, "ssr-v4"), ("home", 2002, "home-v2")],
        );
        fs::write(
            dist_dir.join("server").join("pages").join("home.js"),
            "function render_2002( { invalid syntax",
        )
        .unwrap();
        rebuild_tx
            .send(RebuildType::Page(PathBuf::from("src/pages/index.tsx")))
            .unwrap();
        for _ in 0..9 {
            let _ = rebuild_tx.send(RebuildType::Layout);
        }
        let mut outcomes = Vec::new();
        for _ in 0..2 {
            outcomes.push(
                tokio::time::timeout(std::time::Duration::from_secs(3), reload_rx.recv())
                    .await
                    .expect("SSR lag recovery timed out")
                    .expect("reload channel closed unexpectedly"),
            );
        }
        assert!(
            outcomes.contains(&Ok("#root".to_string())),
            "got: {outcomes:?}"
        );
        assert!(
            outcomes.contains(&Err("home".to_string())),
            "got: {outcomes:?}"
        );
        assert_get_contains(&mut app, "/?step=lag", "ssr-v4:").await;
        assert_get_contains(&mut app, "/home?step=lag", "home-v1:").await;
    }

    #[test]
    fn reload_route_renderer_keeps_retained_arc_usable_until_dropped() {
        init_test_metacall();

        let tmp = tempfile::TempDir::new().unwrap();
        let root_dir = tmp.path();
        let (dist_dir, head_src, cache_dir) = setup_ssr_dist(root_dir);
        write_ssr_fixture(
            &dist_dir,
            &head_src,
            &cache_dir,
            &[("#root", 3101, "arc-v1")],
        );

        let initial = Arc::new(PageRenderer::from_manifest(&dist_dir, "#root").unwrap());
        let retained_for_request = Arc::clone(&initial);
        let weak_initial = Arc::downgrade(&initial);

        let source_cell = Arc::new(RwLock::new(PageSource::Dynamic(initial)));
        let sources = HashMap::from([("#root".to_string(), Arc::clone(&source_cell))]);

        write_ssr_fixture(
            &dist_dir,
            &head_src,
            &cache_dir,
            &[("#root", 3102, "arc-v2")],
        );
        reload_route_renderer(&dist_dir, "#root", &sources, None);

        let empty = HashMap::new();
        match &*source_cell.read().unwrap() {
            PageSource::Dynamic(renderer) => {
                let html = renderer.render_with_context(&empty, &empty).unwrap();
                assert!(html.contains("arc-v2:"), "got: {html}");
            }
            _ => panic!("expected PageSource::Dynamic after reload"),
        }

        assert!(
            weak_initial.upgrade().is_some(),
            "old PageRenderer must remain alive while an in-flight request holds its Arc"
        );
        let old_html = retained_for_request
            .render_with_context(&empty, &empty)
            .unwrap();
        assert!(old_html.contains("arc-v1:"), "got: {old_html}");

        drop(retained_for_request);
        assert!(
            weak_initial.upgrade().is_none(),
            "old PageRenderer must be dropped once the last retained Arc drops"
        );
    }

    #[tokio::test]
    async fn reload_listener_survives_manifest_errors_and_preserves_renderer() {
        init_test_metacall();

        let tmp = tempfile::TempDir::new().unwrap();
        let root_dir = tmp.path();
        let (dist_dir, head_src, cache_dir) = setup_ssr_dist(root_dir);
        write_ssr_fixture(
            &dist_dir,
            &head_src,
            &cache_dir,
            &[("#root", 3201, "manifest-v1"), ("home", 3202, "home-v1")],
        );

        let (rebuild_tx, rebuild_rx) = broadcast::channel(8);
        let (reload_tx, mut reload_rx) = mpsc::unbounded_channel();

        let mut router = RouterMut::from(Router::new());
        let mut handler = PagesHandler::new(
            &mut router,
            dist_dir.to_str().unwrap(),
            RunningType::ServerSideRendering,
            DuplicateRoutesPolicy::Error,
            root_dir,
        )
        .unwrap()
        .with_rebuild_rx(rebuild_rx)
        .with_reload_tx(reload_tx);
        handler.build().unwrap();

        let mut app = router.app();
        assert_get_contains(&mut app, "/?step=init", "manifest-v1:").await;

        // 1. Invalid manifest JSON
        fs::write(dist_dir.join("manifest.json"), "{ invalid json").unwrap();
        rebuild_tx
            .send(RebuildType::Page(PathBuf::from("src/pages/index.tsx")))
            .unwrap();
        recv_reload_err(&mut reload_rx, "#root").await;
        assert_get_contains(&mut app, "/?step=after-invalid-json", "manifest-v1:").await;

        // 2. Missing manifest file
        fs::remove_file(dist_dir.join("manifest.json")).unwrap();
        rebuild_tx
            .send(RebuildType::Page(PathBuf::from("src/pages/index.tsx")))
            .unwrap();
        recv_reload_err(&mut reload_rx, "#root").await;
        assert_get_contains(&mut app, "/?step=after-missing-manifest", "manifest-v1:").await;

        // 3. Missing route entry in manifest
        write_ssr_fixture(
            &dist_dir,
            &head_src,
            &cache_dir,
            &[("home", 3202, "home-v1")],
        );
        rebuild_tx
            .send(RebuildType::Page(PathBuf::from("src/pages/index.tsx")))
            .unwrap();
        recv_reload_err(&mut reload_rx, "#root").await;
        assert_get_contains(&mut app, "/?step=after-missing-route", "manifest-v1:").await;

        // 4. Listener still recovers on subsequent valid rebuild
        write_ssr_fixture(
            &dist_dir,
            &head_src,
            &cache_dir,
            &[("#root", 3203, "manifest-v2"), ("home", 3202, "home-v1")],
        );
        rebuild_tx
            .send(RebuildType::Page(PathBuf::from("src/pages/index.tsx")))
            .unwrap();
        recv_reload(&mut reload_rx, "#root").await;
        assert_get_contains(&mut app, "/?step=recovered", "manifest-v2:").await;
    }

    #[tokio::test]
    async fn with_rebuilder_subscribes_and_survives_build_error_and_shutdown() {
        use metassr_build::server::BuildingType;

        init_test_metacall();

        let tmp = tempfile::TempDir::new().unwrap();
        let root_dir = tmp.path();
        let (dist_dir, head_src, cache_dir) = setup_ssr_dist(root_dir);
        write_ssr_fixture(
            &dist_dir,
            &head_src,
            &cache_dir,
            &[("#root", 3301, "rebuilder-v1"), ("home", 3302, "home-v1")],
        );

        let rebuilder = Arc::new(
            Rebuilder::new(
                root_dir.to_path_buf(),
                BuildingType::ServerSideRendering,
                dist_dir.clone(),
            )
            .unwrap(),
        );

        let (done_tx, mut done_rx) = oneshot::channel();
        let mut router = RouterMut::from(Router::new());
        let mut handler = PagesHandler::new(
            &mut router,
            dist_dir.to_str().unwrap(),
            RunningType::ServerSideRendering,
            DuplicateRoutesPolicy::Error,
            root_dir,
        )
        .unwrap()
        .with_rebuilder(Some(Arc::clone(&rebuilder)))
        .with_listener_done_tx(done_tx);
        handler.build().unwrap();
        drop(handler);

        // Trigger a real Rebuilder::rebuild() failure so it emits RebuildType::BuildError
        // through the production Rebuilder::subscribe() channel.
        assert!(rebuilder
            .rebuild(RebuildType::Page(PathBuf::from("src/pages/index.tsx")))
            .is_err());

        let mut app = router.app();
        assert_get_contains(&mut app, "/?step=after-build-err", "rebuilder-v1:").await;
        assert!(
            matches!(done_rx.try_recv(), Err(oneshot::error::TryRecvError::Empty)),
            "listener must stay alive after RebuildType::BuildError"
        );

        // Dropping Rebuilder closes the broadcast sender (`RecvError::Closed`).
        drop(rebuilder);
        tokio::time::timeout(std::time::Duration::from_secs(3), done_rx)
            .await
            .expect("listener shutdown timed out")
            .expect("listener done signal dropped before exit");
        assert_get_contains(&mut app, "/?step=after-close", "rebuilder-v1:").await;
    }
}
