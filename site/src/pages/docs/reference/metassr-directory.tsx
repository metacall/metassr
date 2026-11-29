import React from "react";

import { DocsShell } from "../../../components/docs-shell";
import type { DocsTocItem } from "../../../components/docs-shell";

const toc: DocsTocItem[] = [
	{ id: "configurations", label: "runtime/configurations" },
	{ id: "bundler", label: "vendor/bundler" },
	{ id: "removing", label: "Removing it" },
];

export default function MetassrDirectory() {
	return (
		<DocsShell
			title="The .metassr directory"
			description="State kept by the npm-installed MetaSSR CLI between runs."
			current="metassr-directory"
			section={{ label: "Reference", href: "/docs#reference" }}
			sourcePath="docs/metassr-directory.md"
			toc={toc}
		>
			<p>
				<code>~/.metassr</code> holds declared state for the MetaSSR CLI installed by npm.
				The npm packages are read-only, so anything that has to be written down between runs
				lives here instead.
			</p>
			<p>There are two things in it:</p>

			<h2 id="configurations">~/.metassr/runtime/configurations</h2>
			<p>
				MetaCall reads its loader configuration from the path in the{" "}
				<code>CONFIGURATION_PATH</code> environment variable. The entries are absolute paths
				to files inside the installed payload, so they cannot be baked into the binary. The{" "}
				<a
					href="https://github.com/metacall/metassr/tree/master/npm/cli/bin"
					target="_blank"
					rel="noopener noreferrer"
				>
					JavaScript shim
				</a>{" "}
				writes them on every run, which only takes a moment because they are a few kilobytes.
			</p>
			<p>There are two files:</p>
			<ul>
				<li>
					<code>global.json</code> — points to which loader configurations to use.
				</li>
				<li>
					<code>node_loader.json</code> — points to the shared library{" "}
					<code>libnode.so</code> and at the payload's <code>node_modules</code>.
				</li>
			</ul>
			<p>
				Nothing in the Rust code writes these files. Before the npm package existed, the
				MetaCall installer supplied equivalent files under{" "}
				<code>/gnu/share/metacall/configurations/</code>.
			</p>
			<p>So it's more of a declarative way instead of an imperative (CLI-driven) one.</p>

			<h2 id="bundler">~/.metassr/vendor/bundler</h2>
			<p>
				<code>metassr build</code> bundles the application with esbuild, and esbuild has to
				live somewhere the user can write to, so it is copied into the home directory.
			</p>
			<p>Two separate places manage this directory:</p>
			<ol>
				<li>
					The JavaScript shim (during installing MetaSSR via npm) copies{" "}
					<code>vendor/bundler</code> out of the payload when the <code>package.json</code>{" "}
					there differs. This is the normal path and it works without network access.
				</li>
				<li>
					<a
						href="https://github.com/metacall/metassr/blob/master/crates/metassr-bundler/src/vendor.rs"
						target="_blank"
						rel="noopener noreferrer"
					>
						<code>crates/metassr-bundler/src/vendor.rs</code>
					</a>{" "}
					checks the same directory before building. If <code>node_modules/esbuild</code>{" "}
					is missing or the version does not match, it runs <code>npm install</code>.
				</li>
			</ol>
			<p>
				The Rust check is a fallback for when the payload copy is missing. Normally the shim
				has already populated the directory, so the Rust code finds everything it needs and
				does nothing.
			</p>

			<h2 id="removing">Removing it</h2>
			<p>
				Uninstalling the npm packages does not remove <code>~/.metassr</code>. Deleting it by
				hand is safe; the shim recreates what it needs on the next run.
			</p>
		</DocsShell>
	);
}
