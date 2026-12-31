use std::{
    fs,
    net::{IpAddr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use metassr_build::{rebuilder::Rebuilder, server::BuildingType};
use metassr_server::{RunningType, Server, ServerConfigs, ServerMode};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

const WS_URL_MARKER: &str = "new WebSocket('ws://localhost:";

fn project_fixture() -> tempfile::TempDir {
    let tmp = tempfile::TempDir::new().unwrap();
    let pages = tmp.path().join("dist").join("pages");
    fs::create_dir_all(&pages).unwrap();
    fs::write(pages.join("index.html"), "<html><body>ok</body></html>").unwrap();
    fs::write(pages.join("index.js"), "client bundle").unwrap();
    tmp
}

fn occupy_ws_port() -> (std::net::TcpListener, u16) {
    // Mirror Server's IPv6 dual-stack socket so the busy port conflicts on
    // platforms where an IPv4 wildcard listener does not block this bind.
    let socket = Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP)).unwrap();
    socket.set_only_v6(false).unwrap();
    let address = SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0);
    socket.bind(&address.into()).unwrap();
    socket.listen(1024).unwrap();
    let port = socket.local_addr().unwrap().as_socket().unwrap().port();
    (socket.into(), port)
}

async fn unused_port() -> u16 {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    listener.local_addr().unwrap().port()
}

async fn http_get(port: u16, path: &str) -> std::io::Result<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await?;
    let request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await?;
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

async fn fetch_live_reload_script(http_port: u16) -> String {
    for _ in 0..100 {
        if let Ok(response) = http_get(http_port, "/livereload/script.js").await {
            if response.starts_with("HTTP/1.1 200") {
                return response;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("server did not serve /livereload/script.js on port {http_port}");
}

fn ws_port_from_script(response: &str) -> u16 {
    let start = response
        .find(WS_URL_MARKER)
        .expect("live reload script should contain the websocket url")
        + WS_URL_MARKER.len();
    let rest = &response[start..];
    let end = rest
        .find('\'')
        .expect("live reload websocket url should end with a quote");
    rest[..end]
        .parse()
        .expect("live reload websocket url should contain a numeric port")
}

async fn assert_websocket_reachable(ws_port: u16) {
    let url = format!("ws://127.0.0.1:{ws_port}");
    tokio::time::timeout(
        Duration::from_secs(2),
        tokio_tungstenite::connect_async(&url),
    )
    .await
    .expect("timed out connecting to the live reload websocket")
    .expect("live reload script port should accept a websocket connection");
}

async fn start_dev_server(
    root: &Path,
    ws_port: u16,
) -> (u16, tokio::task::JoinHandle<anyhow::Result<()>>) {
    let http_port = unused_port().await;
    let rebuilder = Arc::new(
        Rebuilder::new(
            root.to_path_buf(),
            BuildingType::ServerSideRendering,
            PathBuf::from("dist"),
        )
        .unwrap(),
    );
    let server = Server::new(ServerConfigs {
        port: http_port,
        ws_port,
        _enable_http_logging: false,
        root_path: root.to_path_buf(),
        out_dir: PathBuf::from("dist"),
        running_type: RunningType::StaticSiteGeneration,
        mode: ServerMode::Development,
        rebuilder: Some(rebuilder),
    });
    let handle = tokio::spawn(async move { server.run().await });
    (http_port, handle)
}

#[tokio::test]
async fn live_reload_script_uses_the_fallback_ws_port_when_requested_port_is_busy() {
    let project = project_fixture();
    let (_occupied_listener, occupied_port) = occupy_ws_port();
    if occupied_port == u16::MAX {
        return;
    }

    let (http_port, handle) = start_dev_server(project.path(), occupied_port).await;
    let response = fetch_live_reload_script(http_port).await;
    let ws_port = ws_port_from_script(&response);

    assert_ne!(
        ws_port, occupied_port,
        "live reload script should not point at the busy requested port"
    );
    assert!(
        ws_port > occupied_port,
        "expected the fallback ws port above {occupied_port}, got {ws_port}"
    );
    assert_websocket_reachable(ws_port).await;
    handle.abort();
}

#[tokio::test]
async fn live_reload_script_uses_the_bound_ws_port_when_requested_port_is_zero() {
    let project = project_fixture();

    let (http_port, handle) = start_dev_server(project.path(), 0).await;
    let response = fetch_live_reload_script(http_port).await;
    let ws_port = ws_port_from_script(&response);

    assert_ne!(ws_port, 0, "live reload script should not point at port 0");
    assert_websocket_reachable(ws_port).await;
    handle.abort();
}
