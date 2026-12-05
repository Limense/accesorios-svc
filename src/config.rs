//! Store configuration, read from `config/store.toml` (gitignored).
//!
//! Nothing about a specific shop (name, phone, colors) is hard-coded: it all
//! comes from this file. If the file does not exist we fall back to
//! `config/store.example.toml` so a fresh clone (and CI) still runs.

use std::path::Path;

use serde::Deserialize;

const DEFAULT_PATH: &str = "config/store.toml";
const EXAMPLE_PATH: &str = "config/store.example.toml";

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub store: StoreConfig,
    pub theme: ThemeConfig,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StoreConfig {
    pub name: String,
    /// Country code + number, digits only (used for `wa.me` links).
    pub whatsapp: String,
    pub currency: String,
    pub currency_symbol: String,
    pub default_locale: String,
    pub locales: Vec<String>,
    /// IANA zone used to display dates (SQLite stores UTC). Defaults to Lima.
    #[serde(default = "default_timezone")]
    pub timezone: String,
}

fn default_timezone() -> String {
    "America/Lima".to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct ThemeConfig {
    pub primary: String,
    pub accent: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read config file {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("invalid config file: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("invalid config value: {0}")]
    Invalid(String),
}

impl Config {
    /// Loads `STORE_CONFIG` (if set) or `config/store.toml`, falling back to
    /// the example file when the real one is missing.
    pub fn load() -> Result<Self, ConfigError> {
        let wanted = std::env::var("STORE_CONFIG").unwrap_or_else(|_| DEFAULT_PATH.to_string());
        let path = if Path::new(&wanted).exists() {
            wanted
        } else {
            tracing::warn!("{wanted} not found, using {EXAMPLE_PATH} (demo data)");
            EXAMPLE_PATH.to_string()
        };
        let text = std::fs::read_to_string(&path).map_err(|source| ConfigError::Read {
            path: path.clone(),
            source,
        })?;
        Self::from_toml(&text)
    }

    pub fn from_toml(text: &str) -> Result<Self, ConfigError> {
        let cfg: Config = toml::from_str(text)?;
        cfg.validate()?;
        Ok(cfg)
    }

    fn validate(&self) -> Result<(), ConfigError> {
        let s = &self.store;
        if s.name.trim().is_empty() {
            return Err(ConfigError::Invalid("store.name is empty".into()));
        }
        let digits_ok = s.whatsapp.chars().all(|c| c.is_ascii_digit());
        if !digits_ok || !(8..=15).contains(&s.whatsapp.len()) {
            return Err(ConfigError::Invalid(
                "store.whatsapp must be 8-15 digits (country code + number)".into(),
            ));
        }
        if !s.locales.contains(&s.default_locale) {
            return Err(ConfigError::Invalid(
                "store.default_locale must be listed in store.locales".into(),
            ));
        }
        if !crate::time::is_valid_zone(&s.timezone) {
            return Err(ConfigError::Invalid(
                "store.timezone must be an IANA name such as America/Lima".into(),
            ));
        }
        // These two values are written into a <style> tag, so they must be
        // strict #RRGGBB colors: anything else could inject CSS.
        for (name, value) in [
            ("theme.primary", &self.theme.primary),
            ("theme.accent", &self.theme.accent),
        ] {
            if !is_hex_color(value) {
                return Err(ConfigError::Invalid(format!(
                    "{name} must look like #RRGGBB"
                )));
            }
        }
        Ok(())
    }
}

fn is_hex_color(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].chars().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r##"
[store]
name = "Demo"
whatsapp = "51900000000"
currency = "PEN"
currency_symbol = "S/"
default_locale = "es"
locales = ["es", "en"]
[theme]
primary = "#9D3B5B"
accent = "#7A5C12"
"##;

    #[test]
    fn timezone_defaults_to_lima_and_must_be_real() {
        assert_eq!(
            Config::from_toml(GOOD).unwrap().store.timezone,
            "America/Lima"
        );
        let custom = GOOD.replace(
            "locales = [\"es\", \"en\"]",
            "locales = [\"es\", \"en\"]\ntimezone = \"Europe/Madrid\"",
        );
        assert_eq!(
            Config::from_toml(&custom).unwrap().store.timezone,
            "Europe/Madrid"
        );
        let bad = GOOD.replace(
            "locales = [\"es\", \"en\"]",
            "locales = [\"es\", \"en\"]\ntimezone = \"Lima\"",
        );
        assert!(matches!(
            Config::from_toml(&bad),
            Err(ConfigError::Invalid(_))
        ));
    }

    #[test]
    fn accepts_valid_config() {
        assert!(Config::from_toml(GOOD).is_ok());
    }

    #[test]
    fn rejects_css_injection_in_colors() {
        let bad = GOOD.replace("#9D3B5B", "red;}</style><script>");
        assert!(matches!(
            Config::from_toml(&bad),
            Err(ConfigError::Invalid(_))
        ));
    }

    #[test]
    fn rejects_phone_with_symbols() {
        let bad = GOOD.replace("51900000000", "+51 900 000 000");
        assert!(matches!(
            Config::from_toml(&bad),
            Err(ConfigError::Invalid(_))
        ));
    }

    #[test]
    fn rejects_default_locale_not_listed() {
        let bad = GOOD.replace(r#"default_locale = "es""#, r#"default_locale = "fr""#);
        assert!(matches!(
            Config::from_toml(&bad),
            Err(ConfigError::Invalid(_))
        ));
    }

    #[test]
    fn example_file_is_valid() {
        let text = std::fs::read_to_string(EXAMPLE_PATH).expect("example config exists");
        Config::from_toml(&text).expect("example config is valid");
    }
}
