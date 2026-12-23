mod vendor;

use anyhow::{anyhow, Result};
use lazy_static::lazy_static;
use metacall::{load, metacall};
use metassr_utils::{build_mode::BuildMode, checker::CheckerState, js_path::to_js_path};
use std::{collections::HashMap, ffi::OsStr, path::Path, sync::Mutex};

lazy_static! {
    /// A detector for if the bundling script is loaded or not.
    static ref IS_BUNDLING_SCRIPT_LOADED: Mutex<CheckerState> = Mutex::new(CheckerState::default());
}
const BUNDLING_FUNC: &str = "web_bundling";

/// A web bundler that invokes the `web_bundling` function from the Node.js `bundle.js` script
/// using MetaCall. It uses esbuild for fast JavaScript/TypeScript bundling.
#[derive(Debug)]
pub struct WebBundler<'a> {
    pub targets: HashMap<String, &'a Path>,
    pub dist_path: &'a Path,
    pub mode: BuildMode,
}

impl<'a> WebBundler<'a> {
    pub fn new<S>(
        targets: &'a HashMap<String, String>,
        dist_path: &'a S,
        mode: BuildMode,
    ) -> Result<Self>
    where
        S: AsRef<OsStr> + ?Sized,
    {
        let mut non_found_files = vec![];
        let targets: HashMap<String, &Path> = targets
            .iter()
            .map(|(k, path)| {
                let path = Path::new(path);
                if !path.exists() {
                    non_found_files.push(path.to_str().unwrap());
                }
                (k.into(), path)
            })
            .collect();

        if !non_found_files.is_empty() {
            return Err(anyhow!(
                "[bundler] Non Exist files found: {:?}",
                non_found_files
            ));
        }

        Ok(Self {
            targets,
            dist_path: Path::new(dist_path),
            mode,
        })
    }

    /// Executes the bundling process by invoking the synchronous `web_bundling`
    /// function from `bundle.js` via MetaCall.
    pub fn exec(&self) -> Result<()> {
        let mut guard = IS_BUNDLING_SCRIPT_LOADED.lock().unwrap();
        if !guard.is_true() {
            let bundle_path = vendor::ensure_vendor_setup()?;

            if let Err(e) = load::from_single_file(
                load::Tag::NodeJS,
                bundle_path
                    .to_str()
                    .ok_or_else(|| anyhow!("Invalid vendor path"))?,
                None,
            ) {
                return Err(anyhow!("Cannot load bundling script: {e:?}"));
            }
            guard.make_true();
        }
        drop(guard);

        // esbuild's buildSync is synchronous — no async/promise handling needed
        match metacall::<f64>(
            BUNDLING_FUNC,
            [
                serde_json::to_string(&self.targets)?,
                to_js_path(self.dist_path),
                self.mode.as_str().to_owned(),
            ],
        ) {
            Ok(_) => Ok(()),
            Err(e) => Err(anyhow!("Bundling failed: {e:?}")),
        }
    }
}

#[cfg(test)]
mod tests {

    use super::*;
    use metacall::initialize;

    fn clean() {
        let dist = Path::new("tests/dist");
        if dist.exists() {
            std::fs::remove_dir_all(dist).unwrap();
        }
    }

    #[test]
    fn bundling_works() {
        clean();
        let _metacall = initialize().unwrap();
        let targets = HashMap::from([("pages/home".to_owned(), "./tests/home.js".to_owned())]);

        let dev_dir = Path::new("tests/dist-mode-dev");
        let prod_dir = Path::new("tests/dist-mode-prod");
        for dir in [dev_dir, prod_dir] {
            if dir.exists() {
                std::fs::remove_dir_all(dir).unwrap();
            }
        }

        WebBundler::new(&targets, "tests/dist", BuildMode::Production)
            .unwrap()
            .exec()
            .unwrap();
        assert!(Path::new("tests/dist/pages/home.js").exists());

        WebBundler::new(&targets, &dev_dir.to_str().unwrap(), BuildMode::Development)
            .unwrap()
            .exec()
            .unwrap();
        WebBundler::new(&targets, &prod_dir.to_str().unwrap(), BuildMode::Production)
            .unwrap()
            .exec()
            .unwrap();

        let dev_js = std::fs::read_to_string(dev_dir.join("pages/home.js")).unwrap();
        let prod_js = std::fs::read_to_string(prod_dir.join("pages/home.js")).unwrap();

        assert!(
            dev_dir.join("pages/home.js.map").exists(),
            "development mode must emit a source map"
        );
        assert!(
            !prod_dir.join("pages/home.js.map").exists(),
            "production mode must not emit a source map"
        );
        assert!(
            dev_js.lines().count() > 1,
            "development bundle must not be minified"
        );
        assert!(
            prod_js.lines().count() < dev_js.lines().count(),
            "production bundle must be minified"
        );
        assert!(dev_js.contains("sourceMappingURL"));
        assert!(!prod_js.contains("sourceMappingURL"));

        clean();
        for dir in [dev_dir, prod_dir] {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn invalid_target_fails() {
        clean();
        let targets = HashMap::from([("invalid_path.tsx".to_owned(), "invalid_path".to_owned())]);

        let bundler = WebBundler::new(&targets, "tests/dist", BuildMode::Production);
        assert!(bundler.is_err());
    }
}
