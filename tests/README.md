# MetaSSR Bundler Tests

This directory contains tests for the MetaSSR bundler.

## Web App Test

The `web-app` example tests the bundler with a React application including:

- TypeScript/TSX files
- CSS imports (should be embedded in the bundle)
- Image assets (should be inlined as base64)
- Multiple pages and components

## Random Users App

The `random-users-app` example tests a small React page backed by an API route:

- `static/users.json` stores 50 static users
- `src/api/users.js` randomizes on the backend and returns 10 users from `/api/users`
- `src/pages/index.tsx` fetches the API when the page loads, so every browser refresh requests a new random set

Run it locally:

```bash
cd tests/random-users-app
npm install
npm run dev
```

### Expected Output

After running `npm run build` in the `web-app` directory, the `dist` folder should contain:

```
dist/
├── cache/
│   ├── head.js                              # Head bundle
│   ├── head.js.map                          # Head source map
│   └── pages/
│       ├── blog/
│       │   ├── $article/
│       │   │   ├── index.js                 # Client bundle
│       │   │   ├── index.server.js          # Server bundle
│       │   │   ├── index.server.js.map      # Server source map
│       │   │   ├── index.server.css         # Server CSS (separate)
│       │   │   └── index.server.css.map     # CSS source map
│       │   ├── index.js
│       │   ├── index.server.js
│       │   ├── index.server.js.map
│       │   ├── index.server.css
│       │   └── index.server.css.map
│       ├── home/                            # Similar structure for home page
│       ├── index.js                         # Root page client bundle
│       ├── index.server.js                  # Root page server bundle
│       ├── index.server.js.map
│       ├── index.server.css
│       ├── index.server.css.map
│       └── _notfound/                       # Similar structure for 404 page
├── pages/
│   ├── blog/
│   │   ├── $article/
│   │   │   ├── index.js.js                  # Client bundle
│   │   │   ├── index.js.js.map              # Client source map
│   │   │   ├── index.js.css                 # Client CSS (separate)
│   │   │   └── index.js.css.map             # CSS source map
│   │   └── (similar structure for blog index)
│   ├── home/                                # Similar structure for home page
│   ├── _notfound/                           # Similar structure for 404 page
│   └── (root page files)
└── manifest.json                            # Build manifest
```

**Note:** The build creates both client and server bundles. CSS files are currently generated separately for both client and server builds. This may be expected behavior for SSR (Server-Side Rendering).

### Running Tests Locally

1. Build the project:

```bash
cd tests/web-app
npm install
npm run build
```

2. Run the test script from anywhere in the project:

```bash
# Run from project root
./tests/web-app/tests/bundle.sh

# Or run from anywhere
/path/to/metassr/tests/web-app/tests/bundle.sh
```

### Version-gated tests

Tests can assert behavior that only exists in an unreleased `metassr` version.
The `Integration Test` workflow builds `metassr` from source, so it always
tests the cutting edge; the `Docker` workflow instead installs the **published**
CLI, pinned to the version in `npm/cli/package.json` (`.github/workflows/docker.yml`).
A new behavior would fail against the published CLI.

If that happens, a test declares the first version that carries the behavior
and skips itself (reporting `[SKIP]`) when the running CLI is older. The gate is
driven by these environment variables:

- `METASSR_VERSION` — the CLI version under test. The `Docker` workflow exports
  it from the pinned `npm/cli/package.json` version; source builds leave it
  unset, which always enforces the assertion.
- `METASSR_SSR_PER_REQUEST_SINCE` — the first version to render pages on every
  request (default `1.0.0-alpha.3`); override it to test a different cutoff.
- `METASSR_TS_API_SINCE` — the first version to load TypeScript (`.ts`) API
  routes (default `1.0.0-alpha.3`); override it to test a different cutoff.
- `METASSR_SSR_404_SINCE` — the first CLI expected to render missing SSR routes
  in place with 404 (provisional default `1.0.0-alpha.3`). Earlier versions redirect.
- `METASSR_DIST_INTERNALS_SINCE` — the first version to serve only client
  bundles under `/dist`, keeping server bundles, cache and the build manifest
  private (default `1.0.0-alpha.3`); used by both `ssr.sh` and `ssg.sh`.

`tests/web-app/tests/ssr.sh` uses this mechanism for the per-request rendering
assertion on `/clock`, the `/api/tsgreet` TypeScript API assertions, and the
`/dist` internals assertions; `tests/web-app/tests/ssg.sh` gates its SSG `/dist`
assertions the same way:

    METASSR_VERSION=1.0.0-alpha.2 bash tests/web-app/tests/ssr.sh   # [SKIP]
    METASSR_VERSION=1.0.0-alpha.3 bash tests/web-app/tests/ssr.sh   # enforced

### Running Tests in Docker

```bash
# Build the Docker image
docker build -f Dockerfile.dev -t metassr-test .

# Run tests inside Docker
docker run --rm metassr-test bash -c "cd /root/tests/web-app && npm run build && ls -la dist/"
```

### CI/CD

The GitHub Actions workflow (`.github/workflows/test.yml`) automatically runs these tests on every push and pull request.

## Test Configuration

The test script is designed to be easily configurable. Key configuration sections:

### Expected Directories

```bash
EXPECTED_DIRECTORIES=(
    "cache"
    "cache/pages"
    "cache/pages/blog"
    "cache/pages/home"
    "cache/pages/_notfound"
    "pages"
    "pages/blog"
    "pages/home"
    "pages/_notfound"
)
```

### Expected Files

```bash
EXPECTED_FILES=(
    "manifest.json"
    "cache/head.js"
    "cache/head.js.map"
)
```

### Expected Patterns

```bash
EXPECTED_PATTERNS=(
    "cache/pages/*/index.js"
    "cache/pages/*/index.server.js"
    "cache/pages/*/index.server.js.map"
    "pages/*/index.js.js"
    "pages/*/index.js.js.map"
)
```

### CSS Embedding Check

```bash
CSS_SEPARATE_FILES_PATTERNS=(
    "pages/*/index.js.css"
    "cache/pages/*/index.server.css"
)
```

To modify the test expectations, simply update these arrays in the test script.
