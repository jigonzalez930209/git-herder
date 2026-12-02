//! Symbols of a source file with tree-sitter: functions, methods and types, qualified by
//! their enclosing type (`Parser::parse`), with line range, signature and two hashes —
//! the exact text, and the *logic* (tokens without whitespace or comments), so that a
//! reformat is told apart from a real change.
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use tree_sitter::{Node, Parser};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lang {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Tsx,
    Go,
    Java,
    CSharp,
}

impl Lang {
    /// The language of a file name, if supported.
    pub fn from_path(path: &str) -> Option<Lang> {
        let ext = path.rsplit('.').next()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "rs" => Lang::Rust,
            "py" | "pyi" => Lang::Python,
            "js" | "jsx" | "mjs" | "cjs" => Lang::JavaScript,
            "ts" | "mts" | "cts" => Lang::TypeScript,
            "tsx" => Lang::Tsx,
            "go" => Lang::Go,
            "java" => Lang::Java,
            "cs" => Lang::CSharp,
            _ => return None,
        })
    }

    fn grammar(self) -> tree_sitter::Language {
        match self {
            Lang::Rust => tree_sitter_rust::LANGUAGE.into(),
            Lang::Python => tree_sitter_python::LANGUAGE.into(),
            Lang::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Lang::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Lang::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Lang::Go => tree_sitter_go::LANGUAGE.into(),
            Lang::Java => tree_sitter_java::LANGUAGE.into(),
            Lang::CSharp => tree_sitter_c_sharp::LANGUAGE.into(),
        }
    }

    /// What a node is, if it is a symbol: (kind, is a container whose name qualifies
    /// its members).
    fn classify(self, kind: &str) -> Option<(SymbolKind, bool)> {
        use SymbolKind::*;
        Some(match (self, kind) {
            (Lang::Rust, "function_item") => (Function, false),
            (Lang::Rust, "struct_item" | "enum_item" | "trait_item" | "union_item") => (Type, true),
            (Lang::Rust, "impl_item") => (Impl, true),
            (Lang::Rust, "mod_item") => (Module, true),
            (Lang::Python, "function_definition") => (Function, false),
            (Lang::Python, "class_definition") => (Type, true),
            (
                Lang::JavaScript | Lang::TypeScript | Lang::Tsx,
                "function_declaration" | "generator_function_declaration",
            ) => (Function, false),
            (Lang::JavaScript | Lang::TypeScript | Lang::Tsx, "method_definition") => (Function, false),
            (
                Lang::JavaScript | Lang::TypeScript | Lang::Tsx,
                "class_declaration" | "abstract_class_declaration",
            ) => (Type, true),
            (
                Lang::TypeScript | Lang::Tsx,
                "interface_declaration" | "enum_declaration" | "type_alias_declaration",
            ) => (Type, true),
            (Lang::Go, "function_declaration" | "method_declaration") => (Function, false),
            (Lang::Go, "type_spec") => (Type, true),
            (Lang::Java | Lang::CSharp, "method_declaration" | "constructor_declaration") => {
                (Function, false)
            }
            (
                Lang::Java,
                "class_declaration" | "interface_declaration" | "enum_declaration" | "record_declaration",
            ) => (Type, true),
            (
                Lang::CSharp,
                "class_declaration"
                | "struct_declaration"
                | "interface_declaration"
                | "enum_declaration"
                | "record_declaration",
            ) => (Type, true),
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    Function,
    Type,
    Impl,
    Module,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    /// Qualified name: `Parser::parse`, `Shape.area`.
    pub name: String,
    pub kind: SymbolKind,
    /// 1-based inclusive line range.
    pub start_line: u32,
    pub end_line: u32,
    /// Everything before the body, whitespace collapsed (`fn parse(input: &str) -> Ast`).
    pub signature: String,
    /// Hash of the tokens without whitespace and comments: unchanged by a reformat.
    pub logic: u64,
    /// Hash of the exact text.
    pub text: u64,
    /// Logic hash of the body alone (no name, no signature): finds renames and moves.
    pub body_logic: u64,
}

fn hash(s: &str) -> u64 {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Leaf tokens of `node` without comments, space separated.
fn tokens(node: Node, src: &[u8], out: &mut String) {
    if node.kind().contains("comment") {
        return;
    }
    if node.child_count() == 0 {
        if let Ok(t) = node.utf8_text(src) {
            out.push_str(t);
            out.push(' ');
        }
        return;
    }
    let mut c = node.walk();
    for ch in node.children(&mut c) {
        tokens(ch, src, out);
    }
}

/// The name of a symbol node.
fn name_of(lang: Lang, node: Node, src: &[u8]) -> Option<String> {
    let field = |f: &str| {
        node.child_by_field_name(f)
            .and_then(|n| n.utf8_text(src).ok())
            .map(str::to_owned)
    };
    match (lang, node.kind()) {
        // `impl Trait for Type` / `impl Type`: named after the type.
        (Lang::Rust, "impl_item") => field("type"),
        _ => field("name"),
    }
}

fn signature(node: Node, src: &[u8]) -> String {
    let end = node
        .child_by_field_name("body")
        .map_or(node.end_byte(), |b| b.start_byte());
    collapse(std::str::from_utf8(&src[node.start_byte()..end]).unwrap_or(""))
}

fn walk(lang: Lang, node: Node, src: &[u8], scope: &mut Vec<String>, out: &mut Vec<Symbol>) {
    let mut pushed = false;
    if let Some((kind, container)) = lang.classify(node.kind())
        && let Some(name) = name_of(lang, node, src)
    {
        let qualified = if scope.is_empty() {
            name.clone()
        } else {
            format!("{}::{name}", scope.join("::"))
        };
        let text = node.utf8_text(src).unwrap_or("");
        let mut logic = String::new();
        tokens(node, src, &mut logic);
        let mut body = String::new();
        tokens(node.child_by_field_name("body").unwrap_or(node), src, &mut body);
        out.push(Symbol {
            name: qualified,
            kind,
            start_line: node.start_position().row as u32 + 1,
            end_line: node.end_position().row as u32 + 1,
            signature: signature(node, src),
            logic: hash(&logic),
            text: hash(text),
            body_logic: hash(&body),
        });
        if container {
            scope.push(name);
            pushed = true;
        }
    }
    let mut c = node.walk();
    for ch in node.children(&mut c) {
        walk(lang, ch, src, scope, out);
    }
    if pushed {
        scope.pop();
    }
}

/// The symbols of `src` (empty when it does not parse at all).
pub fn symbols(lang: Lang, src: &str) -> Vec<Symbol> {
    let mut p = Parser::new();
    if p.set_language(&lang.grammar()).is_err() {
        return Vec::new();
    }
    let Some(tree) = p.parse(src, None) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    walk(lang, tree.root_node(), src.as_bytes(), &mut Vec::new(), &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(lang: Lang, src: &str) -> Vec<String> {
        symbols(lang, src).into_iter().map(|s| s.name).collect()
    }

    #[test]
    fn languages() {
        assert_eq!(
            names(
                Lang::Rust,
                "struct P;\nimpl P { fn parse(&self) {} }\nfn main() {}\n"
            ),
            vec!["P", "P", "P::parse", "main"]
        );
        assert_eq!(
            names(
                Lang::Python,
                "class A:\n    def run(self):\n        pass\ndef f():\n    pass\n"
            ),
            vec!["A", "A::run", "f"]
        );
        assert_eq!(
            names(Lang::JavaScript, "class A { go() {} }\nfunction f() {}\n"),
            vec!["A", "A::go", "f"]
        );
        assert_eq!(
            names(
                Lang::TypeScript,
                "interface I { x: number }\nfunction f(a: I): void {}\n"
            ),
            vec!["I", "f"]
        );
        assert_eq!(
            names(
                Lang::Go,
                "package m\ntype T struct{}\nfunc (t T) Run() {}\nfunc F() {}\n"
            ),
            vec!["T", "Run", "F"]
        );
        assert_eq!(
            names(Lang::Java, "class A { A() {} void run() {} }\n"),
            vec!["A", "A::A", "A::run"]
        );
        assert_eq!(
            names(Lang::CSharp, "class A { void Run() {} }\n"),
            vec!["A", "A::Run"]
        );
        assert_eq!(Lang::from_path("src/x.tsx"), Some(Lang::Tsx));
        assert_eq!(Lang::from_path("README.md"), None);
    }

    #[test]
    fn logic_ignores_formatting_and_comments() {
        let a = &symbols(Lang::Rust, "fn f(x: u32) -> u32 { x + 1 }\n")[0];
        let b = &symbols(
            Lang::Rust,
            "fn f(x: u32) -> u32 {\n    // add one\n    x  +  1\n}\n",
        )[0];
        let c = &symbols(Lang::Rust, "fn f(x: u32) -> u32 { x + 2 }\n")[0];
        assert_eq!(a.logic, b.logic);
        assert_ne!(a.text, b.text);
        assert_ne!(a.logic, c.logic);
        assert_eq!(a.signature, "fn f(x: u32) -> u32");
        assert_eq!((b.start_line, b.end_line), (1, 4));
    }
}
