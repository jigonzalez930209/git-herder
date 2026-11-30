//! Every non-ASCII character inside a string literal of the UI sources (and the
//! translation table) must exist in the bundled fonts, otherwise egui draws tofu (and
//! panics under the test harness).
use crisol::egui::{Context, FontId};

fn literal_chars(src: &str) -> Vec<char> {
    let mut out = Vec::new();
    let mut in_str = false;
    let mut prev = '\0';
    for line in src.lines() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        for c in line.chars() {
            if c == '"' && prev != '\\' {
                in_str = !in_str;
            } else if in_str && !c.is_ascii() {
                out.push(c);
            }
            prev = c;
        }
    }
    out
}

#[test]
fn ui_strings_only_use_glyphs_the_fonts_have() {
    let ctx = Context::default();
    let mut out = ctx.run_ui(Default::default(), |_| {});
    out.textures_delta.clear();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![dir];
    let mut missing = std::collections::BTreeSet::new();
    while let Some(d) = files.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                files.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let text = std::fs::read_to_string(&p).unwrap();
                ctx.fonts_mut(|f| {
                    for c in literal_chars(&text) {
                        if !f.has_glyph(&FontId::proportional(12.0), c) {
                            missing.insert(format!("{c} (U+{:04X}) in {}", c as u32, p.display()));
                        }
                    }
                });
            }
        }
    }
    assert!(
        missing.is_empty(),
        "glyphs missing from the bundled fonts:\n{}",
        missing.into_iter().collect::<Vec<_>>().join("\n")
    );
}
