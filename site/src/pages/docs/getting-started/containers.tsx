import React from "react";

import { CodeBlock } from "../../../components/code-block";
import { DocsShell } from "../../../components/docs-shell";
import type { DocsTocItem } from "../../../components/docs-shell";

const toc: DocsTocItem[] = [
	{ id: "the-image", label: "The image" },
	{ id: "what-it-is", label: "What the app image is" },
	{ id: "building", label: "Building your app image" },
	{ id: "ci", label: "CI" },
	{ id: "notes", label: "Notes" },
];

export default function Containers() {
	return (
		<DocsShell
			title="Containers"
			description="Package and run a MetaSSR app with the generic app image."
			current="containers"
			section={{ label: "Getting Started", href: "/docs#getting-started" }}
			sourcePath="docs/getting-started/docker.md"
			toc={toc}
		>
			<p>
				MetaSSR can run in a container, so you don't have to install Node and the CLI by
				hand on every machine.
			</p>

			<div className="docsCallout">
				<strong>Status:</strong> the app image is available for linux/amd64.
			</div>

			<h2 id="the-image">The image</h2>
			<p>There is one kind of image:</p>
			<ul>
				<li>
					<strong>App image</strong> — your built app, packaged with Node + npm and the{" "}
					<code>metassr</code> CLI (installed from npm). No source, no Rust toolchain.
				</li>
			</ul>
			<p>
				People building MetaSSR itself use <code>Dockerfile.dev</code> instead.
			</p>

			<h2 id="what-it-is">What the app image is</h2>
			<p>
				Think of it as a machine that already has MetaSSR installed, ready to serve your app:
			</p>

			<table className="docsTable">
				<tbody>
					<tr>
						<th scope="row">Base OS</th>
						<td>Debian 13 (trixie)</td>
					</tr>
					<tr>
						<th scope="row">Node / npm</th>
						<td>v22</td>
					</tr>
					<tr>
						<th scope="row">MetaSSR CLI</th>
						<td>
							<code>metassr</code> from npm, on <code>PATH</code>
						</td>
					</tr>
					<tr>
						<th scope="row">Working dir</th>
						<td>
							<code>/app</code>
						</td>
					</tr>
				</tbody>
			</table>

			<p>
				It is the same set of dependencies the{" "}
				<a href="/docs/getting-started/installation">installation guide</a> asks you to
				install by hand, just baked into an image. It installs the published{" "}
				<code>metassr</code> package with <code>npm install -g metassr</code>, which bundles
				the MetaCall runtime, Node loader and esbuild (<code>@metassr/linux-x64-gnu</code>).
			</p>
			<p>
				The npm runtime payload ships MetaCall's Node, TypeScript and Python loaders; Python
				API routes run on the bundled Python 3.14 runtime. See{" "}
				<a href="/docs/route-handlers">Route Handlers</a> for the API route contract.
			</p>
			<p>It is NOT:</p>
			<ul>
				<li>an installer — it doesn't put <code>metassr</code> on your host;</li>
				<li>
					an image for building and developing MetaSSR itself (that's{" "}
					<code>Dockerfile.dev</code>).
				</li>
			</ul>

			<h2 id="building">Building your app image</h2>
			<p>
				One generic Dockerfile covers any app: <code>docker/app.Dockerfile</code>. The build
				context is your app directory.
			</p>

			<CodeBlock language="bash">
				{`docker build -f docker/app.Dockerfile -t my-app path/to/my-app
docker run --rm -p 8080:8080 my-app`}
			</CodeBlock>

			<p>
				The build stage installs the app's npm dependencies and runs{" "}
				<code>metassr build</code>. The runtime stage copies <code>dist/</code>,{" "}
				<code>src/api</code> and <code>metassr.toml</code> (plus <code>static/</code> if you
				have it) into a fresh image.
			</p>
			<p>
				<code>BUILD_TYPE</code> selects the build target and how the runtime serves it:
			</p>
			<ul>
				<li>
					<code>ssr</code> (default) — <code>metassr build -t ssr</code>, served with{" "}
					<code>metassr start</code>.
				</li>
				<li>
					<code>ssg</code> — <code>metassr build -t ssg</code>, served as static files with{" "}
					<code>metassr start --serve</code>.
				</li>
			</ul>

			<CodeBlock language="bash">
				{`docker build --build-arg BUILD_TYPE=ssg -f docker/app.Dockerfile -t my-app-ssg path/to/my-app`}
			</CodeBlock>

			<p>
				<code>METASSR_VERSION</code> pins the <code>metassr</code> npm package version. It
				defaults to a published release; pass it explicitly for reproducible builds:
			</p>

			<CodeBlock language="bash">
				{`docker build --build-arg METASSR_VERSION=1.0.0-alpha.1 -f docker/app.Dockerfile -t my-app path/to/my-app`}
			</CodeBlock>

			<p>Two things to remember:</p>
			<ul>
				<li>
					<code>metassr start</code> scans <code>src/api</code> to register API routes, so
					the runtime image needs that directory too.
				</li>
				<li>
					JavaScript (and TypeScript) API routes work in containers; Python API routes run
					on the bundled Python 3.14 — list their packages in <code>requirements.txt</code>{" "}
					and the app image installs them.
				</li>
			</ul>

			<h2 id="ci">CI</h2>
			<p>
				The{" "}
				<a
					href="https://github.com/metacall/metassr/blob/master/.github/workflows/docker.yml"
					target="_blank"
					rel="noopener noreferrer"
				>
					Docker workflow
				</a>{" "}
				builds and smoke-tests the SSR app image, the SSG app image and the{" "}
				<code>sales-dashboard</code> example. The{" "}
				<a
					href="https://github.com/metacall/metassr/blob/master/.github/workflows/pages.yml"
					target="_blank"
					rel="noopener noreferrer"
				>
					Deploy Site workflow
				</a>{" "}
				builds the SSG output for this site. Both pin <code>METASSR_VERSION</code> to the
				version in <code>npm/cli/package.json</code>.
			</p>

			<h2 id="notes">Notes</h2>
			<ul>
				<li>
					<strong>Architecture:</strong> linux/amd64 only for now because the npm runtime
					payload is linux-x64 (glibc); linux/arm64 is tracked in{" "}
					<a
						href="https://github.com/metacall/metassr/issues/193"
						target="_blank"
						rel="noopener noreferrer"
					>
						#193
					</a>
					.
				</li>
			</ul>
		</DocsShell>
	);
}
