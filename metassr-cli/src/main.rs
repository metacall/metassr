mod cli;
use clap::Parser;
use cli::{
    traits::{AsyncExec, Exec},
    Args, BuildingType, Commands, DebugMode,
};
use logger::LoggingLayer;

use anyhow::{anyhow, Result};
use metassr_config::{BuildConfig, MetaSSRConfig};

use std::{
    env::{current_dir, set_current_dir, set_var},
    path::Path,
};

use tracing_subscriber::{
    prelude::__tracing_subscriber_SubscriberExt, util::SubscriberInitExt, EnvFilter,
};

const DEFAULT_PORT: u16 = 8080;
const DEFAULT_DEV_WS_PORT: u16 = 8561;
const DEFAULT_OUT_DIR: &str = "dist";

fn debug_mode_from_config(config: &Option<MetaSSRConfig>) -> Result<Option<DebugMode>> {
    let Some(mode) = config
        .as_ref()
        .and_then(|config| config.debug.as_ref())
        .and_then(|debug| debug.mode.as_deref())
    else {
        return Ok(None);
    };

    match mode {
        "all" => Ok(Some(DebugMode::All)),
        "metacall" => Ok(Some(DebugMode::Metacall)),
        "http" => Ok(Some(DebugMode::Http)),
        invalid => Err(anyhow!(
            "metassr.toml: invalid value \"{invalid}\" for debug.mode; expected \"all\", \"metacall\", or \"http\""
        )),
    }
}

pub fn build_filter_string(debug_mode: Option<DebugMode>) -> String {
    match debug_mode {
        Some(DebugMode::All) => "debug",
        Some(DebugMode::Http) => "http=debug,info",
        _ => "info",
    }
    .to_string()
}

const OUT_DIR_ENV: &str = "METASSR_OUT_DIR";

/// Resolve the output directory used by `build`, `start`, and `dev`.
///
/// Priority: CLI `--out-dir`, then `METASSR_OUT_DIR`, then top-level
/// `out_dir` in `metassr.toml`, then deprecated `[build].out_dir`, then `dist`.
fn resolve_out_dir(cli_out_dir: Option<&str>, config: &Option<MetaSSRConfig>) -> String {
    if let Some(dir) = cli_out_dir.filter(|dir| !dir.is_empty()) {
        return dir.to_string();
    }

    if let Ok(dir) = std::env::var(OUT_DIR_ENV) {
        if !dir.is_empty() {
            return dir;
        }
    }

    if let Some(dir) = config.as_ref().and_then(|config| config.out_dir.as_deref()) {
        return dir.to_string();
    }

    if let Some(dir) = config
        .as_ref()
        .and_then(|config| config.build.as_ref())
        .and_then(|build| build.out_dir.as_deref())
    {
        return dir.to_string();
    }

    DEFAULT_OUT_DIR.to_string()
}

fn resolve_build_type(config: &Option<MetaSSRConfig>) -> Result<BuildingType> {
    let build: Option<&BuildConfig> = config.as_ref().and_then(|c| c.build.as_ref());

    match build.and_then(|build| build.r#type.as_deref()) {
        Some(value) => value.parse::<cli::BuildingType>().map_err(|_| {
            anyhow!(
                "metassr.toml: invalid value \"{value}\" for build.type; expected \"ssr\" or \"ssg\""
            )
        }),
        None => Ok(cli::BuildingType::ServerSideRendering),
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    if args.version {
        print!("{}", cli::version_banner());
        return Ok(());
    }

    let commands = match args.commands {
        Some(commands) => commands,
        None => return Err(anyhow::anyhow!("no command provided; run --help for usage")),
    };

    let is_create = matches!(commands, Commands::Create { .. });

    let config = if !is_create {
        MetaSSRConfig::load(Path::new(&args.root))?
    } else {
        None
    };

    let config_debug_mode = debug_mode_from_config(&config)?;
    let debug_mode = args.debug_mode.or(config_debug_mode);

    let allow_metacall_debug = matches!(debug_mode, Some(DebugMode::All | DebugMode::Metacall));
    let allow_http_debug = matches!(debug_mode, Some(DebugMode::All | DebugMode::Http));

    let log_file = args.log_file.or_else(|| {
        config
            .as_ref()
            .and_then(|c| c.debug.as_ref()?.log_file.clone())
    });

    let tracing_level = build_filter_string(debug_mode);
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new(tracing_level).add_directive("notify=off".parse().unwrap())
    });

    if is_create {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_target(false)
            .without_time()
            .compact()
            .init();

        if let Commands::Create {
            project_name,
            version,
            description,
            template,
            install,
            yes,
        } = commands
        {
            cli::Creator::new(project_name, version, description, template, install, yes)?
                .exec()?;
        }
        return Ok(());
    }

    tracing_subscriber::registry()
        .with(filter)
        .with(LoggingLayer { logfile: log_file })
        .init();

    let project_root = Path::new(&args.root);
    set_current_dir(project_root)
        .map_err(|err| eprintln!("Cannot chdir: {err}"))
        .unwrap();

    if allow_metacall_debug {
        set_var("METACALL_DEBUG", "1");
    }

    let out_dir = resolve_out_dir(args.out_dir.as_deref(), &config);

    match commands {
        Commands::Build { build_type } => {
            let config_build_type = resolve_build_type(&config)?;
            let build_type = build_type.unwrap_or(config_build_type);

            tracing::debug!("command build Out dir: {:?}", out_dir);

            cli::Builder::new(build_type, out_dir).exec()?;
        }
        Commands::Start { port, serve } => {
            let port = port
                .or_else(|| config.as_ref().and_then(|c| c.server.as_ref()?.port))
                .unwrap_or(DEFAULT_PORT);

            cli::Runner::new(port, serve, allow_http_debug, out_dir)
                .exec()
                .await?;
        }
        Commands::Dev {
            port,
            ws_port,
            build_type,
        } => {
            let config_build_type = resolve_build_type(&config)?;
            let port = port
                .or_else(|| config.as_ref().and_then(|c| c.dev.as_ref()?.server_port))
                .unwrap_or(DEFAULT_PORT);
            let ws_port = ws_port
                .or_else(|| config.as_ref().and_then(|c| c.dev.as_ref()?.ws_port))
                .unwrap_or(DEFAULT_DEV_WS_PORT);
            let build_type = build_type.unwrap_or(config_build_type);

            cli::Dev::new(
                port,
                ws_port,
                current_dir()?,
                out_dir,
                build_type,
                allow_http_debug,
            )?
            .exec()
            .await?;
        }
        _ => {} // Create is handled above
    };

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn empty_config() -> MetaSSRConfig {
        MetaSSRConfig {
            out_dir: None,
            build: None,
            server: None,
            debug: None,
            dev: None,
            middleware: None,
            images: None,
            lint: None,
            plugins: None,
        }
    }

    fn config_with_build_type(value: Option<&str>) -> Option<MetaSSRConfig> {
        let mut config = empty_config();
        config.build = Some(BuildConfig {
            r#type: value.map(str::to_owned),
            out_dir: None,
        });
        Some(config)
    }

    fn config_with_debug_mode(value: &str) -> Option<MetaSSRConfig> {
        let mut config = empty_config();
        config.debug = Some(metassr_config::DebugConfig {
            mode: Some(value.to_owned()),
            log_file: None,
        });
        Some(config)
    }

    #[test]
    fn invalid_build_type_returns_an_error_instead_of_defaulting_to_ssr() {
        let error = resolve_build_type(&config_with_build_type(Some("typo"))).unwrap_err();
        let message = error.to_string();

        assert!(message.contains("build.type"));
        assert!(message.contains("typo"));
        assert!(message.contains("ssr"));
        assert!(message.contains("ssg"));
    }

    #[test]
    fn valid_build_types_are_resolved_from_config() {
        assert_eq!(
            resolve_build_type(&config_with_build_type(Some("ssr"))).unwrap(),
            BuildingType::ServerSideRendering
        );
        assert_eq!(
            resolve_build_type(&config_with_build_type(Some("ssg"))).unwrap(),
            BuildingType::StaticSiteGeneration
        );
    }

    #[test]
    fn missing_build_type_still_defaults_to_ssr() {
        assert_eq!(
            resolve_build_type(&config_with_build_type(None)).unwrap(),
            BuildingType::ServerSideRendering
        );
    }

    fn config_with_top_level_out_dir(out_dir: &str) -> Option<MetaSSRConfig> {
        let mut config = empty_config();
        config.out_dir = Some(out_dir.to_owned());
        Some(config)
    }

    fn config_with_legacy_build_out_dir(out_dir: &str) -> Option<MetaSSRConfig> {
        let mut config = empty_config();
        config.build = Some(BuildConfig {
            r#type: None,
            out_dir: Some(out_dir.to_owned()),
        });
        Some(config)
    }

    #[test]
    fn missing_out_dir_defaults_to_dist() {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::remove_var(OUT_DIR_ENV);
        assert_eq!(resolve_out_dir(None, &None), "dist");
        assert_eq!(resolve_out_dir(None, &config_with_build_type(None)), "dist");
    }

    #[test]
    fn out_dir_is_resolved_from_top_level_config() {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::remove_var(OUT_DIR_ENV);
        assert_eq!(
            resolve_out_dir(None, &config_with_top_level_out_dir("custom-out")),
            "custom-out"
        );
    }

    #[test]
    fn deprecated_build_out_dir_is_still_read() {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::remove_var(OUT_DIR_ENV);
        assert_eq!(
            resolve_out_dir(None, &config_with_legacy_build_out_dir("legacy-out")),
            "legacy-out"
        );
    }

    #[test]
    fn top_level_out_dir_wins_over_deprecated_build_out_dir() {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::remove_var(OUT_DIR_ENV);
        let mut config = empty_config();
        config.out_dir = Some("top-out".to_owned());
        config.build = Some(BuildConfig {
            r#type: None,
            out_dir: Some("legacy-out".to_owned()),
        });
        assert_eq!(resolve_out_dir(None, &Some(config)), "top-out");
    }

    #[test]
    fn env_out_dir_wins_over_config() {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::set_var(OUT_DIR_ENV, "env-out");
        let resolved = resolve_out_dir(None, &config_with_top_level_out_dir("config-out"));
        std::env::remove_var(OUT_DIR_ENV);
        assert_eq!(resolved, "env-out");
    }

    #[test]
    fn cli_out_dir_wins_over_env_and_config() {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::set_var(OUT_DIR_ENV, "env-out");
        let resolved = resolve_out_dir(
            Some("cli-out"),
            &config_with_top_level_out_dir("config-out"),
        );
        std::env::remove_var(OUT_DIR_ENV);
        assert_eq!(resolved, "cli-out");
    }

    #[test]
    fn start_and_build_resolve_the_same_custom_out_dir() {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::remove_var(OUT_DIR_ENV);
        let config = config_with_top_level_out_dir("custom-out");
        let build_dir = resolve_out_dir(None, &config);
        let start_dir = resolve_out_dir(None, &config);
        assert_eq!(build_dir, "custom-out");
        assert_eq!(start_dir, build_dir);
    }

    #[test]
    fn invalid_debug_mode_returns_an_error_instead_of_silently_disabling_debug() {
        let error = debug_mode_from_config(&config_with_debug_mode("typo")).unwrap_err();
        let message = error.to_string();

        assert!(message.contains("debug.mode"));
        assert!(message.contains("typo"));
        assert!(message.contains("all"));
        assert!(message.contains("metacall"));
        assert!(message.contains("http"));
    }

    #[test]
    fn valid_debug_modes_are_resolved_from_config() {
        assert_eq!(
            debug_mode_from_config(&config_with_debug_mode("all")).unwrap(),
            Some(DebugMode::All)
        );
        assert_eq!(
            debug_mode_from_config(&config_with_debug_mode("metacall")).unwrap(),
            Some(DebugMode::Metacall)
        );
        assert_eq!(
            debug_mode_from_config(&config_with_debug_mode("http")).unwrap(),
            Some(DebugMode::Http)
        );
    }

    #[test]
    fn no_flags_defaults_to_info() {
        assert_eq!(build_filter_string(None), "info");
    }

    #[test]
    fn http_flag_sets_http_debug() {
        assert_eq!(
            build_filter_string(Some(DebugMode::Http)),
            "http=debug,info"
        );
    }

    #[test]
    fn all_flag_sets_global_debug() {
        assert_eq!(build_filter_string(Some(DebugMode::All)), "debug");
    }

    #[test]
    fn rust_log_env_overrides_cli() {
        std::env::set_var("RUST_LOG", "debug");
        let result = EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| EnvFilter::new(build_filter_string(Some(DebugMode::Http))));
        std::env::remove_var("RUST_LOG");
        // assert that RUST_LOG overrides the cli flag
        assert_eq!(format!("{result}"), "debug");
    }
}
