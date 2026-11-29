import React from "react";

import { CodeBlock } from "../../../components/code-block";
import { DocsShell } from "../../../components/docs-shell";
import type { DocsTocItem } from "../../../components/docs-shell";

const toc: DocsTocItem[] = [
	{ id: "npm", label: "Install from npm" },
	{ id: "prerequisites", label: "Prerequisites" },
	{ id: "clone", label: "Clone the repository" },
	{ id: "compile", label: "Compile" },
	{ id: "path", label: "Add the CLI to PATH" },
	{ id: "first-project", label: "Create your first project" },
	{ id: "containers", label: "Containers" },
	{ id: "deploy", label: "Deploy" },
	{ id: "conclusion", label: "Conclusion" },
];

export default function Installation() {
	return (
		<DocsShell
			title="Installation"
			description="Install the MetaSSR CLI, build it from source, and create your first project."
			current="installation"
			section={{ label: "Getting Started", href: "/docs#getting-started" }}
			sourcePath="docs/getting-started/installation.md"
			toc={toc}
		>
			<p>
				Welcome to MetaSSR. This guide walks through installing the CLI so you can start
				building with the framework.
			</p>

			<h2 id="npm">Install from npm</h2>
			<p>
				The MetaSSR CLI is published as <code>metassr</code> on npm. It requires Node.js 20
				or newer.
			</p>

			<CodeBlock language="bash">
				{`npm install -g metassr
metassr --version`}
			</CodeBlock>

			<h2 id="prerequisites">Prerequisites</h2>
			<p>To build MetaSSR from source, install the following:</p>
			<ul>
				<li>
					<strong>Git</strong>: v2.25.0 or newer (optional but recommended)
				</li>
				<li>
					<strong>MetaCall</strong>: v0.8.1 or newer
				</li>
				<li>
					<strong>Rust</strong>: v1.76 (optional but recommended)
				</li>
			</ul>
			<p>Verify the tools you already have:</p>

			<CodeBlock language="bash">
				{`rustc --version
git --version`}
			</CodeBlock>

			<h2 id="clone">Clone the repository</h2>

			<CodeBlock language="bash">
				{`git clone https://github.com/metacall/metassr.git metassr
cd metassr`}
			</CodeBlock>

			<h2 id="compile">Compile</h2>
			<p>
				Compile the project with <code>cargo</code>, the Rust package manager:
			</p>

			<CodeBlock language="bash">{`cargo build --release`}</CodeBlock>

			<h2 id="path">Add the CLI to PATH</h2>
			<p>
				Make the binary globally accessible. On Linux, link it into{" "}
				<code>/usr/local/bin</code>:
			</p>

			<CodeBlock language="bash">
				{`sudo ln -s "$(pwd)/target/release/metassr" /usr/local/bin/metassr`}
			</CodeBlock>

			<h2 id="first-project">Create your first project</h2>
			<p>Scaffold a new application:</p>

			<CodeBlock language="bash">{`metassr create my-app
cd my-app
npm install`}</CodeBlock>

			<h2 id="containers">Containers</h2>
			<p>
				Instead of installing Node and the CLI by hand, you can package your app with the
				MetaSSR app image, which already has them. See the{" "}
				<a href="/docs/getting-started/containers">containers guide</a> for the full build and
				run flow.
			</p>

			<h2 id="deploy">Deploy</h2>
			<p>
				The generic app image builds your application and serves it on port 8080. The build
				context is your app directory:
			</p>

			<CodeBlock language="bash">
				{`docker build -f docker/app.Dockerfile -t my-app path/to/my-app
docker run --rm -p 8080:8080 my-app`}
			</CodeBlock>

			<p>
				See <a href="/docs/getting-started/containers">Containers</a> for build types, version
				pinning and the runtime layout.
			</p>

			<h2 id="conclusion">Conclusion</h2>
			<p>
				You have installed MetaSSR and created your first project. Continue with the{" "}
				<a href="/docs">documentation overview</a> or read the{" "}
				<a href="/docs/getting-started/folder-structure">folder structure guide</a>.
			</p>
			<p>
				If you encounter an issue, open an issue on{" "}
				<a
					href="https://github.com/metacall/metassr/issues"
					target="_blank"
					rel="noopener noreferrer"
				>
					GitHub
				</a>
				.
			</p>
		</DocsShell>
	);
}
