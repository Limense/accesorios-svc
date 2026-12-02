//! Translations. Each locale is a TOML file in `locales/`, embedded in the
//! binary at compile time and flattened to keys like `hero.title`.

use std::collections::HashMap;

const ES: &str = include_str!("../locales/es.toml");
const EN: &str = include_str!("../locales/en.toml");
const FALLBACK: &str = "es";

pub type Catalog = HashMap<String, String>;

#[derive(Debug)]
pub struct I18n {
    catalogs: HashMap<&'static str, Catalog>,
}

impl I18n {
    /// Parses the embedded locale files. Panics only if a file shipped in the
    /// binary is malformed, which the tests would catch.
    pub fn load() -> Self {
        let mut catalogs = HashMap::new();
        catalogs.insert("es", parse(ES));
        catalogs.insert("en", parse(EN));
        Self { catalogs }
    }

    /// Returns a translator for `locale`, falling back to Spanish.
    pub fn translator(&self, locale: &str) -> Translator<'_> {
        let (code, map) = self
            .catalogs
            .get_key_value(locale)
            .or_else(|| self.catalogs.get_key_value(FALLBACK))
            .expect("fallback locale is embedded");
        Translator {
            code,
            map,
            fallback: &self.catalogs[FALLBACK],
        }
    }

    pub fn keys(&self, locale: &str) -> Vec<&str> {
        let mut keys: Vec<&str> = self
            .catalogs
            .get(locale)
            .map(|m| m.keys().map(String::as_str).collect())
            .unwrap_or_default();
        keys.sort_unstable();
        keys
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Translator<'a> {
    code: &'a str,
    map: &'a Catalog,
    fallback: &'a Catalog,
}

impl<'a> Translator<'a> {
    pub fn locale(&self) -> &'a str {
        self.code
    }

    /// Looks a key up, or `None` when neither the locale nor Spanish has it.
    pub fn get(&self, key: &str) -> Option<&'a str> {
        self.map
            .get(key)
            .or_else(|| self.fallback.get(key))
            .map(String::as_str)
    }

    /// Like [`get`](Self::get) but never fails: a missing key is logged and
    /// rendered visibly so it is noticed (a test also guards against it).
    pub fn t(&self, key: &str) -> &'a str {
        self.get(key).unwrap_or_else(|| {
            tracing::error!("missing translation key: {key}");
            "[missing text]"
        })
    }

    /// Translation with `{name}` placeholders replaced.
    pub fn tf(&self, key: &str, args: &[(&str, &str)]) -> String {
        let mut text = self.t(key).to_string();
        for (name, value) in args {
            text = text.replace(&format!("{{{name}}}"), value);
        }
        text
    }
}

fn parse(source: &str) -> Catalog {
    let table: toml::Table = toml::from_str(source).expect("locale file is valid TOML");
    let mut out = Catalog::new();
    flatten("", &table, &mut out);
    out
}

fn flatten(prefix: &str, table: &toml::Table, out: &mut Catalog) {
    for (key, value) in table {
        let full = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        match value {
            toml::Value::Table(inner) => flatten(&full, inner, out),
            toml::Value::String(text) => {
                out.insert(full, text.clone());
            }
            other => panic!("locale value for {full} must be a string, got {other:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn es_and_en_have_the_same_keys() {
        let i18n = I18n::load();
        assert_eq!(
            i18n.keys("es"),
            i18n.keys("en"),
            "locales/es.toml and locales/en.toml must define exactly the same keys"
        );
    }

    #[test]
    fn placeholders_survive_translation() {
        let i18n = I18n::load();
        let t = i18n.translator("es");
        assert_eq!(t.tf("shop.count_other", &[("count", "3")]), "3 productos");
    }

    #[test]
    fn unknown_locale_falls_back_to_spanish() {
        let i18n = I18n::load();
        assert_eq!(i18n.translator("fr").locale(), "es");
    }
}
