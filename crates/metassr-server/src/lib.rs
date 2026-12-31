mod fallback;
mod handler;
mod layers;
pub mod live_reload;
mod router;

use fallback::Fallback;
use handler::PagesHandler;
use layers::tracing::{LayerSetup, TracingLayer, TracingLayerOptions};

use anyhow::Result;
use axum::routing::get;
use axum::{
    http::StatusCode,
    response::{IntoResponse, Redirect},
    Router,
};
use live_reload::LiveReloadServer;
use metassr_build::rebuilder::Rebuilder;
use router::RouterMut;
use socket2::{Domain, Protocol, Socket, Type};
use std::{
    io::{Error, ErrorKind},
    net::{IpAddr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::net::TcpListener;
use tower_http::services::ServeDir;
use tracing::{debug, info, warn};

use crate::live_reload::inject_live_reload_script;

#[derive(Debug, Clone, Copy)]
pub enum ServerMode {
    Development,
    Production,
}

impl std::fmt::Display for ServerMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::Development => write!(f, "development"),
            Self::Production => write!(f, "production"),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum RunningType {
    StaticSiteGeneration,
    ServerSideRendering,
}

impl std::fmt::Display for RunningType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StaticSiteGeneration => write!(f, "SSG"),
            Self::ServerSideRendering => write!(f, "SSR"),
        }
    }
}

pub struct ServerConfigs {
    pub port: u16,
    pub ws_port: u16,
    pub _enable_http_logging: bool,
    pub root_path: PathBuf,
    /// Directory that `build` / `dev` wrote (default `dist`).
    pub out_dir: PathBuf,
    pub running_type: RunningType,
    pub mode: ServerMode,
    pub rebuilder: Option<Arc<Rebuilder>>,
}

pub struct Server {
    configs: ServerConfigs,
}

impl Server {
    pub fn new(configs: ServerConfigs) -> Self {
        Self { configs }
    }

    pub async fn run(&self) -> Result<()> {
        let listener = match self.configs.mode {
            ServerMode::Development => bind_http_listener_with_fallback(self.configs.port).await?,
            ServerMode::Production => bind_listener(self.configs.port).await?,
        };

        let static_dir = format!("{}/static", self.configs.root_path.to_str().unwrap());
        let dist_dir = resolve_dist_dir(&self.configs.root_path, &self.configs.out_dir);
        let dist_dir_str = dist_dir.to_string_lossy().into_owned();
        let notfound_page = Box::new(
            dist_dir
                .join("pages")
                .join("_notfound")
                .join("index.html")
                .to_string_lossy()
                .into_owned(),
        );

        let mut base_router = static_router(Path::new(&static_dir), &dist_dir);

        if let ServerMode::Production = self.configs.mode {
            base_router = base_router.layer(axum::middleware::from_fn(deny_sourcemaps));
        }

        if let ServerMode::Development = self.configs.mode {
            debug!("Configuring server for development mode");

            // Bind the WebSocket listener first so the live-reload script gets
            // the port that was actually bound (fallback or ephemeral).
            let ws_listener = bind_http_listener_with_fallback(self.configs.ws_port)
                .await
                .map_err(|e| anyhow::anyhow!("WebSocket bind error: {}", e))?;
            let ws_addr = ws_listener.local_addr()?;
            debug!("WebSocket server listening on {:?}", ws_addr);

            // Inject the bound ws_port into the live-reload script at runtime
            let live_reload_script = include_str!("scripts/live-reload.js")
                .replace("__WS_PORT__", &ws_addr.port().to_string());
            base_router = base_router.route(
                "/livereload/script.js",
                get(move || {
                    let script = live_reload_script.clone();
                    async move {
                        debug!("Serving live-reload.js");
                        axum::response::Response::builder()
                            .header("Content-Type", "application/javascript")
                            .body(script)
                            .unwrap()
                    }
                }),
            );
            // Apply live reload middleware
            base_router = base_router.layer(axum::middleware::from_fn(inject_live_reload_script));

            // Start the WebSocket server for live reload
            if let Some(rebuilder) = self.configs.rebuilder.clone() {
                tokio::spawn(async move {
                    while let Ok((stream, _)) = ws_listener.accept().await {
                        let live_reload =
                            LiveReloadServer::new(rebuilder.subscribe(), rebuilder.last_errors());
                        // live_reload.handle_connection(socket).await;
                        tokio::spawn(live_reload.handle_connection(stream));
                    }
                });
            }
        }

        let mut app = RouterMut::from(base_router);

        match self.configs.running_type {
            RunningType::StaticSiteGeneration => {
                let fallback = move || async {
                    (
                        StatusCode::NOT_FOUND,
                        match Path::new(&*notfound_page).exists() {
                            true => Fallback::from_file(PathBuf::from(*notfound_page)).unwrap(),
                            false => Fallback::default(),
                        }
                        .to_html(),
                    )
                };
                app.fallback(fallback);
            }
            RunningType::ServerSideRendering => {
                app.fallback(|| async { Redirect::to("/_notfound") })
            }
        }

        // Register API routes from ./src/api/ directory
        // This scans for .js files and registers GET/POST handlers
        let duplicate_policy = match self.configs.mode {
            ServerMode::Development => metassr_api_handler::DuplicateRoutesPolicy::Warn,
            ServerMode::Production => metassr_api_handler::DuplicateRoutesPolicy::Error,
        };
        let src_path = self.configs.root_path.join("src");
        if src_path.join("api").exists() {
            match metassr_api_handler::register_api_routes(
                app.app(),
                &self.configs.root_path,
                duplicate_policy,
            )
            .await
            {
                Ok((router_with_api, Some(api_routes))) => {
                    app = RouterMut::from(router_with_api);
                    // In dev mode, hand the routes to the rebuilder so edits to
                    // src/api scripts are hot-reloaded.
                    if let Some(rebuilder) = &self.configs.rebuilder {
                        rebuilder.set_api_routes(api_routes);
                    }
                    info!("API routes registered successfully");
                }
                Ok((router_with_api, None)) => {
                    app = RouterMut::from(router_with_api);
                    debug!("API routes registered (none loaded)");
                }
                Err(e) => {
                    return Err(
                        e.context("Failed to register API routes: refusing to start the server")
                    );
                }
            }
        }

        PagesHandler::new(
            &mut app,
            &dist_dir_str,
            self.configs.running_type,
            duplicate_policy,
            &self.configs.root_path,
        )?
        .with_rebuilder(self.configs.rebuilder.clone())
        .build()?;

        // Apply middleware again after PagesHandler to catch dynamic HTML
        if let ServerMode::Development = self.configs.mode {
            debug!("Applying live reload middleware after PagesHandler");
            app = RouterMut::from(
                app.app()
                    .layer(axum::middleware::from_fn(inject_live_reload_script)),
            );
        }

        TracingLayer::setup(
            TracingLayerOptions {
                enable_http_logging: self.configs._enable_http_logging,
                // mode: self.configs.mode,
            },
            &mut app,
        );

        info!(
            message = format!("Listening on http://{}", listener.local_addr()?),
            mode = self.configs.mode.to_string()
        );

        axum::serve(listener, app.app()).await?;
        Ok(())
    }
}

/// Resolve the build output directory relative to the project root.
/// Absolute `out_dir` values are used as-is.
pub fn resolve_dist_dir(root_path: &Path, out_dir: &Path) -> PathBuf {
    if out_dir.is_absolute() {
        out_dir.to_path_buf()
    } else {
        root_path.join(out_dir)
    }
}

fn static_router(static_dir: &Path, dist_dir: &Path) -> Router {
    use metassr_utils::routes::CLIENT_ASSET_PREFIX;

    Router::new()
        .nest_service("/static", ServeDir::new(static_dir))
        .nest_service(CLIENT_ASSET_PREFIX, ServeDir::new(dist_dir.join("pages")))
}

async fn deny_sourcemaps(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    if req.uri().path().ends_with(".map") {
        return StatusCode::NOT_FOUND.into_response();
    }
    next.run(req).await
}

async fn bind_listener(port: u16) -> std::result::Result<TcpListener, Error> {
    let socket = Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP))?;

    socket.set_only_v6(false)?;

    #[cfg(unix)]
    socket.set_reuse_address(true)?;

    let address = SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), port);

    socket.bind(&address.into())?;
    socket.listen(1024)?;
    socket.set_nonblocking(true)?;

    let std_listener: std::net::TcpListener = socket.into();

    TcpListener::from_std(std_listener)
}

async fn bind_http_listener_with_fallback(start_port: u16) -> Result<TcpListener> {
    let mut port = start_port;

    loop {
        match bind_listener(port).await {
            Ok(listener) => return Ok(listener),
            Err(error) if error.kind() == ErrorKind::AddrInUse => {
                let next_port = port.checked_add(1).ok_or_else(|| {
                    anyhow::anyhow!(
                        "HTTP port {port} is already in use and no higher port is available"
                    )
                })?;

                warn!("HTTP port {port} is already in use; trying port {next_port}");
                port = next_port;
            }
            Err(error) => return Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{bind_http_listener_with_fallback, bind_listener, resolve_dist_dir, static_router};
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use std::path::{Path, PathBuf};
    use std::{fs, io::ErrorKind};
    use tokio::net::{TcpListener, TcpStream};
    use tower_service::Service;

    #[test]
    fn resolve_dist_dir_joins_relative_out_dir_to_the_project_root() {
        let root = PathBuf::from("/project");
        assert_eq!(
            resolve_dist_dir(&root, Path::new("dist")),
            root.join("dist")
        );
        assert_eq!(
            resolve_dist_dir(&root, Path::new("custom-out")),
            root.join("custom-out")
        );
    }

    #[test]
    fn resolve_dist_dir_keeps_an_absolute_out_dir() {
        let root = PathBuf::from("/project");
        let absolute = if cfg!(windows) {
            PathBuf::from(r"D:\builds\app")
        } else {
            PathBuf::from("/var/app/out")
        };

        assert_eq!(resolve_dist_dir(&root, &absolute), absolute);
    }

    async fn unused_port() -> u16 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        listener.local_addr().unwrap().port()
    }

    /// Regression for #272: `start` must serve the same custom output directory
    /// that `build` wrote. A leftover `dist/` must not win.
    #[tokio::test]
    async fn start_serves_pages_from_the_same_custom_out_dir() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path();

        let stale_pages = root.join("dist").join("pages");
        fs::create_dir_all(&stale_pages).unwrap();
        fs::write(stale_pages.join("index.js"), "stale bundle").unwrap();
        fs::write(
            stale_pages.join("index.html"),
            "<html>stale dist home</html>",
        )
        .unwrap();

        let pages_dir = root.join("custom-out").join("pages");
        fs::create_dir_all(&pages_dir).unwrap();
        fs::write(pages_dir.join("index.js"), "client bundle").unwrap();
        fs::write(pages_dir.join("index.html"), "<html>custom-out home</html>").unwrap();

        let port = unused_port().await;
        let server = super::Server::new(super::ServerConfigs {
            port,
            ws_port: 0,
            _enable_http_logging: false,
            root_path: root.to_path_buf(),
            out_dir: PathBuf::from("custom-out"),
            running_type: super::RunningType::StaticSiteGeneration,
            mode: super::ServerMode::Production,
            rebuilder: None,
        });

        let handle = tokio::spawn(async move { server.run().await });

        let mut response = None;
        for _ in 0..50 {
            if let Ok(body) = http_get(port, "/").await {
                response = Some(body);
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }

        handle.abort();
        let response = response.expect("server did not start or did not serve the custom out dir");
        assert!(
            response.starts_with("HTTP/1.1 200"),
            "expected 200 from custom-out, got: {response}"
        );
        assert!(
            response.contains("custom-out home"),
            "start should read pages from custom-out, got: {response}"
        );
        assert!(
            !response.contains("stale dist home"),
            "start should not serve a leftover dist/, got: {response}"
        );
    }

    async fn http_get(port: u16, path: &str) -> Result<String, std::io::Error> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let mut stream = TcpStream::connect(("127.0.0.1", port)).await?;
        let request =
            format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).await?;
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await?;
        Ok(String::from_utf8_lossy(&buf).into_owned())
    }

    #[tokio::test]
    async fn serves_client_bundles_from_a_custom_out_dir() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path();
        let static_dir = root.join("static");
        let dist_dir = root.join("custom-out");
        let pages_dir = dist_dir.join("pages");

        fs::create_dir_all(&pages_dir).unwrap();
        fs::write(pages_dir.join("index.js"), "client bundle").unwrap();

        let mut app = static_router(&static_dir, &dist_dir);

        let response = Service::call(
            &mut app,
            Request::builder()
                .uri("/_metassr/pages/index.js")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn serves_client_bundles_but_not_internal_dist_files() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path();
        let static_dir = root.join("static");
        let dist_dir = root.join("dist");
        let pages_dir = dist_dir.join("pages");

        fs::create_dir_all(&pages_dir).unwrap();
        fs::create_dir_all(dist_dir.join("server/pages")).unwrap();
        fs::create_dir_all(dist_dir.join("cache/pages")).unwrap();
        fs::write(pages_dir.join("index.js"), "client bundle").unwrap();
        fs::write(dist_dir.join("server/pages/root.js"), "server bundle").unwrap();
        fs::write(dist_dir.join("cache/pages/index.server.js"), "server cache").unwrap();
        fs::write(dist_dir.join("manifest.json"), "{\"secret\":true}").unwrap();

        let mut app = static_router(&static_dir, &dist_dir);

        let response = Service::call(
            &mut app,
            Request::builder()
                .uri("/_metassr/pages/index.js")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        for path in [
            "/dist/pages/index.js",
            "/dist/server/pages/root.js",
            "/dist/cache/pages/index.server.js",
            "/dist/manifest.json",
            "/_metassr/server/pages/root.js",
            "/_metassr/cache/pages/index.server.js",
            "/_metassr/manifest.json",
        ] {
            let response = Service::call(
                &mut app,
                Request::builder().uri(path).body(Body::empty()).unwrap(),
            )
            .await
            .unwrap();
            assert_eq!(
                response.status(),
                StatusCode::NOT_FOUND,
                "{path} should not be publicly served"
            );
        }
    }

    #[tokio::test]
    async fn binds_to_requested_port_when_available() {
        let listener = bind_http_listener_with_fallback(0).await.unwrap();

        assert_ne!(listener.local_addr().unwrap().port(), 0);
    }

    #[tokio::test]
    async fn listener_accepts_ipv4_and_ipv6_connections_when_available() {
        // Skip on hosts without an IPv6 loopback (IPv4-only CI/containers).
        // Probing a standalone [::1] bind distinguishes "no IPv6 here" from
        // "our listener does not accept IPv6".
        if TcpListener::bind(("::1", 0)).await.is_err() {
            eprintln!("skipping IPv6 assertions: [::1] is unavailable");
            return;
        }

        let listener = bind_http_listener_with_fallback(0).await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let ipv4_connection = TcpStream::connect(("127.0.0.1", port)).await;
        assert!(
            ipv4_connection.is_ok(),
            "listener should accept IPv4 connections"
        );

        let ipv6_connection = TcpStream::connect(("::1", port)).await;
        assert!(
            ipv6_connection.is_ok(),
            "listener should accept IPv6 connections"
        );
    }

    #[tokio::test]
    async fn production_bind_listener_binds_unspecified_ipv6() {
        let listener = bind_listener(0).await.unwrap();
        let addr = listener.local_addr().unwrap();

        assert_ne!(
            addr.port(),
            0,
            "should bind an ephemeral port when asked for 0"
        );
        assert!(
            matches!(addr.ip(), std::net::IpAddr::V6(ip) if ip.is_unspecified()),
            "production listener should bind the IPv6 unspecified address [::], got {addr}"
        );
    }

    #[tokio::test]
    async fn increments_port_when_requested_port_is_in_use() {
        let occupied_listener = TcpListener::bind(("0.0.0.0", 0)).await.unwrap();
        let occupied_port = occupied_listener.local_addr().unwrap().port();

        if occupied_port == u16::MAX {
            return;
        }

        let listener = bind_http_listener_with_fallback(occupied_port)
            .await
            .unwrap();

        assert!(listener.local_addr().unwrap().port() > occupied_port);
    }

    #[tokio::test]
    async fn strict_bind_returns_addr_in_use_when_port_is_occupied() {
        let occupied_listener = TcpListener::bind(("0.0.0.0", 0)).await.unwrap();
        let occupied_port = occupied_listener.local_addr().unwrap().port();

        let error = bind_listener(occupied_port).await.unwrap_err();

        assert_eq!(error.kind(), ErrorKind::AddrInUse);
    }
}
