import React from "react";

import { CodeBlock } from "../../../components/code-block";
import { DocsShell } from "../../../components/docs-shell";
import type { DocsTocItem } from "../../../components/docs-shell";

const toc: DocsTocItem[] = [
	{ id: "overview", label: "Overview" },
	{ id: "root-directory", label: "Root directory" },
	{ id: "src", label: "src" },
	{ id: "pages", label: "pages" },
	{ id: "api", label: "api" },
	{ id: "special-files", label: "Special files" },
	{ id: "static", label: "static" },
	{ id: "dist", label: "dist" },
];

export default function FolderStructure() {
	return (
		<DocsShell
			title="Folder structure"
			description="The default layout of a MetaSSR project and what each directory is for."
			current="folder-structure"
			section={{ label: "Getting Started", href: "/docs#getting-started" }}
			sourcePath="docs/getting-started/folder-structure.md"
			toc={toc}
		>
			<p>
				Understanding the folder structure of a MetaSSR project is essential for effective
				development. This guide describes the default structure and the purpose of each
				directory and file.
			</p>

			<h2 id="overview">Overview</h2>
			<p>
				When you create a new MetaSSR project, the framework sets up a standard folder
				structure to organize your application logic, static files, build outputs and
				configurations.
			</p>

			<figure className="docsFigure">
				<img
					src="/static/assets/folder-structure.png"
					alt="MetaSSR project folder structure overview"
				/>
			</figure>

			<h2 id="root-directory">Root directory</h2>
			<p>
				The root directory contains the core configuration files and directories necessary
				for your project. It typically looks like this:
			</p>

			<CodeBlock language="text">
				{`my-metassr-project/
│
├── src/
├── static/
├── dist/
├── node_modules/
├── metassr.toml
├── package.json
└── README.md`}
			</CodeBlock>

			<ul>
				<li>
					<strong>metassr.toml</strong>: Optional project configuration (build type and
					output directory, server port, debug mode). CLI flags override the values set
					here. See the <a href="/docs/getting-started/cli">CLI documentation</a>.
				</li>
			</ul>

			<h2 id="src">src</h2>
			<p>
				The <code>src</code> directory contains the main source code for your application:
				server-side logic, React components and other core functionality.
			</p>

			<CodeBlock language="text">
				{`my-metassr-project/
└── src/
    ├── pages/
    ├── api/
    ├── _head.jsx
    └── _app.jsx`}
			</CodeBlock>

			<ul>
				<li>
					<strong>_app.jsx</strong>: The entry point for your application.
				</li>
				<li>
					<strong>_head.jsx</strong>: Contains the content of the HTML header for global
					pages.
				</li>
			</ul>

			<h2 id="pages">pages</h2>
			<p>
				The <code>pages</code> directory contains the React components that represent
				different pages. Each file maps to a route.
			</p>

			<CodeBlock language="text">
				{`my-metassr-project/
└── src/
    └── pages/
        ├── index.jsx
        └── about.jsx`}
			</CodeBlock>

			<ul>
				<li>
					<strong>index.jsx</strong>: The homepage of your application.
				</li>
				<li>
					<strong>about.jsx</strong>: A secondary page.
				</li>
			</ul>

			<p>
				These files are automatically mapped to routes: <code>/</code> for{" "}
				<code>index.jsx</code> and <code>/about</code> for <code>about.jsx</code>.
			</p>

			<h2 id="api">api</h2>
			<p>
				The <code>api</code> directory contains server-side API route handlers. Each file
				maps to an HTTP endpoint under <code>/api/</code> and can be written in any language
				supported by the installed MetaSSR loaders (for example <code>.js</code>,{" "}
				<code>.ts</code> or <code>.py</code>).
			</p>

			<CodeBlock language="text">
				{`my-metassr-project/
└── src/
    └── api/
        ├── hello.js
        └── pygreet.py`}
			</CodeBlock>

			<ul>
				<li>
					<strong>hello.js</strong>: A JavaScript handler served at <code>/api/hello</code>.
				</li>
				<li>
					<strong>pygreet.py</strong>: A Python handler served at <code>/api/pygreet</code>.
				</li>
			</ul>

			<p>
				See <a href="/docs/route-handlers">Route Handlers</a> for the handler contract,
				supported methods and the full request/response format.
			</p>

			<h2 id="special-files">Special files</h2>
			<p>
				MetaSSR uses several special files that customize the behavior and appearance of your
				application across pages:
			</p>

			<ul>
				<li>
					<strong>_app.jsx</strong>: The main entry point for your application. It wraps all
					pages, the layout and other shared functionality. Changes here apply across the
					whole application.
				</li>
				<li>
					<strong>_head.jsx</strong>: The content for the HTML <code>&lt;head&gt;</code> tag
					included on every page. Use it for global meta tags, styles and scripts.
				</li>
				<li>
					<strong>pages/_notfound.jsx</strong>: A special page component that handles 404
					errors when a user navigates to a route that doesn't exist. It provides a custom
					error page instead of a generic browser error.
				</li>
			</ul>

			<CodeBlock language="text">
				{`my-metassr-project/
└── src/
    ├── _head.jsx
    ├── _app.jsx
    └── pages/
        ├── _notfound.jsx
        ├── index.jsx
        └── about.jsx`}
			</CodeBlock>

			<h2 id="static">static</h2>
			<p>
				The <code>static</code> directory holds static assets such as images, fonts and other
				files that won't change during runtime. These files are served directly to the
				client.
			</p>

			<CodeBlock language="text">
				{`my-metassr-project/
└── static/
    ├── images/
    ├── css/
    └── favicon.ico`}
			</CodeBlock>

			<p>
				The directory is served under the <code>/static/</code> endpoint:
			</p>

			<CodeBlock language="text">{`localhost:<PORT>/static/favicon.ico`}</CodeBlock>

			<h2 id="dist">dist</h2>
			<p>
				The <code>dist</code> directory is where the compiled output is stored after running{" "}
				<a href="/docs/getting-started/cli#build">the build command</a>. It contains the
				optimized assets and code used to render your application on the server.
			</p>
			<p>
				Client JavaScript and CSS in <code>dist/pages/</code> are served at{" "}
				<code>/_metassr/pages/</code>; <code>/dist/</code> is not reserved and can be used for
				page routes. <code>dist/server/</code>, <code>dist/cache/</code>, and{" "}
				<code>dist/manifest.json</code> remain private, and production returns{" "}
				<code>404</code> for <code>.map</code> files. Rebuild existing static exports to update
				their asset URLs.
			</p>

			<CodeBlock language="text">
				{`dist/
├── cache
│   ├── head.js
│   ├── head.js.map
│   └── pages
│       ├── index.js
│       ├── index.server.css
│       ├── index.server.css.map
│       ├── index.server.js
│       ├── index.server.js.map
│       └── _notfound
│           ├── index.js
│           ├── index.server.css
│           ├── index.server.css.map
│           ├── index.server.js
│           └── index.server.js.map
├── manifest.json
└── pages
    ├── index.js.css
    ├── index.js.css.map
    ├── index.js.js
    ├── index.js.js.map
    └── _notfound
        ├── index.js.css
        ├── index.js.css.map
        ├── index.js.js
        └── index.js.js.map`}
			</CodeBlock>

			<hr />

			<p>
				With this layout in mind, you can keep a clean and scalable codebase as your
				application grows.
			</p>
		</DocsShell>
	);
}
