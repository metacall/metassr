import React from "react";

import { DocsShell } from "../../../components/docs-shell";
import type { DocsTocItem } from "../../../components/docs-shell";

const toc: DocsTocItem[] = [
	{ id: "overview", label: "Overview" },
	{ id: "installation", label: "Installation" },
	{ id: "containers", label: "Containers" },
	{ id: "folder-structure", label: "Folder structure" },
	{ id: "cli", label: "Command line" },
	{ id: "getting-help", label: "Getting help" },
];

export default function GettingStarted() {
	return (
		<DocsShell
			title="Getting Started"
			description="Install MetaSSR, learn the project layout, and run your first app."
			current="getting-started"
			sourcePath="docs/getting-started/README.md"
			toc={toc}
		>
			<h2 id="overview">Overview</h2>
			<p>
				MetaSSR is a framework for building Server-Side Rendered (SSR) web applications on
				top of <a href="https://github.com/metacall/core">MetaCall</a>. It was developed as a
				real-world use case for MetaCall and polyglot programming.
			</p>
			<p>
				This guide walks through installation, containers, the default folder structure and
				the command line interface.
			</p>

			<h2 id="installation">Installation</h2>
			<p>
				The installation guide covers prerequisites, building MetaSSR from source, and
				creating your first project.
			</p>
			<ul>
				<li>Prerequisites and system requirements</li>
				<li>Building and installing MetaSSR from source</li>
				<li>Creating a project with the CLI</li>
			</ul>
			<p>
				Read the <a href="/docs/getting-started/installation">installation guide</a>.
			</p>

			<h2 id="containers">Containers</h2>
			<p>
				If you would rather not install Node and the CLI by hand, package your app with the
				MetaSSR app image. The image already contains Node, npm and the MetaSSR CLI.
			</p>
			<p>
				Read the <a href="/docs/getting-started/containers">containers guide</a>.
			</p>

			<h2 id="folder-structure">Folder structure</h2>
			<p>
				Understanding the folder structure is the fastest way to find your way around a
				MetaSSR project.
			</p>
			<ul>
				<li>The root directory and its contents</li>
				<li>
					Important directories such as <code>src</code>, <code>static</code> and{" "}
					<code>dist</code>
				</li>
				<li>
					Special files such as <code>_app</code>, <code>_head</code> and{" "}
					<code>_notfound</code>
				</li>
			</ul>
			<p>
				Explore the <a href="/docs/getting-started/folder-structure">folder structure guide</a>.
			</p>

			<h2 id="cli">Command line</h2>
			<p>
				The MetaSSR CLI manages the whole project lifecycle: building, serving, development
				and scaffolding.
			</p>
			<ul>
				<li>Global options available with any command</li>
				<li>
					Detailed descriptions of <code>build</code>, <code>start</code>, <code>dev</code>{" "}
					and <code>create</code>
				</li>
				<li>Examples of common use cases</li>
			</ul>
			<p>
				Read the <a href="/docs/getting-started/cli">command line reference</a>.
			</p>

			<h2 id="getting-help">Getting help</h2>
			<p>
				If you encounter an issue or have a question, reach out to the community or open an
				issue in the repository:
			</p>
			<ul>
				<li>
					<a
						href="https://github.com/metacall/metassr/issues"
						target="_blank"
						rel="noopener noreferrer"
					>
						GitHub issues
					</a>
				</li>
				<li>
					<a
						href="https://github.com/metacall/metassr"
						target="_blank"
						rel="noopener noreferrer"
					>
						MetaSSR on GitHub
					</a>
				</li>
				<li>
					<a
						href="https://github.com/metacall/core"
						target="_blank"
						rel="noopener noreferrer"
					>
						MetaCall on GitHub
					</a>
				</li>
			</ul>
		</DocsShell>
	);
}
