use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use anyhow::Result;
use dunce;

use super::manifest::Manifest;

fn with_appended_extension(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

fn normalize_path(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn cache_files_for_route(cache_dir: &Path, route: &str) -> [PathBuf; 2] {
    let pages_dir = cache_dir.join("pages");
    let dir = if route == "#root" {
        pages_dir
    } else {
        pages_dir.join(route)
    };
    [dir.join("index.js"), dir.join("index.server.js")]
}

fn server_bundle_artifacts(renderer: &Path) -> [PathBuf; 4] {
    let css = renderer.with_extension("css");
    let css_map = with_appended_extension(&css, ".map");
    [
        renderer.to_path_buf(),
        with_appended_extension(renderer, ".map"),
        css,
        css_map,
    ]
}

fn collect_manifest_files(manifest: &Manifest) -> HashSet<PathBuf> {
    let mut files = HashSet::new();

    for (route, entry) in manifest.routes() {
        for script in &entry.page_entry.scripts {
            files.insert(normalize_path(script));
            files.insert(normalize_path(&with_appended_extension(script, ".map")));
        }
        for style in &entry.page_entry.styles {
            files.insert(normalize_path(style));
            files.insert(normalize_path(&with_appended_extension(style, ".map")));
        }
        if let Some(html) = &entry.static_html {
            files.insert(normalize_path(html));
        }
        for artifact in server_bundle_artifacts(&entry.renderer) {
            files.insert(normalize_path(&artifact));
        }
        for cache_file in cache_files_for_route(&manifest.global.cache, route) {
            files.insert(normalize_path(&cache_file));
        }
    }

    files
}

fn remove_empty_parents(
    mut dir: Option<&Path>,
    stop_dirs: &HashSet<PathBuf>,
    allowed_roots: &[PathBuf],
) {
    while let Some(current_dir) = dir {
        let norm = normalize_path(current_dir);
        if stop_dirs.contains(&norm) || !allowed_roots.iter().any(|root| norm.starts_with(root)) {
            break;
        }
        match fs::remove_dir(current_dir) {
            Ok(()) => dir = current_dir.parent(),
            Err(_) => break,
        }
    }
}

pub fn prune_stale_outputs(
    dist_path: &Path,
    previous: &Manifest,
    current: &Manifest,
) -> Result<()> {
    let keep = collect_manifest_files(current);
    let allowed_roots = vec![
        normalize_path(dist_path),
        normalize_path(&previous.global.cache),
    ];
    let stop_dirs: HashSet<PathBuf> = [
        dist_path.to_path_buf(),
        dist_path.join("pages"),
        dist_path.join("server"),
        dist_path.join("server").join("pages"),
        previous.global.cache.clone(),
        previous.global.cache.join("pages"),
    ]
    .into_iter()
    .map(|p| normalize_path(&p))
    .collect();

    let mut candidates = Vec::new();
    for (route, old_entry) in previous.routes() {
        for script in &old_entry.page_entry.scripts {
            candidates.push(script.clone());
            candidates.push(with_appended_extension(script, ".map"));
        }
        for style in &old_entry.page_entry.styles {
            candidates.push(style.clone());
            candidates.push(with_appended_extension(style, ".map"));
        }
        if let Some(html) = &old_entry.static_html {
            candidates.push(html.clone());
        }
        if !current.routes().contains_key(route) {
            candidates.push(old_entry.page_entry.path.join("index.html"));
        }
        candidates.extend(server_bundle_artifacts(&old_entry.renderer));
        candidates.extend(cache_files_for_route(&previous.global.cache, route));
    }

    for candidate in candidates {
        let norm = normalize_path(&candidate);
        if keep.contains(&norm) {
            continue;
        }
        if candidate.is_file() {
            fs::remove_file(&candidate)?;
            remove_empty_parents(candidate.parent(), &stop_dirs, &allowed_roots);
        }
    }

    Ok(())
}

pub struct StaleStyleGuard {
    backed_up: Vec<(PathBuf, Vec<u8>)>,
    committed: bool,
}

impl StaleStyleGuard {
    pub fn prepare(dist_path: &Path) -> Self {
        let mut backed_up = Vec::new();
        if let Ok(manifest) = Manifest::load(dist_path) {
            for entry in manifest.routes().values() {
                for style in &entry.page_entry.styles {
                    for candidate in [style.clone(), with_appended_extension(style, ".map")] {
                        if let Ok(bytes) = fs::read(&candidate) {
                            backed_up.push((candidate.clone(), bytes));
                            let _ = fs::remove_file(&candidate);
                        }
                    }
                }
            }
        }
        Self {
            backed_up,
            committed: false,
        }
    }

    pub fn commit(mut self) {
        self.committed = true;
    }
}

impl Drop for StaleStyleGuard {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        for (path, bytes) in &self.backed_up {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(path, bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::manifest::{GlobalEntry, Manifest};
    use metassr_fs_analyzer::dist_dir::PageEntry;
    use tempfile::TempDir;

    fn create_route_outputs(
        dist: &Path,
        route: &str,
        with_css: bool,
        with_html: bool,
        with_maps: bool,
    ) -> (PageEntry, PathBuf) {
        let page_dir = if route == "#root" {
            dist.join("pages")
        } else {
            dist.join("pages").join(route)
        };
        fs::create_dir_all(&page_dir).unwrap();

        let script = page_dir.join("index.js.js");
        fs::write(&script, "// client").unwrap();
        if with_maps {
            fs::write(with_appended_extension(&script, ".map"), "{}").unwrap();
        }

        let mut entry = PageEntry::new(dunce::canonicalize(&page_dir).unwrap());
        entry.push_script(&script);

        if with_css {
            let style = page_dir.join("index.js.css");
            fs::write(&style, "body{}").unwrap();
            if with_maps {
                fs::write(with_appended_extension(&style, ".map"), "{}").unwrap();
            }
            entry.push_style(&style);
        }

        if with_html {
            fs::write(page_dir.join("index.html"), "<html></html>").unwrap();
        }

        let server_stem = if route == "#root" { "root" } else { route };
        let renderer = dist
            .join("server")
            .join("pages")
            .join(format!("{server_stem}.js"));
        fs::create_dir_all(renderer.parent().unwrap()).unwrap();
        fs::write(&renderer, "// server").unwrap();
        if with_maps {
            fs::write(with_appended_extension(&renderer, ".map"), "{}").unwrap();
        }
        if with_css {
            let server_css = renderer.with_extension("css");
            fs::write(&server_css, "body{}").unwrap();
            if with_maps {
                fs::write(with_appended_extension(&server_css, ".map"), "{}").unwrap();
            }
        }

        let cache_dir = dist.join("cache");
        for cache_file in cache_files_for_route(&cache_dir, route) {
            fs::create_dir_all(cache_file.parent().unwrap()).unwrap();
            fs::write(&cache_file, "// cache").unwrap();
        }

        (entry, renderer)
    }

    #[test]
    fn prunes_deleted_and_renamed_route_outputs_and_empty_dirs() {
        let tmp = TempDir::new().unwrap();
        let dist = tmp.path().join("dist");
        let head = tmp.path().join("_head.tsx");
        let cache = dist.join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(&head, "// head").unwrap();

        let (root_entry, root_renderer) = create_route_outputs(&dist, "#root", false, true, true);
        let (home_entry, home_renderer) = create_route_outputs(&dist, "home", true, true, true);
        let (article_entry, article_renderer) =
            create_route_outputs(&dist, "blog/$article", false, true, true);

        let global = GlobalEntry::new(&head, &cache).unwrap();
        let mut previous = Manifest::new(global.clone());
        previous.insert("#root", 1, &root_entry, root_renderer.clone());
        previous.insert("home", 2, &home_entry, home_renderer);
        previous.insert("blog/$article", 3, &article_entry, article_renderer);
        previous.mark_static_html();

        let (slug_entry, slug_renderer) =
            create_route_outputs(&dist, "blog/$slug", false, true, true);
        let mut current = Manifest::new(global);
        current.insert("#root", 4, &root_entry, root_renderer);
        current.insert("blog/$slug", 5, &slug_entry, slug_renderer);
        current.mark_static_html();

        prune_stale_outputs(&dist, &previous, &current).unwrap();

        assert!(!dist.join("pages/home").exists());
        assert!(!dist.join("server/pages/home.js").exists());
        assert!(!dist.join("server/pages/home.js.map").exists());
        assert!(!dist.join("server/pages/home.css").exists());
        assert!(!dist.join("server/pages/home.css.map").exists());
        assert!(!dist.join("cache/pages/home").exists());

        assert!(!dist.join("pages/blog/$article").exists());
        assert!(!dist.join("server/pages/blog/$article.js").exists());
        assert!(!dist.join("cache/pages/blog/$article").exists());

        assert!(dist.join("pages/index.js.js").exists());
        assert!(dist.join("pages/index.html").exists());
        assert!(dist.join("pages/blog/$slug/index.js.js").exists());
        assert!(dist.join("pages/blog/$slug/index.html").exists());
        assert!(dist.join("pages").exists());
        assert!(dist.join("server/pages").exists());
        assert!(dist.join("cache/pages").exists());
    }

    #[test]
    fn prunes_stale_ssg_html_when_switching_to_ssr() {
        let tmp = TempDir::new().unwrap();
        let dist = tmp.path().join("dist");
        let head = tmp.path().join("_head.tsx");
        let cache = dist.join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(&head, "// head").unwrap();

        let (root_entry, root_renderer) = create_route_outputs(&dist, "#root", false, true, false);
        let global = GlobalEntry::new(&head, &cache).unwrap();

        let mut previous = Manifest::new(global.clone());
        previous.insert("#root", 1, &root_entry, root_renderer.clone());
        previous.mark_static_html();

        let mut current = Manifest::new(global);
        current.insert("#root", 2, &root_entry, root_renderer);

        prune_stale_outputs(&dist, &previous, &current).unwrap();

        assert!(!dist.join("pages/index.html").exists());
        assert!(dist.join("pages/index.js.js").exists());
    }

    #[test]
    fn prunes_deleted_ssg_page_even_from_legacy_manifest_without_static_html() {
        let tmp = TempDir::new().unwrap();
        let dist = tmp.path().join("dist");
        let head = tmp.path().join("_head.tsx");
        let cache = dist.join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(&head, "// head").unwrap();

        let (root_entry, root_renderer) = create_route_outputs(&dist, "#root", false, true, false);
        let (home_entry, home_renderer) = create_route_outputs(&dist, "home", false, true, false);
        let global = GlobalEntry::new(&head, &cache).unwrap();

        let mut previous = Manifest::new(global.clone());
        previous.insert("#root", 1, &root_entry, root_renderer.clone());
        previous.insert("home", 2, &home_entry, home_renderer);

        let mut current = Manifest::new(global);
        current.insert("#root", 3, &root_entry, root_renderer);

        prune_stale_outputs(&dist, &previous, &current).unwrap();

        assert!(!dist.join("pages/home/index.html").exists());
        assert!(!dist.join("pages/home").exists());
    }

    #[test]
    fn preserves_unrelated_user_files_when_out_dir_is_project_root() {
        let tmp = TempDir::new().unwrap();
        let out_dir = tmp.path();
        let head = out_dir.join("src/_head.tsx");
        let cache = out_dir.join("cache");
        fs::create_dir_all(out_dir.join("src/pages")).unwrap();
        fs::create_dir_all(&cache).unwrap();
        fs::write(&head, "// head").unwrap();
        fs::write(out_dir.join("README.md"), "user readme").unwrap();

        let (root_entry, root_renderer) =
            create_route_outputs(out_dir, "#root", false, true, false);
        let (home_entry, home_renderer) = create_route_outputs(out_dir, "home", false, true, false);
        fs::write(out_dir.join("pages/custom.txt"), "keep top").unwrap();
        fs::write(out_dir.join("pages/home/keep.txt"), "keep nested").unwrap();

        let global = GlobalEntry::new(&head, &cache).unwrap();
        let mut previous = Manifest::new(global.clone());
        previous.insert("#root", 1, &root_entry, root_renderer.clone());
        previous.insert("home", 2, &home_entry, home_renderer);
        previous.mark_static_html();

        let mut current = Manifest::new(global);
        current.insert("#root", 3, &root_entry, root_renderer);
        current.mark_static_html();

        prune_stale_outputs(out_dir, &previous, &current).unwrap();

        assert!(!out_dir.join("pages/home/index.js.js").exists());
        assert!(!out_dir.join("pages/home/index.html").exists());
        assert!(out_dir.join("README.md").exists());
        assert!(out_dir.join("src/_head.tsx").exists());
        assert!(out_dir.join("pages/custom.txt").exists());
        assert!(out_dir.join("pages/home/keep.txt").exists());
    }

    #[test]
    fn stale_style_guard_restores_on_drop_and_deletes_on_commit() {
        let tmp = TempDir::new().unwrap();
        let dist = tmp.path().join("dist");
        let head = tmp.path().join("_head.tsx");
        let cache = dist.join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(&head, "// head").unwrap();

        let (home_entry, home_renderer) = create_route_outputs(&dist, "home", true, false, true);
        let global = GlobalEntry::new(&head, &cache).unwrap();
        let mut manifest = Manifest::new(global);
        manifest.insert("home", 1, &home_entry, home_renderer);
        manifest.write(&dist).unwrap();

        let css = dist.join("pages/home/index.js.css");
        let css_map = dist.join("pages/home/index.js.css.map");
        let js = dist.join("pages/home/index.js.js");

        {
            let _guard = StaleStyleGuard::prepare(&dist);
            assert!(!css.exists());
            assert!(!css_map.exists());
            assert!(js.exists());
        }
        assert!(css.exists());
        assert!(css_map.exists());

        let guard = StaleStyleGuard::prepare(&dist);
        guard.commit();
        assert!(!css.exists());
        assert!(!css_map.exists());
        assert!(js.exists());
    }
}
