//! Lightweight, dependency-free syntax highlighting for diff lines.
//!
//! Line-oriented on purpose: a diff shows fragments, so a full parser would often be
//! wrong anyway. Recognises comments, strings, numbers and keywords for the common
//! languages; everything else is plain text. Ranges are byte offsets on char boundaries.
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Keyword,
    String,
    Number,
    Comment,
}

/// Language rules picked from the file extension.
#[derive(Clone, Copy, Debug)]
pub struct Lang {
    pub keywords: &'static [&'static str],
    pub line_comment: &'static [&'static str],
    pub block_comment: Option<(&'static str, &'static str)>,
    pub quotes: &'static [char],
}

const RUST: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "false",
    "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return",
    "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use", "where", "while",
];
const JS: &[&str] = &[
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "default",
    "delete",
    "do",
    "else",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "interface",
    "let",
    "new",
    "null",
    "of",
    "return",
    "static",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "type",
    "typeof",
    "undefined",
    "var",
    "void",
    "while",
    "yield",
];
const PY: &[&str] = &[
    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif", "else",
    "except", "False", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "None",
    "not", "or", "pass", "raise", "return", "self", "True", "try", "while", "with", "yield",
];
const GO: &[&str] = &[
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "else",
    "false",
    "for",
    "func",
    "go",
    "if",
    "import",
    "interface",
    "map",
    "nil",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "true",
    "type",
    "var",
];
const C_LIKE: &[&str] = &[
    "auto",
    "bool",
    "break",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "delete",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "false",
    "final",
    "float",
    "for",
    "if",
    "implements",
    "import",
    "int",
    "interface",
    "long",
    "namespace",
    "new",
    "null",
    "nullptr",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "struct",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typedef",
    "using",
    "void",
    "while",
];
const SHELL: &[&str] = &[
    "case", "do", "done", "elif", "else", "esac", "export", "fi", "for", "function", "if", "in", "local",
    "return", "then", "while",
];
const DATA: &[&str] = &["true", "false", "null", "yes", "no"];

/// Rules for `path`, or `None` for unknown / plain-text files.
pub fn lang_for(path: &str) -> Option<Lang> {
    let ext = path
        .rsplit_once('.')
        .map(|x| x.1.to_ascii_lowercase())
        .unwrap_or_default();
    let name = path.rsplit('/').next().unwrap_or(path);
    let c = |keywords| Lang {
        keywords,
        line_comment: &["//"],
        block_comment: Some(("/*", "*/")),
        quotes: &['"', '\''],
    };
    Some(match ext.as_str() {
        "rs" => Lang {
            quotes: &['"'],
            ..c(RUST)
        },
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" => Lang {
            quotes: &['"', '\'', '`'],
            ..c(JS)
        },
        "go" => Lang {
            quotes: &['"', '`'],
            ..c(GO)
        },
        "c" | "h" | "cpp" | "hpp" | "cc" | "java" | "kt" | "cs" | "swift" | "dart" => c(C_LIKE),
        "py" | "pyi" => Lang {
            keywords: PY,
            line_comment: &["#"],
            block_comment: None,
            quotes: &['"', '\''],
        },
        "sh" | "bash" | "zsh" | "fish" => Lang {
            keywords: SHELL,
            line_comment: &["#"],
            block_comment: None,
            quotes: &['"', '\''],
        },
        "toml" | "yaml" | "yml" | "ini" | "cfg" => Lang {
            keywords: DATA,
            line_comment: &["#", ";"],
            block_comment: None,
            quotes: &['"', '\''],
        },
        "json" => Lang {
            keywords: DATA,
            line_comment: &[],
            block_comment: None,
            quotes: &['"'],
        },
        _ if name == "Makefile" || name == "Dockerfile" => Lang {
            keywords: SHELL,
            line_comment: &["#"],
            block_comment: None,
            quotes: &['"', '\''],
        },
        _ => return None,
    })
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Token ranges of one line. Unclassified text is not returned.
pub fn tokens(line: &str, lang: &Lang) -> Vec<(Range<usize>, Token)> {
    let mut out = Vec::new();
    let b = line.as_bytes();
    let mut i = 0;
    while i < line.len() {
        let rest = &line[i..];
        if lang.line_comment.iter().any(|p| rest.starts_with(p)) {
            out.push((i..line.len(), Token::Comment));
            break;
        }
        if let Some((open, close)) = lang.block_comment
            && rest.starts_with(open)
        {
            let end = rest[open.len()..]
                .find(close)
                .map(|e| i + open.len() + e + close.len())
                .unwrap_or(line.len());
            out.push((i..end, Token::Comment));
            i = end;
            continue;
        }
        let c = rest.chars().next().expect("non-empty");
        if lang.quotes.contains(&c) {
            let mut j = i + c.len_utf8();
            while j < line.len() {
                let d = line[j..].chars().next().expect("in bounds");
                j += d.len_utf8();
                if d == '\\' {
                    j += line[j..].chars().next().map(char::len_utf8).unwrap_or(0);
                } else if d == c {
                    break;
                }
            }
            out.push((i..j, Token::String));
            i = j;
            continue;
        }
        if c.is_ascii_digit() && (i == 0 || !is_ident(line[..i].chars().last().unwrap_or(' '))) {
            let mut j = i;
            while j < line.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'.' || b[j] == b'_') {
                j += 1;
            }
            out.push((i..j, Token::Number));
            i = j;
            continue;
        }
        if is_ident(c) {
            let end = rest
                .find(|x: char| !is_ident(x))
                .map(|e| i + e)
                .unwrap_or(line.len());
            if lang.keywords.contains(&&line[i..end]) {
                out.push((i..end, Token::Keyword));
            }
            i = end;
            continue;
        }
        i += c.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds<'a>(line: &'a str, path: &str) -> Vec<(&'a str, Token)> {
        let lang = lang_for(path).unwrap();
        tokens(line, &lang)
            .into_iter()
            .map(|(r, k)| (&line[r], k))
            .collect()
    }

    #[test]
    fn rust_line() {
        assert_eq!(
            kinds("let x = \"a // b\"; // note", "a.rs"),
            vec![
                ("let", Token::Keyword),
                ("\"a // b\"", Token::String),
                ("// note", Token::Comment)
            ]
        );
        assert_eq!(
            kinds("fn f() -> u8 { 42 }", "a.rs"),
            vec![("fn", Token::Keyword), ("42", Token::Number)]
        );
    }

    #[test]
    fn escapes_unicode_and_idents_with_digits() {
        assert_eq!(
            kinds("s = 'ñ\\'x' # c", "a.py"),
            vec![("'ñ\\'x'", Token::String), ("# c", Token::Comment)]
        );
        assert_eq!(kinds("var1 = x2", "a.py"), vec![]);
    }

    #[test]
    fn block_comment_and_unterminated_string() {
        assert_eq!(
            kinds("a /* b */ return", "a.ts"),
            vec![("/* b */", Token::Comment), ("return", Token::Keyword)]
        );
        assert_eq!(kinds("\"open", "a.go"), vec![("\"open", Token::String)]);
    }

    #[test]
    fn unknown_extension_is_plain() {
        assert!(lang_for("README").is_none());
        assert!(lang_for("notes.txt").is_none());
        assert!(lang_for("Makefile").is_some());
    }
}
