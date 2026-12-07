import React, { ReactNode } from "react";

export interface DocsTocItem {
	id: string;
	label: string;
}

export type DocsPage =
	| "index"
	| "getting-started"
	| "installation"
	| "containers"
	| "cli"
	| "folder-structure"
	| "route-handlers"
	| "metassr-directory";

interface DocsSection {
	label: string;
	href: string;
}

interface DocsShellProps {
	title: string;
	description: string;
	current: DocsPage;
	section?: DocsSection;
	sourcePath?: string;
	toc?: DocsTocItem[];
	children: ReactNode;
}

const navGroups: { title: string; links: { id: DocsPage; label: string; href: string }[] }[] = [
	{
		title: "Documentation",
		links: [{ id: "index", label: "Overview", href: "/docs" }],
	},
	{
		title: "Getting Started",
		links: [
			{
				id: "getting-started",
				label: "Getting Started",
				href: "/docs/getting-started",
			},
			{
				id: "installation",
				label: "Installation",
				href: "/docs/getting-started/installation",
			},
			{
				id: "containers",
				label: "Containers",
				href: "/docs/getting-started/containers",
			},
			{
				id: "cli",
				label: "Command line",
				href: "/docs/getting-started/cli",
			},
			{
				id: "folder-structure",
				label: "Folder structure",
				href: "/docs/getting-started/folder-structure",
			},
		],
	},
	{
		title: "API Reference",
		links: [
			{
				id: "route-handlers",
				label: "Route Handlers",
				href: "/docs/route-handlers",
			},
		],
	},
	{
		title: "Reference",
		links: [
			{
				id: "metassr-directory",
				label: "The .metassr directory",
				href: "/docs/reference/metassr-directory",
			},
		],
	},
];

const githubRoot = "https://github.com/metacall/metassr/blob/master";

export function DocsShell({
	title,
	description,
	current,
	section,
	sourcePath,
	toc,
	children,
}: DocsShellProps) {
	return (
		<div className="docs">
			<aside className="docsSidebar">
				<a className="docsBrand" href="/">
					MetaSSR
				</a>

				<nav className="docsNav" aria-label="Documentation">
					{navGroups.map(group => (
						<React.Fragment key={group.title}>
							<p className="docsNavTitle">{group.title}</p>
							{group.links.map(link => (
								<a
									key={link.id}
									className={
										link.id === current ? "docsNavLink isActive" : "docsNavLink"
									}
									href={link.href}
								>
									{link.label}
								</a>
							))}
						</React.Fragment>
					))}
				</nav>

				{toc && toc.length > 0 ? (
					<nav className="docsToc" aria-label="On this page">
						<p className="docsNavTitle">On this page</p>
						{toc.map(item => (
							<a key={item.id} className="docsTocLink" href={`#${item.id}`}>
								{item.label}
							</a>
						))}
					</nav>
				) : null}

				<div className="docsSidebarFooter">
					{sourcePath ? (
						<a
							className="docsSource"
							href={`${githubRoot}/${sourcePath}`}
							target="_blank"
							rel="noopener noreferrer"
						>
							Source on GitHub
						</a>
					) : null}
					<a className="docsBack" href="/">
						← Back to MetaSSR
					</a>
				</div>
			</aside>

			<main className="docsMain">
				<nav className="docsBreadcrumb" aria-label="Breadcrumb">
					<a href="/docs">Docs</a>
					{section ? (
						<>
							<span aria-hidden="true">/</span>
							<a href={section.href}>{section.label}</a>
						</>
					) : null}
					<span aria-hidden="true">/</span>
					<span>{title}</span>
				</nav>
				<h1 className="docsTitle">{title}</h1>
				<p className="docsLead">{description}</p>
				<article className="docsProse">{children}</article>
			</main>
		</div>
	);
}
