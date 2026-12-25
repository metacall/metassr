use std::{
    collections::HashMap,
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use crate::traits::Exec;
use anyhow::{anyhow, Result};
use metacall::{
    load::{self, Handle},
    metacall_handle, metacall_handle_no_arg,
};

const RENDER_FUNC_PREFIX: &str = "render_";
static RELOAD_SEQ: AtomicU64 = AtomicU64::new(0);

pub struct RenderExec {
    id: i64,
    handle: Handle,
}

impl RenderExec {
    /// Loads the render script once and scopes it to this handle, so that
    /// [`call`](Self::call) can be repeated per request cheaply.
    pub fn new<S>(id: i64, path: &S) -> Result<Self>
    where
        S: AsRef<OsStr> + ?Sized,
    {
        Self::load(id, Path::new(path), false)
    }

    /// Loads the render script from disk into memory and scopes it to a fresh
    /// handle so replacement bundles can load while an older handle for the
    /// same file path is still alive.
    pub fn from_memory<S>(id: i64, path: &S) -> Result<Self>
    where
        S: AsRef<OsStr> + ?Sized,
    {
        Self::load(id, Path::new(path), true)
    }

    fn load(id: i64, path: &Path, in_memory: bool) -> Result<Self> {
        if !path.exists() {
            return Err(anyhow!("Path not found: {path:#?}"));
        }

        let script = if in_memory {
            let mut script = std::fs::read_to_string(path)?;
            let seq = RELOAD_SEQ.fetch_add(1, Ordering::Relaxed);
            if !script.ends_with('\n') {
                script.push('\n');
            }
            script.push_str(&format!("// metassr-reload:{seq}\n"));
            Some(script)
        } else {
            None
        };

        let mut handle = Handle::new();
        let load_res = match script {
            Some(script) => load::from_memory(load::Tag::NodeJS, script, Some(&mut handle)),
            None => load::from_single_file(load::Tag::NodeJS, path, Some(&mut handle)),
        };

        if let Err(e) = load_res {
            if handle.as_mut_raw_ptr().is_null() {
                std::mem::forget(handle);
            }
            return Err(anyhow!(
                "Cannot load render script: {e:?} \n  path: {:#?}",
                path
            ));
        }

        if handle.as_mut_raw_ptr().is_null() {
            std::mem::forget(handle);
            return Err(anyhow!(
                "MetaCall returned a null handle for render script \n  path: {:#?}",
                path
            ));
        }

        Ok(Self { id, handle })
    }

    /// Runs the page render function within this script's handle.
    ///
    /// `Handle` is `Send + Sync`, so this is safe to call per request from the
    /// axum handlers. NOTE: the call is synchronous and runs directly on the
    /// tokio worker thread; wrapping it in `tokio::task::spawn_blocking` is a
    /// possible follow-up if render load becomes a bottleneck.
    pub fn call(&self) -> Result<String> {
        match metacall_handle_no_arg::<String>(
            &self.handle,
            format!("{}{}", RENDER_FUNC_PREFIX, self.id),
        ) {
            Err(e) => Err(anyhow!(
                "Cannot run {RENDER_FUNC_PREFIX}{}(): {e:?}",
                self.id
            )),
            Ok(out) => Ok(out),
        }
    }

    pub fn call_with_context(&self, ctx_json: &str) -> Result<String> {
        match metacall_handle(
            &self.handle,
            format!("{}{}", RENDER_FUNC_PREFIX, self.id),
            vec![ctx_json.to_string()],
        ) {
            Err(e) => Err(anyhow!(
                "Cannot run {RENDER_FUNC_PREFIX}{}(ctx): {e:?}",
                self.id
            )),
            Ok(out) => Ok(out),
        }
    }
}

impl Exec for RenderExec {
    type Output = String;
    fn exec(&self) -> Result<Self::Output> {
        self.call()
    }
}

#[derive(Debug, Clone)]
pub struct MultiRenderExec(HashMap<PathBuf, i64>);

impl MultiRenderExec {
    pub fn new(files: HashMap<String, i64>) -> Result<Self> {
        let mut self_ = Self(HashMap::new());

        for (path, id) in files {
            let path = Path::new(&path);
            if !path.exists() {
                return Err(anyhow!("Path not found: {path:#?}"));
            }
            self_.0.insert(path.to_path_buf(), id);
        }
        Ok(self_)
    }
}

impl Exec for MultiRenderExec {
    type Output = HashMap<String, String>;
    fn exec(&self) -> Result<Self::Output> {
        let mut result: Self::Output = HashMap::new();

        for (path, id) in self.0.iter() {
            let path = path.to_str().unwrap();
            let out = RenderExec::new(*id, &path)?.exec()?;
            result.insert(path.to_owned(), out);
        }
        Ok(result)
    }
}
