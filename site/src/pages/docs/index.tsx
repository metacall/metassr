import React from "react";

import { DocsShell } from "../../components/docs-shell";

export default function DocsIndex() {
	return (
		<DocsShell
			title="Documentation"
			description="Everything you need to install, build and run MetaSSR applications."
			current="index"
		>
			<p>
				MetaSSR is a Server-Side Rendering framework built on{" "}
				<a href="https://github.com/metacall/core">MetaCall</a>. API routes are polyglot: the
				file extension in <code>src/api/</code> selects the language and runtime that handles
				the request.
			</p>
			<p>We now support NodeJs, TypeScript, and Python.</p>

			<h2 id="getting-started">Getting Started</h2>
			<div className="docsCards">
				<a className="docsCard" href="/docs/getting-started">
					<span className="docsCardTitle">Getting Started</span>
					<span className="docsCardText">
						An overview of installation, containers, the project layout and the CLI.
					</span>
				</a>
				<a className="docsCard" href="/docs/getting-started/installation">
					<span className="docsCardTitle">Installation</span>
					<span className="docsCardText">
						Install the CLI from npm, build it from source, and create your first project.
					</span>
				</a>
				<a className="docsCard" href="/docs/getting-started/containers">
					<span className="docsCardTitle">Containers</span>
					<span className="docsCardText">
						Package and run an app with the generic MetaSSR app image.
					</span>
				</a>
				<a className="docsCard" href="/docs/getting-started/cli">
					<span className="docsCardTitle">Command line</span>
					<span className="docsCardText">
						Global options and the <code>build</code>, <code>start</code>, <code>dev</code>{" "}
						and <code>create</code> commands.
					</span>
				</a>
				<a className="docsCard" href="/docs/getting-started/folder-structure">
					<span className="docsCardTitle">Folder structure</span>
					<span className="docsCardText">
						The default layout of <code>src</code>, <code>static</code>, <code>dist</code>{" "}
						and the special files.
					</span>
				</a>
			</div>

			<h2 id="api-reference">API Reference</h2>
			<div className="docsCards">
				<a className="docsCard" href="/docs/route-handlers">
					<span className="docsCardTitle">Route Handlers</span>
					<span className="docsCardText">
						Build JavaScript, TypeScript and Python API endpoints under <code>/api/</code>,
						with the full request and response contract.
					</span>
				</a>
			</div>

			<h2 id="reference">Reference</h2>
			<div className="docsCards">
				<a className="docsCard" href="/docs/reference/metassr-directory">
					<span className="docsCardTitle">The .metassr directory</span>
					<span className="docsCardText">
						The runtime configurations and vendor bundler state kept by the npm CLI.
					</span>
				</a>
			</div>

			<h2 id="contributing">Contributing</h2>
			<p>
				Contributions are welcome. Read the{" "}
				<a
					href="https://github.com/metacall/metassr/blob/master/CONTRIBUTING.md"
					target="_blank"
					rel="noopener noreferrer"
				>
					contributing guide
				</a>{" "}
				and the{" "}
				<a
					href="https://github.com/metacall/metassr/blob/master/CODE_OF_CONDUCT.md"
					target="_blank"
					rel="noopener noreferrer"
				>
					code of conduct
				</a>{" "}
				before opening a pull request.
			</p>
		</DocsShell>
	);
}
