use std::env::current_dir;
use std::mem;

use super::traits::Exec;
use anyhow::anyhow;
use metacall::initialize;

use metassr_build::api_routes::validate_api_routes;
use metassr_build::page_routes::validate_page_routes;
use metassr_build::{
    client::ClientBuilder, server::BuildingType, server::ServerSideBuilder, DuplicateRoutesPolicy,
};
use metassr_bundler::WebBundler;
use metassr_utils::build_mode::BuildMode;

use std::time::Instant;

use tracing::{error, info};

/// High-level intent for a build: what to build, where, and in which mode.
///
/// [`BuildContext::reduce`] turns this into a concrete [`BuildPlan`] so the
/// executor does not need to reconstruct mode-dependent policies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildContext {
    pub build_type: BuildingType,
    pub out_dir: String,
    pub mode: BuildMode,
}

impl BuildContext {
    pub fn production(build_type: BuildingType, out_dir: String) -> Self {
        Self {
            build_type,
            out_dir,
            mode: BuildMode::Production,
        }
    }

    pub fn development(build_type: BuildingType, out_dir: String) -> Self {
        Self {
            build_type,
            out_dir,
            mode: BuildMode::Development,
        }
    }

    fn reduce(&self) -> BuildPlan {
        BuildPlan {
            build_type: self.build_type,
            out_dir: self.out_dir.clone(),
            mode: self.mode,
            duplicate_routes_policy: self.mode.duplicate_routes_policy(),
        }
    }
}

struct BuildPlan {
    build_type: BuildingType,
    out_dir: String,
    mode: BuildMode,
    duplicate_routes_policy: DuplicateRoutesPolicy,
}

pub struct Builder {
    context: BuildContext,
}

impl Builder {
    pub fn new(context: BuildContext) -> Self {
        Self { context }
    }
}

impl Exec for Builder {
    fn exec(&self) -> anyhow::Result<()> {
        let plan = self.context.reduce();

        let _metacall = initialize().unwrap();
        let instant = Instant::now();

        let cwd = current_dir()?;

        validate_api_routes(&cwd, plan.duplicate_routes_policy).map_err(|e| {
            error!(
                target = "builder",
                message = format!("API routes validation failed: {e}")
            );
            e
        })?;

        validate_page_routes(&cwd, plan.duplicate_routes_policy).map_err(|e| {
            error!(
                target = "builder",
                message = format!("Page routes validation failed: {e}")
            );
            e
        })?;

        let client_builder = ClientBuilder::new("", &plan.out_dir, plan.mode)?;
        let server_builder = ServerSideBuilder::new("", &plan.out_dir, plan.build_type, plan.mode)?;

        // Generate targets for both client and server
        let client_targets = client_builder.generate_targets().map_err(|e| {
            error!(
                target = "builder",
                message = format!("Client target generation failed: {e}")
            );
            anyhow!("Couldn't continue building process.")
        })?;

        let server_state = server_builder.generate_targets().map_err(|e| {
            error!(
                target = "builder",
                message = format!("Server target generation failed: {e}")
            );
            anyhow!("Couldn't continue building process.")
        })?;

        // Combine all targets into a single esbuild compilation
        let mut combined_targets = client_targets;
        combined_targets.extend(server_state.bundling_targets.clone());

        {
            let instant = Instant::now();
            let bundler = WebBundler::new(&combined_targets, &plan.out_dir, plan.mode)?;
            if let Err(e) = bundler.exec() {
                error!(
                    target = "builder",
                    message = format!("Bundling failed: {e}")
                );
                return Err(anyhow!("Couldn't continue building process."));
            }
            info!(
                target = "builder",
                message = "Bundling is completed",
                time = format!("{}ms", instant.elapsed().as_millis())
            );
        }

        // Run server post-processing (manifest, head rendering, SSG pages)
        {
            let instant = Instant::now();
            server_builder.finish_build(server_state).map_err(|e| {
                error!(
                    target = "builder",
                    message = format!("Server post-processing failed: {e}")
                );
                anyhow!("Couldn't continue building process.")
            })?;
            info!(
                target = "builder",
                message = "Server post-processing is completed",
                time = format!("{}ms", instant.elapsed().as_millis())
            );
        }

        info!(
            target = "builder",
            message = "Building is completed",
            time = format!("{}ms", instant.elapsed().as_millis())
        );

        // Skip metacall_destroy() on drop. The node_loader shutdown hangs on macOS
        // because rspack's native addon leaves libuv handles alive that prevent the
        // event loop from draining. Since the build command exits immediately after
        // this point, the OS reclaims all resources h4.
        mem::forget(_metacall);

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_building_type() {
        assert_eq!(
            "ssr".parse::<BuildingType>().unwrap(),
            BuildingType::ServerSideRendering
        );
        assert_eq!(
            "ssg".parse::<BuildingType>().unwrap(),
            BuildingType::StaticSiteGeneration
        );
    }

    #[test]
    fn parse_unsupported_option_returns_err() {
        assert!("csr".parse::<BuildingType>().is_err());
    }

    #[test]
    fn development_context_reduces_to_development_settings() {
        let plan = BuildContext::development(BuildingType::ServerSideRendering, "dist".to_string())
            .reduce();

        assert_eq!(plan.build_type, BuildingType::ServerSideRendering);
        assert_eq!(plan.out_dir, "dist");
        assert_eq!(plan.mode, metassr_utils::build_mode::BuildMode::Development);
        assert!(matches!(
            plan.duplicate_routes_policy,
            DuplicateRoutesPolicy::Warn
        ));
    }

    #[test]
    fn production_context_reduces_to_production_settings() {
        let plan = BuildContext::production(BuildingType::StaticSiteGeneration, "out".to_string())
            .reduce();

        assert_eq!(plan.build_type, BuildingType::StaticSiteGeneration);
        assert_eq!(plan.out_dir, "out");
        assert_eq!(plan.mode, metassr_utils::build_mode::BuildMode::Production);
        assert!(matches!(
            plan.duplicate_routes_policy,
            DuplicateRoutesPolicy::Error
        ));
    }
}
