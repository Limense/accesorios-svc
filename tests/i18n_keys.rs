//! Guards the rule "no literal UI text in templates": every translation key
//! used in the source must exist in locales/es.toml (and therefore en.toml,
//! which another test keeps identical).

use std::fs;
use std::path::Path;

use accesorios_svc::i18n::I18n;

fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Collects the literal key of every `.t("...")` and `.tf("...", ...)` call.
fn used_keys(source: &str) -> Vec<String> {
    let mut keys = Vec::new();
    for marker in [".t(\"", ".tf(\""] {
        let mut rest = source;
        while let Some(pos) = rest.find(marker) {
            let after = &rest[pos + marker.len()..];
            if let Some(end) = after.find('"') {
                keys.push(after[..end].to_string());
            }
            rest = after;
        }
    }
    keys
}

#[test]
fn every_key_used_in_templates_exists_in_the_locales() {
    let i18n = I18n::load();
    let t = i18n.translator("es");
    let mut files = Vec::new();
    rust_files(Path::new("src"), &mut files);

    let mut missing = Vec::new();
    for file in files {
        for key in used_keys(&fs::read_to_string(&file).unwrap()) {
            if t.get(&key).is_none() {
                missing.push(format!("{} uses unknown key {key:?}", file.display()));
            }
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

#[test]
fn dynamic_keys_used_by_the_home_page_exist() {
    // Keys built with format!() cannot be found by scanning the source.
    let i18n = I18n::load();
    let t = i18n.translator("es");
    for n in 1..=3 {
        assert!(t.get(&format!("how.step{n}_title")).is_some());
        assert!(t.get(&format!("how.step{n}_text")).is_some());
    }
    for key in ["yape", "whatsapp", "account"] {
        assert!(t.get(&format!("trust.{key}_title")).is_some());
        assert!(t.get(&format!("trust.{key}_text")).is_some());
    }
    for key in ["earrings", "necklaces", "bracelets", "rings"] {
        assert!(t.get(&format!("category.{key}")).is_some());
    }
}
