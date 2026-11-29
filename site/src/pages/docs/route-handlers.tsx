import React from "react";

import { CodeBlock } from "../../components/code-block";
import { DocsShell } from "../../components/docs-shell";
import type { DocsTocItem } from "../../components/docs-shell";

const toc: DocsTocItem[] = [
	{ id: "quick-start", label: "Quick start" },
	{ id: "file-conventions", label: "File conventions" },
	{ id: "loaders", label: "Loaders" },
	{ id: "handler-convention", label: "Handler convention" },
	{ id: "request", label: "The request object" },
	{ id: "response", label: "The response object" },
	{ id: "examples", label: "Examples" },
	{ id: "errors-and-limits", label: "Errors and limits" },
	{ id: "deployment", label: "Deployment" },
];

export default function RouteHandlers() {
	return (
		<DocsShell
			title="Route Handlers"
			description="Build polyglot API endpoints in src/api with JavaScript, TypeScript or Python."
			current="route-handlers"
			section={{ label: "API Reference", href: "/docs#api-reference" }}
			sourcePath="site/src/pages/docs/route-handlers.tsx"
			toc={toc}
		>
			<p>
				A route handler is an API endpoint that lives in <code>src/api/</code>. The file
				extension selects the MetaCall loader that runs the handler, so one application can
				serve JavaScript, TypeScript and Python endpoints side by side.
			</p>
			<p>
				Route handlers return data, not React. Use a page for rendered UI and a route handler
				for JSON, webhooks, database access and other server-side work.
			</p>

			<h2 id="quick-start">Quick start</h2>
			<p>
				Create <code>src/api/hello.js</code>:
			</p>

			<CodeBlock language="javascript">
				{`function GET() {
  return JSON.stringify({
    status: 200,
    body: { message: "Hello from MetaSSR!" },
  });
}

module.exports = { GET };`}
			</CodeBlock>

			<p>
				Start the server with <code>metassr dev</code> or <code>metassr start</code>, then
				request the endpoint:
			</p>

			<CodeBlock language="shell">
				{`curl http://localhost:3000/api/hello

{"message":"Hello from MetaSSR!"}`}
			</CodeBlock>

			<h2 id="file-conventions">File conventions</h2>
			<p>
				The route path comes from the file path inside <code>src/api/</code>, with the
				extension removed:
			</p>

			<CodeBlock language="text">
				{`src/
└── api/
    ├── hello.js        -> /api/hello
    ├── pygreet.py      -> /api/pygreet
    └── users/
        └── list.js     -> /api/users/list`}
			</CodeBlock>

			<ul>
				<li>Directories are scanned recursively, so nesting adds path segments.</li>
				<li>
					Only the file stem becomes the last segment: <code>users/index.js</code> is{" "}
					<code>/api/users/index</code>, not <code>/api/users</code>.
				</li>
				<li>
					There is no dynamic-segment syntax for API routes yet. Directory names are
					literal, and <code>request.params</code> is always an empty object. Use the query
					string or request body to pass values.
				</li>
				<li>
					API routes are registered when the server starts (<code>metassr dev</code> or{" "}
					<code>metassr start</code>). They are not baked into <code>dist/</code>, so a
					plain static host that only receives the exported files cannot serve them.
				</li>
			</ul>

			<div className="docsCallout">
				<strong>Serving a static build?</strong> <code>metassr start --serve</code> still
				scans <code>src/api</code> and registers API routes. Uploading the exported static
				files to GitHub Pages, S3 or another static host does not.
			</div>

			<h2 id="loaders">Loaders</h2>
			<p>
				The npm runtime payload decides which loaders are available. Check the installed
				payload with:
			</p>

			<CodeBlock language="shell">{`npm view metassr loaders`}</CodeBlock>

			<table className="docsTable">
				<thead>
					<tr>
						<th scope="col">Extension</th>
						<th scope="col">Loader</th>
						<th scope="col">Status</th>
						<th scope="col">Dependencies</th>
					</tr>
				</thead>
				<tbody>
					<tr>
						<td>
							<code>.js</code>
						</td>
						<td>Node.js</td>
						<td>Shipped</td>
						<td>
							<code>package.json</code>
						</td>
					</tr>
					<tr>
						<td>
							<code>.ts</code>
						</td>
						<td>TypeScript</td>
						<td>Shipped loader; route discovery is being fixed</td>
						<td>
							<code>package.json</code>
						</td>
					</tr>
					<tr>
						<td>
							<code>.py</code>
						</td>
						<td>Python 3.14</td>
						<td>Shipped</td>
						<td>
							<code>requirements.txt</code>
						</td>
					</tr>
					<tr>
						<td>
							<code>.rb</code>, <code>.rs</code>, <code>.go</code>
						</td>
						<td>Ruby, Rust, Go</td>
						<td>Reserved — not in the npm payload yet</td>
						<td>
							<code>Gemfile</code>, <code>Cargo.toml</code>, <code>go.mod</code>
						</td>
					</tr>
				</tbody>
			</table>

			<div className="docsCallout">
				<strong>TypeScript note:</strong> the TypeScript loader ships in the payload, but
				route discovery for <code>.ts</code> files landed after the initial API handler.
				If a <code>.ts</code> route is skipped, update MetaSSR or use a <code>.js</code>{" "}
				route with the same handler logic.
			</div>

			<h2 id="handler-convention">Handler convention</h2>
			<p>
				Export top-level functions named after the HTTP methods the route supports:
			</p>

			<ul>
				<li>
					<code>GET</code>, <code>POST</code>, <code>PUT</code> and <code>DELETE</code> are
					registered by the MetaSSR server.
				</li>
				<li>
					<code>HEAD</code> requests are answered by the <code>GET</code> handler when one
					exists.
				</li>
				<li>
					Other methods, including <code>PATCH</code> and <code>OPTIONS</code>, return{" "}
					<code>405 Method Not Allowed</code> unless the server grows support for them.
				</li>
				<li>
					Define a function for every method you expect. The server registers{" "}
					<code>GET</code>, <code>POST</code>, <code>PUT</code> and <code>DELETE</code> for
					each discovered file, so a request for one of those methods whose function is
					missing fails at call time.
				</li>
			</ul>

			<CodeBlock language="javascript">
				{`function GET() {
  return JSON.stringify({ status: 200, body: { ok: true } });
}

function POST(req) {
  return JSON.stringify({ status: 201, body: { created: true } });
}

module.exports = { GET, POST };`}
			</CodeBlock>

			<h2 id="request">The request object</h2>
			<p>
				MetaCall passes the request to your handler as a single JSON-encoded string. Parse it
				first; the parsed value has this shape:
			</p>

			<table className="docsTable">
				<thead>
					<tr>
						<th scope="col">Field</th>
						<th scope="col">Type</th>
						<th scope="col">Description</th>
					</tr>
				</thead>
				<tbody>
					<tr>
						<td>
							<code>url</code>
						</td>
						<td>string</td>
						<td>
							The registered route path, for example <code>/api/hello</code>.
						</td>
					</tr>
					<tr>
						<td>
							<code>method</code>
						</td>
						<td>string</td>
						<td>
							The HTTP method, for example <code>GET</code>.
						</td>
					</tr>
					<tr>
						<td>
							<code>headers</code>
						</td>
						<td>object</td>
						<td>Header names are lowercase; repeated headers keep one value.</td>
					</tr>
					<tr>
						<td>
							<code>query</code>
						</td>
						<td>object</td>
						<td>A flat string map; repeated query keys keep one value.</td>
					</tr>
					<tr>
						<td>
							<code>body</code>
						</td>
						<td>string | null</td>
						<td>
							The raw request body. It is not parsed for you; call{" "}
							<code>JSON.parse</code> when you expect JSON.
						</td>
					</tr>
					<tr>
						<td>
							<code>params</code>
						</td>
						<td>object</td>
						<td>
							Reserved for dynamic segments. Currently always <code>{"{}"}</code>.
						</td>
					</tr>
				</tbody>
			</table>

			<CodeBlock language="javascript">
				{`function POST(req) {
  const request = typeof req === "string" ? JSON.parse(req) : req;
  const payload = request.body ? JSON.parse(request.body) : {};

  return JSON.stringify({
    status: 201,
    body: {
      method: request.method,
      query: request.query,
      received: payload,
    },
  });
}

module.exports = { POST };`}
			</CodeBlock>

			<h2 id="response">The response object</h2>
			<p>
				Return a JSON-encoded string with three fields. In JavaScript and TypeScript use{" "}
				<code>JSON.stringify</code>; in Python use <code>json.dumps</code>.
			</p>

			<table className="docsTable">
				<thead>
					<tr>
						<th scope="col">Field</th>
						<th scope="col">Type</th>
						<th scope="col">Description</th>
					</tr>
				</thead>
				<tbody>
					<tr>
						<td>
							<code>status</code>
						</td>
						<td>number</td>
						<td>Required HTTP status code.</td>
					</tr>
					<tr>
						<td>
							<code>headers</code>
						</td>
						<td>object</td>
						<td>
							Optional response headers. They override the default{" "}
							<code>Content-Type: application/json</code>.
						</td>
					</tr>
					<tr>
						<td>
							<code>body</code>
						</td>
						<td>any JSON value</td>
						<td>
							Serialized as the response body. Use an object or array, not a
							pre-stringified JSON string.
						</td>
					</tr>
				</tbody>
			</table>

			<CodeBlock language="javascript">
				{`function GET() {
  return JSON.stringify({
    status: 200,
    headers: {
      "Cache-Control": "no-store",
      "X-Route": "hello",
    },
    body: { ok: true },
  });
}

module.exports = { GET };`}
			</CodeBlock>

			<ul>
				<li>
					The default response content type is <code>application/json</code>. A{" "}
					<code>Content-Type</code> entry in <code>headers</code> replaces it.
				</li>
				<li>
					Header names and values are validated. Invalid entries are ignored with a warning
					instead of failing the request.
				</li>
				<li>
					The header map holds one value per name. Multiple <code>Set-Cookie</code> values
					cannot be represented in a single response.
				</li>
				<li>
					The <code>body</code> field is JSON-serialized as-is. Returning{" "}
					<code>{'JSON.stringify({ ok: true })'}</code> as <code>body</code> sends a quoted
					JSON string; return <code>{'{ ok: true }'}</code> instead.
				</li>
			</ul>

			<h2 id="examples">Examples</h2>

			<h3>JavaScript GET and POST</h3>
			<CodeBlock language="javascript">
				{`function GET(_req) {
  return JSON.stringify({
    status: 200,
    body: { message: "Hello from MetaSSR API!" },
  });
}

function POST(req) {
  const request = typeof req === "string" ? JSON.parse(req) : req;
  const data = request.body ? JSON.parse(request.body) : {};
  const name = data.name || "anonymous";

  return JSON.stringify({
    status: 201,
    body: {
      message: "Hello, " + name + "!",
      received: data,
    },
  });
}

module.exports = { GET, POST };`}
			</CodeBlock>

			<h3>Python GET and POST</h3>
			<CodeBlock language="python">
				{`# src/api/pygreet.py
import json

def GET(_req):
    return json.dumps({
        "status": 200,
        "body": {"message": "Hello from Python!"},
    })

def POST(req):
    request = json.loads(req) if isinstance(req, str) else req
    data = json.loads(request["body"]) if request.get("body") else {}
    name = data.get("name", "anonymous")

    return json.dumps({
        "status": 201,
        "body": {
            "message": f"Hello, {name}!",
            "received": data,
        },
    })`}
			</CodeBlock>

			<h3>Reading query parameters</h3>
			<CodeBlock language="javascript">
				{`function GET(req) {
  const request = typeof req === "string" ? JSON.parse(req) : req;
  const page = Number(request.query.page || "1");

  return JSON.stringify({
    status: 200,
    body: { page },
  });
}

module.exports = { GET };`}
			</CodeBlock>

			<h2 id="errors-and-limits">Errors and limits</h2>
			<table className="docsTable">
				<thead>
					<tr>
						<th scope="col">Situation</th>
						<th scope="col">Response</th>
					</tr>
				</thead>
				<tbody>
					<tr>
						<td>The file is not discovered (unsupported extension or outside src/api)</td>
						<td>
							<code>404 Not Found</code>
						</td>
					</tr>
					<tr>
						<td>The loader fails to load the script</td>
						<td>
							<code>500 Internal Server Error</code>; the route exists but has no loaded
							handle
						</td>
					</tr>
					<tr>
						<td>
							The method is not registered (for example <code>PATCH</code> or{" "}
							<code>OPTIONS</code>)
						</td>
						<td>
							<code>405 Method Not Allowed</code>
						</td>
					</tr>
					<tr>
						<td>
							The method is registered but its function is missing, the handler throws, or
							it returns invalid JSON
						</td>
						<td>
							<code>500 Internal Server Error</code> with a JSON{" "}
							<code>{"{ \"error\": ... }"}</code> body
						</td>
					</tr>
				</tbody>
			</table>

			<ul>
				<li>Request and response bodies are buffered; streaming and SSE are not supported.</li>
				<li>
					Dynamic API segments and route parameters are not supported yet;{" "}
					<code>request.params</code> is always empty.
				</li>
				<li>
					API routes use the same process as the MetaSSR server, so a handler that aborts
					the process (for example, by calling <code>process.exit</code>) stops the server.
				</li>
			</ul>

			<h2 id="deployment">Deployment</h2>
			<p>
				The generic app image copies <code>src/api/</code> into the runtime image and{" "}
				<code>metassr start</code> registers the routes when the container boots. Keep the
				directory in the image; the build output alone is not enough.
			</p>
			<ul>
				<li>
					JavaScript and TypeScript routes use <code>package.json</code> dependencies from
					the app image.
				</li>
				<li>
					Python routes run on the bundled Python 3.14 runtime. List packages in{" "}
					<code>requirements.txt</code>; the app image installs them into the payload.
				</li>
				<li>
					If you deploy only the exported static files, serve the API separately or run the
					app image with <code>metassr start --serve</code>.
				</li>
			</ul>
		</DocsShell>
	);
}
