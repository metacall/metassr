use std::fmt;

use crate::routes::DuplicateRoutesPolicy;

/// Whether a build is intended for development or production.
///
/// Development and production builds differ in several dependent settings:
/// bundling (source maps, minification), route-conflict handling, and server
/// behavior. Keeping them in one enum avoids passing raw boolean flags through
/// every builder layer, where an accidental inversion is easy to miss.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BuildMode {
    Development,
    #[default]
    Production,
}

impl BuildMode {
    pub fn is_development(self) -> bool {
        matches!(self, Self::Development)
    }

    pub fn minify(self) -> bool {
        matches!(self, Self::Production)
    }

    pub fn sourcemaps(self) -> bool {
        matches!(self, Self::Development)
    }

    pub fn duplicate_routes_policy(self) -> DuplicateRoutesPolicy {
        match self {
            Self::Development => DuplicateRoutesPolicy::Warn,
            Self::Production => DuplicateRoutesPolicy::Error,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::Production => "production",
        }
    }
}

impl fmt::Display for BuildMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routes::DuplicateRoutesPolicy;

    #[test]
    fn development_mode_uses_development_settings() {
        let mode = BuildMode::Development;

        assert!(mode.is_development());
        assert!(!mode.minify());
        assert!(mode.sourcemaps());
        assert!(matches!(
            mode.duplicate_routes_policy(),
            DuplicateRoutesPolicy::Warn
        ));
        assert_eq!(mode.as_str(), "development");
    }

    #[test]
    fn production_mode_uses_production_settings() {
        let mode = BuildMode::Production;

        assert!(!mode.is_development());
        assert!(mode.minify());
        assert!(!mode.sourcemaps());
        assert!(matches!(
            mode.duplicate_routes_policy(),
            DuplicateRoutesPolicy::Error
        ));
        assert_eq!(mode.as_str(), "production");
    }

    #[test]
    fn production_is_the_safe_default() {
        assert_eq!(BuildMode::default(), BuildMode::Production);
    }
}
