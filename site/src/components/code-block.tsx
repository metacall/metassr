import React, { ReactNode } from "react";

interface CodeBlockProps {
	language?: string;
	children: ReactNode;
}

export function CodeBlock({ language, children }: CodeBlockProps) {
	return (
		<figure className="docsCode">
			{language ? <figcaption className="docsCodeLang">{language}</figcaption> : null}
			<pre>
				<code>{children}</code>
			</pre>
		</figure>
	);
}
