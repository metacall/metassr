#!/bin/bash
set -e

BASE_URL="http://localhost:8080"
FAILED=0

assert_status() {
    local url="$1"
    local expected="$2"
    local label="$3"
    local actual
    actual=$(curl --write-out "%{http_code}" --silent --output /dev/null "$url")
    if [ "$actual" -eq "$expected" ]; then
        echo "[PASS] $label -> $actual"
    else
        echo "[FAIL] $label -> expected $expected, got $actual"
        FAILED=$((FAILED + 1))
    fi
}

assert_contains() {
    local url="$1"
    local needle="$2"
    local label="$3"
    local body
    body=$(curl --silent "$url")
    if echo "$body" | grep -q "$needle"; then
        echo "[PASS] $label contains \"$needle\""
    else
        echo "[FAIL] $label missing \"$needle\""
        echo "       Body (first 300 chars): $(echo "$body" | head -c 300)"
        FAILED=$((FAILED + 1))
    fi
}

assert_not_contains() {
    local url="$1"
    local needle="$2"
    local label="$3"
    local body
    body=$(curl --silent "$url")
    if echo "$body" | grep -q "$needle"; then
        echo "[FAIL] $label should not contain \"$needle\""
        FAILED=$((FAILED + 1))
    else
        echo "[PASS] $label does not contain \"$needle\""
    fi
}

assert_changes() {
    local url="$1"
    local label="$2"
    local first
    local second
    first=$(curl --silent "$url" | grep -o 'id="server-time"[^<]*')
    sleep 1
    second=$(curl --silent "$url" | grep -o 'id="server-time"[^<]*')
    if [ -n "$first" ] && [ "$first" != "$second" ]; then
        echo "[PASS] $label"
    else
        echo "[FAIL] $label -> server-time did not change between requests (got: \"$first\")"
        FAILED=$((FAILED + 1))
    fi
}

assert_json_field() {
    local url="$1"
    local method="$2"
    local field="$3"
    local expected="$4"
    local label="$5"
    local body
    if [ "$method" = "POST" ]; then
        body=$(curl --silent -X POST -H "Content-Type: application/json" -d '{"name":"world"}' "$url")
    else
        body=$(curl --silent "$url")
    fi
    if echo "$body" | grep -q "$expected"; then
        echo "[PASS] $label"
    else
        echo "[FAIL] $label -> expected \"$expected\" in response"
        echo "       Body: $body"
        FAILED=$((FAILED + 1))
    fi
}

echo "=== SSR Page Routes ==="
assert_status "$BASE_URL/"     200 "GET / (root)"
assert_status "$BASE_URL/home" 200 "GET /home"
assert_status "$BASE_URL/blog" 200 "GET /blog"
assert_status "$BASE_URL/clock" 200 "GET /clock"

echo ""
echo "=== SSR HTML Content ==="
assert_contains "$BASE_URL/"     "Hello from index page"   "Root page content"
assert_contains "$BASE_URL/home" "counter"                 "Home page content"
assert_contains "$BASE_URL/blog" "cool blog"               "Blog page content"
assert_contains "$BASE_URL/clock" "Server-rendered time"   "Clock page content"

echo ""
echo "=== SSR Per-Request Rendering ==="
# Published metassr CLIs older than this render pages once at boot (#216).
# METASSR_VERSION unset (source builds) => always enforce.
METASSR_SSR_PER_REQUEST_SINCE="${METASSR_SSR_PER_REQUEST_SINCE:-1.0.0-alpha.3}"
if [ -z "${METASSR_VERSION:-}" ] || \
   [ "$(printf '%s\n%s\n' "$METASSR_SSR_PER_REQUEST_SINCE" "$METASSR_VERSION" | sort -V | head -n1)" = "$METASSR_SSR_PER_REQUEST_SINCE" ]; then
    assert_changes "$BASE_URL/clock" "SSR re-renders /clock on every request"
else
    echo "[SKIP] SSR re-renders /clock on every request (metassr@$METASSR_VERSION predates it)"
fi

echo ""
echo "=== Head Rendering ==="
assert_contains "$BASE_URL/" "<title>My website</title>" "Head title"
assert_contains "$BASE_URL/" "charSet"                     "Head meta charset"

echo ""
echo "=== Client Bundles ==="
assert_contains "$BASE_URL/" "<script"  "Script tag injected"

echo ""
echo "=== 404 Handling ==="
assert_status "$BASE_URL/_notfound" 200 "GET /_notfound page exists"
METASSR_SSR_404_SINCE="${METASSR_SSR_404_SINCE:-1.0.0-alpha.3}"
missing_status=303
if [ -z "${METASSR_VERSION:-}" ] || \
   [ "$(printf '%s\n%s\n' "$METASSR_SSR_404_SINCE" "$METASSR_VERSION" | sort -V | head -n1)" = "$METASSR_SSR_404_SINCE" ]; then
    missing_status=404
    missing="$BASE_URL/nonexistent-route?probe=kept"
    assert_status "$missing" 404 "GET /nonexistent-route returns 404"
    assert_contains "$missing" "404 Page not found" "Custom 404 HTML"
    assert_contains "$missing" '"query":{"probe":"kept"}' "Original SSR query"
    if curl -sS -D - -o /dev/null "$missing" | grep -qi '^location:'; then
        echo "[FAIL] Missing route sent a Location header"
        FAILED=$((FAILED + 1))
    fi
else
    assert_status "$BASE_URL/nonexistent-route" 303 "Legacy SSR redirect"
fi

echo ""
echo "=== Static Files ==="
assert_status "$BASE_URL/static/assets/metacall-logo.png" 200 "GET static asset"

echo ""
echo "=== Dist Internals ==="
# Published metassr CLIs older than this serve server bundles, cache and the
# build manifest under /dist (#249).
# METASSR_VERSION unset (source builds) => always enforce.
METASSR_DIST_INTERNALS_SINCE="${METASSR_DIST_INTERNALS_SINCE:-1.0.0-alpha.3}"
if [ -z "${METASSR_VERSION:-}" ] || \
   [ "$(printf '%s\n%s\n' "$METASSR_DIST_INTERNALS_SINCE" "$METASSR_VERSION" | sort -V | head -n1)" = "$METASSR_DIST_INTERNALS_SINCE" ]; then
    assert_status "$BASE_URL/dist/pages/index.js.js"          200 "GET client bundle"
    assert_status "$BASE_URL/dist/pages/index.js.js.map"      404 "GET client bundle source map"
    assert_status "$BASE_URL/dist/server/pages/root.js"       "$missing_status" "GET server bundle is not public"
    assert_status "$BASE_URL/dist/cache/pages/index.server.js" "$missing_status" "GET server cache is not public"
    assert_status "$BASE_URL/dist/manifest.json"              "$missing_status" "GET build manifest is not public"
else
    echo "[SKIP] Dist internals are private (metassr@$METASSR_VERSION predates it)"
fi

echo ""
echo "=== API Endpoints ==="
assert_status "$BASE_URL/api/hello" 200 "GET /api/hello"
assert_json_field "$BASE_URL/api/hello" "GET"  "message" "Hello from MetaSSR API" "API GET response"
assert_json_field "$BASE_URL/api/hello" "POST" "message" "Hello, world!"           "API POST response"

echo ""
echo "=== TypeScript API Endpoints ==="
# Published metassr CLIs older than this skip .ts files in src/api (#222).
# METASSR_VERSION unset (source builds) => always enforce.
METASSR_TS_API_SINCE="${METASSR_TS_API_SINCE:-1.0.0-alpha.3}"
if [ -z "${METASSR_VERSION:-}" ] || \
   [ "$(printf '%s\n%s\n' "$METASSR_TS_API_SINCE" "$METASSR_VERSION" | sort -V | head -n1)" = "$METASSR_TS_API_SINCE" ]; then
    assert_status "$BASE_URL/api/tsgreet" 200 "GET /api/tsgreet"
    assert_json_field "$BASE_URL/api/tsgreet" "GET"  "message" "Hello from MetaSSR TypeScript API" "TS API GET response"
    assert_json_field "$BASE_URL/api/tsgreet" "POST" "message" "Hello, world!"                      "TS API POST response"
else
    echo "[SKIP] TypeScript API routes (metassr@$METASSR_VERSION predates them)"
fi

echo ""
if [ "$FAILED" -eq 0 ]; then
    echo "All SSR tests passed!"
    exit 0
else
    echo "Failed SSR tests: $FAILED"
    exit 1
fi
