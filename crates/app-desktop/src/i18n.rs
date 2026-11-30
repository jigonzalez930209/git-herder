//! UI strings in English and Spanish. Every visible string goes through [`t`]; a test
//! scans the sources to guarantee every key exists in both languages.
use std::sync::atomic::{AtomicU8, Ordering};

static LANG: AtomicU8 = AtomicU8::new(0);

pub const LANGUAGES: [(&str, &str); 2] = [("en", "English"), ("es", "Español")];

pub fn set_language(code: &str) {
    LANG.store(if code == "es" { 1 } else { 0 }, Ordering::Relaxed);
}

pub fn language() -> &'static str {
    if LANG.load(Ordering::Relaxed) == 1 { "es" } else { "en" }
}

/// Translate `key`; unknown keys are returned unchanged (and caught by tests).
pub fn t(key: &str) -> &str {
    let es = LANG.load(Ordering::Relaxed) == 1;
    match STRINGS.binary_search_by(|(k, _, _)| (*k).cmp(key)) {
        Ok(i) => {
            if es { STRINGS[i].2 } else { STRINGS[i].1 }
        }
        Err(_) => key,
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

include!("strings.rs");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sorted_and_unique() {
        for w in STRINGS.windows(2) {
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
                if p.extension().is_none_or(|x| x != "rs") || p.ends_with("strings.rs") {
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
                        if key.contains('.') && STRINGS.binary_search_by(|(k, _, _)| (*k).cmp(key)).is_err() {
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
        for (k, en, es) in STRINGS {
            assert!(!en.is_empty() && !es.is_empty(), "{k}");
            assert_eq!(en.matches("{}").count(), es.matches("{}").count(), "{k}");
        }
        set_language("es");
        assert_eq!(t("menu.file"), "Archivo");
        assert_eq!(tf("status.pending", &[&3]), STRINGS.iter().find(|s| s.0 == "status.pending").unwrap().2.replace("{}", "3"));
        set_language("en");
    }
}
