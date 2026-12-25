//! MetaSSR API Handler - Polyglot API routes support.
//!
//! This crate provides API route handling for MetaSSR, allowing developers to
//! define backend API endpoints in `./src/api/` using JavaScript or TypeScript files.
//!
//! # Example
//!
//! Create a file at `./src/api/hello.js`:
//!
//! ```javascript
//! function GET(req) {
//!     return JSON.stringify({
//!         status: 200,
//!         body: { message: "Hello from API!" }
//!     });
//! }
//!
//! function POST(req) {
//!     // MetaCall passes the request as a JSON-encoded string, so parse it first.
//!     const reqObj = typeof req === "string" ? JSON.parse(req) : req;
//!     const data = reqObj.body ? JSON.parse(reqObj.body) : {};
//!     return JSON.stringify({
//!         status: 201,
//!         body: { received: data }
//!     });
//! }
//!
//! module.exports = { GET, POST, PUT, DELETE };
//! ```

pub mod scanner;
pub mod types;

pub use scanner::DuplicateRoutesPolicy;

use anyhow::{anyhow, Result};
use axum::{
    extract::{Path as AxumPath, Query},
    http::{header, HeaderMap, Method, StatusCode},
    response::IntoResponse,
    routing::MethodRouter,
    Router,
};
use lock_freedom::map::Map;
use metacall::{
    bindings::metacall_handle_function,
    load::{self, Handle, Tag},
    metacall_handle,
};
use scanner::{resolve_route_duplicates, scan_api_dir, ApiRouteFile};
use std::{
    collections::{hash_map::DefaultHasher, HashMap},
    hash::{Hash, Hasher},
    path::Path,
    sync::{Arc, Mutex},
};
use tracing::{debug, error, info, warn};
use types::{ApiRequest, ApiResponse};

/// Stores loaded API route scripts and their MetaCall handles.
pub struct ApiRoutes {
    handles: Map<String, Handle>,
    /// List of discovered route files.
    routes: Vec<ApiRouteFile>,
    /// Hash of the source each script was last loaded from. The lock also
    /// serializes hot reloads.
    loaded_sources: Mutex<HashMap<String, u64>>,
}

fn source_hash(code: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    code.hash(&mut hasher);
    hasher.finish()
}

/// HTTP methods an API route file may export as handler functions.
const SUPPORTED_METHODS: [Method; 4] = [Method::GET, Method::POST, Method::PUT, Method::DELETE];

/// Whether a loaded handle exports a function with this name.
///
/// The public `metacall_handle` call has no missing-function check for
/// handles: a missing name comes back as a null value, which then fails
/// casting to `String`. `metacall_handle_function` returns null directly,
/// so it can tell "not exported" apart from a handler that ran and failed.
fn handle_exports_function(handle: &Handle, name: &str) -> bool {
    let Ok(c_name) = std::ffi::CString::new(name) else {
        return false;
    };
    let func = unsafe { metacall_handle_function(handle.as_mut_raw_ptr(), c_name.as_ptr()) };
    !func.is_null()
}

impl ApiRoutes {
    /// Create a new empty ApiRoutes instance.
    pub fn new() -> Self {
        Self {
            handles: Map::new(),
            routes: Vec::new(),
            loaded_sources: Mutex::new(HashMap::new()),
        }
    }

    /// Scan the given API directory and load all script files.
    ///
    /// # Arguments
    /// * `api_dir` - Path to the API directory (typically `./src/api/`)
    pub async fn load_from_dir(&mut self, api_dir: &Path) -> Result<()> {
        let route_files = scan_api_dir(api_dir);

        if route_files.is_empty() {
            info!("No API routes found in {:?}", api_dir);
            return Ok(());
        }

        self.load_from_files(route_files).await
    }

    /// Load already-discovered route files.
    ///
    /// Callers that need duplicate-route handling must resolve the files first
    /// (see [`register_api_routes`]).
    pub(crate) async fn load_from_files(&mut self, route_files: Vec<ApiRouteFile>) -> Result<()> {
        if route_files.is_empty() {
            info!("No API routes found");
            return Ok(());
        }

        debug!("Found {} API route(s)", route_files.len());

        let mut loaded_routes = Vec::new();

        for route_file in route_files {
            if let Err(e) = self
                .load_script(&route_file.file_path, route_file.tag)
                .await
            {
                warn!("Failed to load API route {:?}: {}", route_file.file_path, e);
            } else {
                debug!(
                    "  Loaded: {} -> {:?}",
                    route_file.route_path, route_file.file_path
                );
                loaded_routes.push(route_file);
            }
        }

        self.routes = loaded_routes;
        Ok(())
    }

    /// Load a single script into MetaCall.
    async fn load_script(&mut self, file_path: &Path, tag: Tag) -> Result<()> {
        let path_str = file_path.to_string_lossy().to_string();
        if self.handles.get(&path_str).is_some() {
            return Ok(());
        }
        let mut handle = Handle::new();
        load::from_file(tag, [path_str.clone()], Some(&mut handle))
            .map_err(|e| anyhow!("Failed to load script {:?}: {:?}", file_path, e))?;

        if let Ok(code) = std::fs::read_to_string(file_path) {
            self.loaded_sources
                .lock()
                .unwrap()
                .insert(path_str.clone(), source_hash(&code));
        }
        self.handles.insert(path_str, handle);

        Ok(())
    }

    /// Reload a changed script into a new handle and swap it in.
    ///
    /// Reloads are serialized, and skipped when the source is unchanged since
    /// the last successful load: a single editor save can emit several file
    /// events, and loading the same code twice in quick succession can fail.
    pub fn reload_script(&self, file_path: &Path, tag: Tag) -> Result<()> {
        let path_str = file_path.to_string_lossy().to_string();

        let code = std::fs::read_to_string(file_path)?;
        let hash = source_hash(&code);
        let mut loaded_sources = self.loaded_sources.lock().unwrap();
        if loaded_sources.get(&path_str) == Some(&hash) && self.handles.get(&path_str).is_some() {
            debug!("API script unchanged, skipping reload: {:?}", file_path);
            return Ok(());
        }

        // Load into a fresh handle first: if the new code fails to load (e.g. a
        // syntax error mid-edit), the previous handle keeps serving requests.
        let mut handle = Handle::new();
        load::from_memory(tag, code, Some(&mut handle))
            .map_err(|e| anyhow!("Failed to reload script {:?}: {:?}", file_path, e))?;

        self.handles.remove(&path_str);
        self.handles.insert(path_str.clone(), handle);
        loaded_sources.insert(path_str, hash);

        info!("Reloaded API script: {:?}", file_path);
        Ok(())
    }

    /// Whether `file_path` is one of the route files registered at startup.
    ///
    /// Only these can be hot-reloaded: the router is built once, so a file
    /// added after startup has no route until the server restarts.
    pub fn is_registered(&self, file_path: &Path) -> bool {
        self.routes.iter().any(|route| route.file_path == file_path)
    }

    /// HTTP methods the loaded script at `file_path` exports handlers for,
    /// in `SUPPORTED_METHODS` order. `None` when no script is loaded for
    /// the path (unknown file, or it failed to load).
    pub fn exported_methods(&self, file_path: &str) -> Option<Vec<Method>> {
        let guard = self.handles.get(file_path)?;
        Some(
            SUPPORTED_METHODS
                .iter()
                .filter(|method| handle_exports_function(guard.val(), method.as_str()))
                .cloned()
                .collect(),
        )
    }

    /// Call a handler function (GET, POST, PUT, DELETE) on a loaded script.
    /// The function name should match the HTTP method (GET, POST, etc.)
    pub async fn call_handler(
        &self,
        file_path: &str,
        method: &str,
        request: ApiRequest,
    ) -> Result<ApiResponse> {
        let request_json = serde_json::to_string(&request)?;

        debug!("Calling {}() with request: {}", method, request_json);

        // Call the handler function with the request JSON
        // MetaCall looks up the function by name in all loaded scripts
        let guard = &self
            .handles
            .get(file_path)
            .ok_or_else(|| anyhow!("No loaded handle for API script: {}", file_path))?;
        let result: String = metacall_handle(guard.val(), method, vec![request_json])
            .map_err(|e| anyhow!("Failed to call {}: {:?}", method, e))?;

        let response: ApiResponse = serde_json::from_str(&result)
            .map_err(|e| anyhow!("Failed to parse response: {} (raw: {})", e, result))?;

        Ok(response)
    }

    /// Get the list of discovered routes.
    pub fn routes(&self) -> &[ApiRouteFile] {
        &self.routes
    }
}

impl Default for ApiRoutes {
    fn default() -> Self {
        Self::new()
    }
}

/// Register API routes on an Axum router.
///
/// # Arguments
/// * `router` - The Axum router to add routes to
/// * `root_path` - Root path of the project (to find `./src/api/`)
/// * `duplicate_policy` - Controls what happens when two files in `src/api/`
///   map to the same route path (e.g. `hello.js` and `hello.py` both map to
///   `/api/hello`): [`DuplicateRoutesPolicy::Error`] fails with an actionable
///   error (servers must refuse to start), [`DuplicateRoutesPolicy::Warn`]
///   warns, keeps the first route and lets the server boot (development).
pub async fn register_api_routes(
    mut router: Router,
    root_path: &Path,
    duplicate_policy: DuplicateRoutesPolicy,
) -> Result<(Router, Option<Arc<ApiRoutes>>)> {
    let api_dir = root_path.join("src").join("api");

    if !api_dir.exists() {
        debug!(
            "No API directory found at {:?}, skipping API routes",
            api_dir
        );
        return Ok((router, None));
    }

    let route_files =
        resolve_route_duplicates(scan_api_dir(&api_dir), duplicate_policy, root_path)?;

    let mut api_routes = ApiRoutes::new();
    api_routes.load_from_files(route_files).await?;

    if api_routes.routes().is_empty() {
        return Ok((router, None));
    }

    // Clone routes info before moving api_routes, together with the
    // methods each script actually exports: only those get handler routes,
    // so any other method is a 405 from the router instead of a 500 from
    // calling a function that does not exist.
    let routes_info: Vec<_> = api_routes
        .routes()
        .iter()
        .map(|r| {
            let file_path = r.file_path.to_string_lossy().to_string();
            let methods = api_routes.exported_methods(&file_path).unwrap_or_default();
            (r.route_path.clone(), file_path, methods)
        })
        .collect();

    let api_routes = Arc::new(api_routes);

    for (route_path, file_path, methods) in routes_info {
        let make_handler = |method: Method| {
            let api_routes = Arc::clone(&api_routes);
            let file_path = file_path.clone();
            let route_path = route_path.clone();
            move |headers: HeaderMap,
                  AxumPath(params): AxumPath<HashMap<String, String>>,
                  Query(query): Query<HashMap<String, String>>,
                  body: String| {
                let api_routes = Arc::clone(&api_routes);
                let file_path = file_path.clone();
                let route_path = route_path.clone();
                async move {
                    handle_api_request(
                        api_routes, headers, method, params, query, body, file_path, route_path,
                    )
                    .await
                }
            }
        };

        // Create method router for the API handler exports this script
        // actually provides. Unexported methods get axum's 405.
        let mut method_router = MethodRouter::new();
        if methods.contains(&Method::GET) {
            method_router = method_router.get(make_handler(Method::GET));
        }
        if methods.contains(&Method::POST) {
            method_router = method_router.post(make_handler(Method::POST));
        }
        if methods.contains(&Method::PUT) {
            method_router = method_router.put(make_handler(Method::PUT));
        }
        if methods.contains(&Method::DELETE) {
            method_router = method_router.delete(make_handler(Method::DELETE));
        }
        router = router.route(&route_path, method_router);
        debug!(
            "Registered API route: {} [{}]",
            route_path,
            allow_header_value(&methods).to_str().unwrap_or_default()
        );
    }

    Ok((router, Some(api_routes)))
}

/// Build the outgoing response headers.
///
/// Starts from an `application/json` content type and then applies the headers
/// returned by the handler. Handler headers win, so they can override the
/// default content type or add cookies, CORS and cache directives. Entries with
/// an invalid header name or value are skipped with a warning.
fn merge_response_headers(extra: &HashMap<String, String>) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("application/json"),
    );

    for (name, value) in extra {
        match (
            header::HeaderName::try_from(name.as_str()),
            header::HeaderValue::try_from(value.as_str()),
        ) {
            (Ok(name), Ok(value)) => {
                headers.insert(name, value);
            }
            _ => warn!("Ignoring invalid API response header: {name:?}: {value:?}"),
        }
    }

    headers
}

/// Build an `Allow` header value from a list of methods, e.g. `"GET, POST"`.
fn allow_header_value(methods: &[Method]) -> header::HeaderValue {
    let joined = methods
        .iter()
        .map(|method| method.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    header::HeaderValue::from_str(&joined).unwrap_or_else(|_| header::HeaderValue::from_static(""))
}

/// Handle an incoming API request.
#[allow(clippy::too_many_arguments)]
async fn handle_api_request(
    api_routes: Arc<ApiRoutes>,
    headers: HeaderMap,
    method: Method,
    params: HashMap<String, String>,
    query: HashMap<String, String>,
    body: String,
    file_path: String,
    route_path: String,
) -> impl IntoResponse {
    let headers_map: HashMap<String, String> = headers
        .iter()
        .filter_map(|(key, value)| {
            value
                .to_str()
                .ok()
                .map(|v| (key.to_string(), v.to_string()))
        })
        .collect();

    let request = ApiRequest {
        url: route_path,
        headers: headers_map,
        method: method.to_string(),
        query,
        body: if body.is_empty() { None } else { Some(body) },
        params,
    };

    let method_str = method.as_str();

    // A method the script does not export is a client error (405), not a
    // handler failure (500). Registration only wires exported methods, but
    // a hot reload can drop an export while the router stays built.
    match api_routes.exported_methods(&file_path) {
        Some(exported) if !exported.contains(&method) => {
            let mut response_headers = merge_response_headers(&HashMap::new());
            response_headers.insert(header::ALLOW, allow_header_value(&exported));
            return (
                StatusCode::METHOD_NOT_ALLOWED,
                response_headers,
                serde_json::json!({"error": "Method Not Allowed"}).to_string(),
            );
        }
        _ => {}
    }

    let result = api_routes
        .call_handler(&file_path, method_str, request)
        .await;

    match result {
        Ok(response) => (
            StatusCode::from_u16(response.status).unwrap_or(StatusCode::OK),
            merge_response_headers(&response.headers),
            serde_json::to_string(&response.body).unwrap_or_else(|_| "{}".to_string()),
        ),
        Err(e) => {
            error!("API handler error: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                merge_response_headers(&HashMap::new()),
                serde_json::json!({"error": "Internal server error"}).to_string(),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use std::fs;

    #[tokio::test]
    async fn register_api_routes_skips_when_api_dir_missing() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path();
        fs::create_dir_all(root.join("src")).unwrap();

        let base_router = Router::new();
        let (_router, routes) =
            register_api_routes(base_router, root, DuplicateRoutesPolicy::Error)
                .await
                .unwrap();

        assert!(routes.is_none());
    }

    #[tokio::test]
    async fn register_api_routes_skips_when_api_dir_empty() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path();
        fs::create_dir_all(root.join("src/api")).unwrap();

        let base_router = Router::new();
        let (router, routes) = register_api_routes(base_router, root, DuplicateRoutesPolicy::Error)
            .await
            .unwrap();
        let _ = router;
        assert!(routes.is_none());
    }

    #[tokio::test]
    async fn register_api_routes_fails_on_duplicate_route_paths() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path();
        let api = root.join("src/api");
        fs::create_dir_all(&api).unwrap();
        fs::write(api.join("hello.js"), "// empty").unwrap();
        fs::write(api.join("hello.py"), "# empty").unwrap();

        let base_router = Router::new();
        let result = register_api_routes(base_router, root, DuplicateRoutesPolicy::Error).await;

        // No script loading happens when duplicates are detected, so this
        // test never touches the MetaCall runtime.
        let err = result
            .err()
            .expect("duplicate routes must fail registration");
        let msg = err.to_string();
        assert!(msg.contains("/api/hello"), "{msg}");
        assert!(msg.contains("hello.js"), "{msg}");
        assert!(msg.contains("hello.py"), "{msg}");
    }

    #[tokio::test]
    async fn register_api_routes_fails_on_param_name_collision() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path();
        let api = root.join("src/api");
        fs::create_dir_all(&api).unwrap();
        fs::write(api.join("$foo.js"), "// empty").unwrap();
        fs::write(api.join("$bar.js"), "// empty").unwrap();

        let base_router = Router::new();
        let result = register_api_routes(base_router, root, DuplicateRoutesPolicy::Error).await;

        // No script loading happens when duplicates are detected, so this
        // test never touches the MetaCall runtime.
        let err = result
            .err()
            .expect("parameter name collision must fail registration");
        let msg = err.to_string();
        assert!(msg.contains("/api/"), "{msg}");
        assert!(msg.contains("$foo.js"), "{msg}");
        assert!(msg.contains("$bar.js"), "{msg}");
    }

    #[tokio::test]
    async fn register_api_routes_skips_failed_script() {
        let _load_guard = load_lock().await;
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path();
        let api_dir = root.join("src/api");
        fs::create_dir_all(&api_dir).unwrap();
        fs::write(api_dir.join("broken.js"), "function { invalid syntax").unwrap();

        let base_router = Router::new();
        let (_router, routes) =
            register_api_routes(base_router, root, DuplicateRoutesPolicy::Error)
                .await
                .unwrap();

        assert!(routes.is_none());
    }

    #[tokio::test]
    async fn load_from_dir_excludes_scripts_that_fail_to_load() {
        let _load_guard = load_lock().await;
        let tmp = tempfile::TempDir::new().unwrap();
        let api_dir = tmp.path();
        fs::write(api_dir.join("broken.js"), "function { invalid syntax").unwrap();

        let mut routes = ApiRoutes::new();
        routes.load_from_dir(api_dir).await.unwrap();

        assert!(routes.routes().is_empty());
    }

    #[tokio::test]
    async fn call_handler_returns_error_when_method_is_missing() {
        let routes = ApiRoutes::new();
        let request = ApiRequest {
            url: "/api/hello".to_string(),
            headers: HashMap::new(),
            method: "GET".to_string(),
            query: HashMap::new(),
            body: None,
            params: HashMap::new(),
        };

        let result = routes
            .call_handler("src/api/hello.js", "GET", request)
            .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn handle_api_request_returns_valid_json_on_error() {
        let routes = Arc::new(ApiRoutes::new());

        let response = handle_api_request(
            routes,
            HeaderMap::new(),
            Method::GET,
            HashMap::new(),
            HashMap::new(),
            String::new(),
            "src/api/missing.js".to_string(),
            "/api/missing".to_string(),
        )
        .await
        .into_response();

        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();

        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();

        assert!(json["error"].is_string());
        assert_eq!(json["error"], "Internal server error");
    }

    #[test]
    fn exported_methods_is_none_for_unknown_file() {
        let routes = ApiRoutes::new();
        assert!(routes.exported_methods("src/api/missing.js").is_none());
    }

    #[test]
    fn allow_header_lists_each_method() {
        let value = allow_header_value(&[Method::GET, Method::POST]);
        assert_eq!(value.to_str().unwrap(), "GET, POST");

        let value = allow_header_value(&[]);
        assert_eq!(value.to_str().unwrap(), "");
    }

    /// Serializes tests that load scripts. Loading spins up language
    /// runtimes inside MetaCall, which abort if several test threads do it
    /// at once (seen as a libnode assertion failure under parallel tests).
    static LOAD_LOCK: std::sync::LazyLock<tokio::sync::Mutex<()>> =
        std::sync::LazyLock::new(|| tokio::sync::Mutex::new(()));

    async fn load_lock() -> tokio::sync::MutexGuard<'static, ()> {
        LOAD_LOCK.lock().await
    }

    /// Initialize MetaCall once for the test process, as the CLI does before
    /// loading scripts. The destroy guard is leaked on purpose: dropping it
    /// from a test thread while other tests run would race their loads.
    fn ensure_metacall_initialized() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let guard = metacall::initialize().unwrap();
            std::mem::forget(guard);
        });
    }

    fn write_get_only_hello(api_dir: &Path) {
        fs::create_dir_all(api_dir).unwrap();
        fs::write(
            api_dir.join("hello.js"),
            "function GET(_req) {\
             return JSON.stringify({ status: 200, body: { message: 'hi' } });\
             }\nmodule.exports = { GET };",
        )
        .unwrap();
    }

    /// Load a GET-only `hello.js` into a fresh `ApiRoutes`.
    async fn load_get_only_routes(tmp: &tempfile::TempDir) -> (ApiRoutes, String) {
        ensure_metacall_initialized();
        let api_dir = tmp.path().join("src/api");
        write_get_only_hello(&api_dir);

        let mut routes = ApiRoutes::new();
        routes.load_from_dir(&api_dir).await.unwrap();
        let file_path = routes
            .routes()
            .first()
            .expect("hello.js must load in the test runtime")
            .file_path
            .to_string_lossy()
            .to_string();
        (routes, file_path)
    }

    #[tokio::test]
    async fn exported_methods_only_lists_exported_handlers() {
        let _load_guard = load_lock().await;
        let tmp = tempfile::TempDir::new().unwrap();
        let (routes, file_path) = load_get_only_routes(&tmp).await;

        assert_eq!(routes.exported_methods(&file_path), Some(vec![Method::GET]));
    }

    #[tokio::test]
    async fn handle_api_request_returns_405_for_unexported_method() {
        let _load_guard = load_lock().await;
        let tmp = tempfile::TempDir::new().unwrap();
        let (routes, file_path) = load_get_only_routes(&tmp).await;
        let routes = Arc::new(routes);

        let response = handle_api_request(
            Arc::clone(&routes),
            HeaderMap::new(),
            Method::POST,
            HashMap::new(),
            HashMap::new(),
            String::new(),
            file_path.clone(),
            "/api/hello".to_string(),
        )
        .await
        .into_response();

        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            response.headers().get(header::ALLOW).unwrap(),
            &allow_header_value(&[Method::GET])
        );

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["error"], "Method Not Allowed");

        // The exported method still reaches the handler.
        let response = handle_api_request(
            routes,
            HeaderMap::new(),
            Method::GET,
            HashMap::new(),
            HashMap::new(),
            String::new(),
            file_path,
            "/api/hello".to_string(),
        )
        .await
        .into_response();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn registered_route_returns_405_for_unexported_method() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let _load_guard = load_lock().await;
        ensure_metacall_initialized();
        let tmp = tempfile::TempDir::new().unwrap();
        write_get_only_hello(&tmp.path().join("src/api"));

        let (router, routes) =
            register_api_routes(Router::new(), tmp.path(), DuplicateRoutesPolicy::Error)
                .await
                .unwrap();
        assert!(routes.is_some());

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        let request = async |request_line: &str| {
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream
                .write_all(
                    format!("{request_line} HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .as_bytes(),
                )
                .await
                .unwrap();
            let mut raw = String::new();
            stream.read_to_string(&mut raw).await.unwrap();
            raw
        };

        let raw = request("POST /api/hello").await;
        assert!(raw.contains("405"), "{raw}");
        assert!(raw.to_lowercase().contains("allow: get"), "{raw}");

        let raw = request("GET /api/hello").await;
        assert!(raw.contains("200"), "{raw}");

        server.abort();
    }

    #[test]
    fn is_registered_only_matches_scanned_route_files() {
        let mut routes = ApiRoutes::new();
        routes.routes.push(ApiRouteFile {
            route_path: "/api/hello".to_string(),
            file_path: std::path::PathBuf::from("/app/src/api/hello.js"),
            tag: Tag::NodeJS,
        });

        assert!(routes.is_registered(Path::new("/app/src/api/hello.js")));
        assert!(!routes.is_registered(Path::new("/app/src/api/added.js")));
    }

    #[test]
    fn handles_map_insert_get_remove() {
        let routes = ApiRoutes::new();
        let path = "src/api/hello.js".to_string();

        assert!(routes.handles.get(&path).is_none());

        routes.handles.insert(path.clone(), Handle::new());
        assert!(routes.handles.get(&path).is_some());

        routes.handles.remove(&path);
        assert!(routes.handles.get(&path).is_none());
    }

    #[test]
    fn merge_response_headers_defaults_to_json() {
        let headers = merge_response_headers(&HashMap::new());

        assert_eq!(
            headers.get(header::CONTENT_TYPE).unwrap(),
            "application/json"
        );
    }

    #[test]
    fn merge_response_headers_forwards_handler_headers() {
        let extra = HashMap::from([
            ("Set-Cookie".to_string(), "session=abc".to_string()),
            ("Cache-Control".to_string(), "no-store".to_string()),
        ]);

        let headers = merge_response_headers(&extra);

        assert_eq!(headers.get("set-cookie").unwrap(), "session=abc");
        assert_eq!(headers.get("cache-control").unwrap(), "no-store");
        assert_eq!(
            headers.get(header::CONTENT_TYPE).unwrap(),
            "application/json"
        );
    }

    #[test]
    fn merge_response_headers_lets_handler_override_content_type() {
        let extra = HashMap::from([("Content-Type".to_string(), "text/plain".to_string())]);

        let headers = merge_response_headers(&extra);

        assert_eq!(headers.get(header::CONTENT_TYPE).unwrap(), "text/plain");
    }

    #[test]
    fn merge_response_headers_skips_invalid_entries() {
        let extra = HashMap::from([("Invalid Header".to_string(), "value".to_string())]);

        let headers = merge_response_headers(&extra);

        assert_eq!(headers.len(), 1);
        assert!(headers.contains_key(header::CONTENT_TYPE));
    }
}
