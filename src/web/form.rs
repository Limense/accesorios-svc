//! Reads `application/x-www-form-urlencoded` bodies, keeping repeated fields.
//!
//! `serde` structs cannot hold several values for one key (a product form
//! has many size rows), so the admin forms are read as plain key/value pairs.

#[derive(Debug, Default, Clone)]
pub struct FormData {
    pairs: Vec<(String, String)>,
}

impl FormData {
    pub fn parse(body: &[u8]) -> Self {
        Self {
            pairs: form_urlencoded::parse(body)
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect(),
        }
    }

    /// First value of `key`, if present.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.pairs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// First value of `key`, trimmed; empty string when missing.
    pub fn text(&self, key: &str) -> &str {
        self.get(key).unwrap_or("").trim()
    }

    /// Every `(key, value)` whose key starts with `prefix`, with the prefix removed.
    pub fn with_prefix<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.pairs
            .iter()
            .filter_map(move |(k, v)| k.strip_prefix(prefix).map(|rest| (rest, v.as_str())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_and_trims() {
        let f = FormData::parse(b"name=Aros+co%C3%B1o&price=13%2C50&empty=");
        assert_eq!(f.get("name"), Some("Aros coño"));
        assert_eq!(f.text("price"), "13,50");
        assert_eq!(f.text("missing"), "");
        assert_eq!(f.get("empty"), Some(""));
    }

    #[test]
    fn prefix_iteration_keeps_order() {
        let f = FormData::parse(b"stock_1=5&name=x&stock_2=7&stock_1=9");
        let all: Vec<_> = f.with_prefix("stock_").collect();
        assert_eq!(all, vec![("1", "5"), ("2", "7"), ("1", "9")]);
    }
}

/// Builds an encoded body for unit tests of other modules.
#[cfg(test)]
pub mod tests_support {
    pub fn encode(pairs: &[(&str, &str)]) -> String {
        let mut s = form_urlencoded::Serializer::new(String::new());
        for (k, v) in pairs {
            s.append_pair(k, v);
        }
        s.finish()
    }
}
