use anyhow::{anyhow, Result};
use dunce;
use lazy_static::lazy_static;
use metacall::{load, metacall_no_arg};
use metassr_utils::{cache_dir::CacheDir, checker::CheckerState, js_path::to_js_path};
use std::{collections::HashMap, path::PathBuf, sync::Mutex};

lazy_static! {
    static ref IS_HEAD_SCRIPT_LOADED: Mutex<CheckerState> = Mutex::new(CheckerState::default());
}

pub struct HeadRenderer {
    cache_dir: CacheDir,
}

impl HeadRenderer {
    pub fn new(cache_dir: CacheDir) -> Self {
        Self { cache_dir }
    }

    pub fn render(&mut self) -> Result<String> {
        let mut guard = IS_HEAD_SCRIPT_LOADED.lock().unwrap();
        if !guard.is_true() {
            // Load the bundled head from dist/server/head.js (esbuild output location)
            let bundle_path = self
                .cache_dir
                .path()
                .parent()
                .ok_or_else(|| anyhow!("Cannot resolve dist path from cache dir"))?
                .join("server")
                .join("head.js");

            let _ = load::from_single_file(load::Tag::NodeJS, &bundle_path, None);
            guard.make_true()
        }
        drop(guard);

        match metacall_no_arg::<String>("render_head") {
            Err(e) => Err(anyhow!("Couldn't render head: {e:?}")),
            Ok(out) => Ok(out),
        }
    }

    /// Generates the head bundling target for inclusion in a combined build.
    /// The returned entry uses a `cache/` prefix so it outputs to `dist/cache/head.js`
    /// when bundled with the main dist output directory.
    pub fn generate_target(
        head_path: &PathBuf,
        cache_dir: &mut CacheDir,
    ) -> Result<HashMap<String, String>> {
        let script = format!(
            r#"
import Head from "{}"
import {{ renderToString }} from "react-dom/server"
import React from "react"

export function render_head() {{
    return renderToString(<Head />);
}}
                "#,
            to_js_path(&dunce::canonicalize(head_path)?)
        );

        let path = cache_dir.insert("head.js", script.as_bytes())?;
        let fullpath = to_js_path(&dunce::canonicalize(&path)?);

        // Entry name "server/head" => esbuild outputs to dist/server/head.js (no collision)
        Ok(HashMap::from([("server/head".to_string(), fullpath)]))
    }
}
