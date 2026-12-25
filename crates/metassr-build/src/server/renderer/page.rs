use std::{collections::HashMap, ffi::OsStr, path::PathBuf};

use anyhow::{anyhow, Result};
use serde_json::json;

use metassr_fs_analyzer::dist_dir::PageEntry;
use metassr_utils::cache_dir::CacheDir;

use crate::server::{manifest::Manifest, render_exec::RenderExec};

use super::{head::HeadRenderer, html::HtmlRenderer};

pub struct PageRenderer {
    head: String,
    exec: RenderExec,
    entries: PageEntry,
    assets_dir: PathBuf,
}

impl PageRenderer {
    /// Loads the page render script once. Pair with [`render`](Self::render) to
    /// re-render the page on every request.
    pub fn from_manifest<S: AsRef<OsStr> + ?Sized>(
        manifest_parent: &S,
        route: &str,
    ) -> Result<Self> {
        Self::load_from_manifest(manifest_parent, route, false)
    }

    /// Reloads a rebuilt page render script into a fresh in-memory MetaCall
    /// handle while the previous handle may still be alive.
    pub fn reload_from_manifest<S: AsRef<OsStr> + ?Sized>(
        manifest_parent: &S,
        route: &str,
    ) -> Result<Self> {
        Self::load_from_manifest(manifest_parent, route, true)
    }

    fn load_from_manifest<S: AsRef<OsStr> + ?Sized>(
        manifest_parent: &S,
        route: &str,
        in_memory: bool,
    ) -> Result<Self> {
        let manifest = Manifest::load(manifest_parent)?;

        let cache = CacheDir::new(&manifest.global.cache)?;
        let entry = manifest
            .get(route)
            .ok_or_else(|| anyhow!("No manifest entry found for route: {route}"))?
            .clone();

        let exec = if in_memory {
            RenderExec::from_memory(entry.id, &entry.renderer)?
        } else {
            RenderExec::new(entry.id, &entry.renderer)?
        };
        let head = HeadRenderer::new(&manifest.global.head, cache, false).render(false)?;

        Ok(Self {
            head,
            exec,
            entries: entry.page_entry,
            assets_dir: PathBuf::from(manifest_parent.as_ref()).join("pages"),
        })
    }
    pub fn render(&self) -> Result<String> {
        let body = self.exec.call()?;
        Ok(HtmlRenderer::new(&self.head, &body, &self.entries)
            .with_assets_dir(&self.assets_dir)
            .render()?
            .to_string())
    }

    pub fn render_with_context(
        &self,
        params: &HashMap<String, String>,
        query: &HashMap<String, String>,
    ) -> Result<String> {
        let ctx = json!({
            "params": params,
            "query": query,
        });
        let ctx_json = serde_json::to_string(&ctx)?;
        let body = self.exec.call_with_context(&ctx_json)?;
        Ok(HtmlRenderer::new(&self.head, &body, &self.entries)
            .with_assets_dir(&self.assets_dir)
            .with_props(ctx_json)
            .render()?
            .to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::manifest::{GlobalEntry, Manifest};
    use metassr_fs_analyzer::dist_dir::PageEntry;
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn reload_from_manifest_errors_when_manifest_missing() {
        let tmp = tempfile::TempDir::new().unwrap();
        let err = PageRenderer::reload_from_manifest(tmp.path(), "#root")
            .err()
            .expect("missing manifest should return an error");
        assert!(err.to_string().contains("Failed to read manifest"), "{err}");
    }

    #[test]
    fn reload_from_manifest_errors_when_manifest_unreadable() {
        let tmp = tempfile::TempDir::new().unwrap();
        // Creating a directory at manifest.json causes read_to_string to fail on all platforms.
        fs::create_dir_all(tmp.path().join("manifest.json")).unwrap();
        let err = PageRenderer::reload_from_manifest(tmp.path(), "#root")
            .err()
            .expect("unreadable manifest should return an error");
        assert!(err.to_string().contains("Failed to read manifest"), "{err}");
    }

    #[test]
    fn reload_from_manifest_errors_when_manifest_invalid_json() {
        let tmp = tempfile::TempDir::new().unwrap();
        fs::write(tmp.path().join("manifest.json"), "{ invalid json").unwrap();
        let err = PageRenderer::reload_from_manifest(tmp.path(), "#root")
            .err()
            .expect("invalid JSON manifest should return an error");
        assert!(
            err.to_string().contains("Failed to parse manifest"),
            "{err}"
        );
    }

    #[test]
    fn reload_from_manifest_errors_when_route_missing() {
        let tmp = tempfile::TempDir::new().unwrap();
        let head = tmp.path().join("_head.tsx");
        let cache = tmp.path().join("cache");
        fs::write(&head, "// head").unwrap();
        fs::create_dir_all(&cache).unwrap();

        let global = GlobalEntry::new(&head, &cache).unwrap();
        let mut manifest = Manifest::new(global);
        manifest.insert(
            "home",
            1,
            &PageEntry {
                scripts: vec![],
                styles: vec![],
                path: PathBuf::from("pages/home"),
            },
            tmp.path().join("server/pages/home.js"),
        );
        manifest.write(tmp.path()).unwrap();

        let err = PageRenderer::reload_from_manifest(tmp.path(), "#root")
            .err()
            .expect("missing route should return an error");
        assert!(
            err.to_string()
                .contains("No manifest entry found for route: #root"),
            "{err}"
        );
    }
}
