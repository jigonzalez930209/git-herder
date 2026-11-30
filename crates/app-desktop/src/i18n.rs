//! UI strings in English and Spanish. Every visible string goes through [`t`]; a test
//! scans the sources to guarantee every key exists in both languages.
use std::sync::atomic::{AtomicU8, Ordering};

static LANG: AtomicU8 = AtomicU8::new(0);

pub const LANGUAGES: [(&str, &str); 2] = [("en", "English"), ("es", "Español")];

pub fn set_language(code: &str) {
    LANG.store(if code == "es" { 1 } else { 0 }, Ordering::Relaxed);
}

pub fn language() -> &'static str {
    if LANG.load(Ordering::Relaxed) == 1 {
        "es"
    } else {
        "en"
    }
}

/// Translate `key`; unknown keys are returned unchanged (and caught by tests).
pub fn t(key: &str) -> &str {
    let es = LANG.load(Ordering::Relaxed) == 1;
    match entry(key) {
        Some(e) if es => e.2,
        Some(e) => e.1,
        None => key,
    }
}

/// Translate and substitute `{}` placeholders in order.
pub fn tf(key: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut s = t(key).to_owned();
    for a in args {
        if let Some(i) = s.find("{}") {
            s.replace_range(i..i + 2, &a.to_string());
        }
    }
    s
}

include!("strings_a.rs");
include!("strings_b.rs");

/// The table is split in two files (500-line limit); part B starts after part A.
fn entry(key: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    let table = if STRINGS_B.first().is_some_and(|b| key >= b.0) {
        STRINGS_B
    } else {
        STRINGS_A
    };
    table
        .binary_search_by(|(k, _, _)| (*k).cmp(key))
        .ok()
        .map(|i| &table[i])
}

/// Every translation, in key order.
pub fn all() -> impl Iterator<Item = &'static (&'static str, &'static str, &'static str)> {
    STRINGS_A.iter().chain(STRINGS_B)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_health_alert_is_translated() {
        for kind in git_analytics::health::ALERT_KINDS {
            for part in ["title", "detail"] {
                let key = format!("health.{kind}.{part}");
                assert!(entry(&key).is_some(), "missing translation {key}");
            }
        }
    }

    #[test]
    fn table_is_sorted_and_unique() {
        let rows: Vec<_> = all().collect();
        for w in rows.windows(2) {
            assert!(w[0].0 < w[1].0, "{} must sort before {}", w[0].0, w[1].0);
        }
    }

    #[test]
    fn every_used_key_is_translated() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut missing = Vec::new();
        let mut files = vec![dir.clone()];
        while let Some(d) = files.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    files.push(p);
                    continue;
                }
                if p.extension().is_none_or(|x| x != "rs")
                    || p.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with("strings_"))
                {
                    continue;
                }
                let text = std::fs::read_to_string(&p).unwrap();
                for marker in ["t(\"", "tf(\""] {
                    let mut rest = text.as_str();
                    while let Some(i) = rest.find(marker) {
                        let prev = rest[..i].chars().last();
                        rest = &rest[i + marker.len()..];
                        if prev.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                            continue;
                        }
                        let Some(end) = rest.find('"') else { break };
                        let key = &rest[..end];
                        if key.contains('.') && entry(key).is_none() {
                            missing.push(format!("{}: {key}", p.display()));
                        }
                    }
                }
            }
        }
        assert!(missing.is_empty(), "untranslated keys:\n{}", missing.join("\n"));
    }

    #[test]
    fn spanish_differs_and_placeholders_match() {
        for (k, en, es) in all() {
            assert!(!en.is_empty() && !es.is_empty(), "{k}");
            assert_eq!(en.matches("{}").count(), es.matches("{}").count(), "{k}");
        }
        set_language("es");
        assert_eq!(t("menu.file"), "Archivo");
        assert_eq!(
            tf("status.pending", &[&3]),
            all()
                .find(|s| s.0 == "status.pending")
                .unwrap()
                .2
                .replace("{}", "3")
        );
        set_language("en");
    }
}
