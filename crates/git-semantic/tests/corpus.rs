//! Per-language corpus: reformat, signature change, body change, rename and a move
//! across files must each be recognised (Phase 14 gate).
use git_semantic::*;

fn one(path: &str, old: &str, new: &str) -> Vec<Change> {
    diff_files(&[Version {
        path,
        old: Some(old),
        new: Some(new),
    }])
    .into_iter()
    .flat_map(|f| f.changes)
    .collect()
}

#[test]
fn rust() {
    let base = "fn parse(input: &str) -> u32 {\n    input.len() as u32\n}\n";
    assert_eq!(
        one(
            "a.rs",
            base,
            "fn parse(input: &str) -> u32 {\n    // count bytes\n    input.len()  as u32\n}\n"
        ),
        vec![Change::FormatOnly { name: "parse".into() }]
    );
    assert_eq!(
        one(
            "a.rs",
            base,
            "fn parse(input: &str, strict: bool) -> u32 {\n    input.len() as u32\n}\n"
        ),
        vec![Change::Modified {
            name: "parse".into(),
            signature: true,
            body: true
        }]
    );
    assert_eq!(
        one(
            "a.rs",
            base,
            "fn parse(input: &str) -> u32 {\n    input.len() as u32 + 1\n}\n"
        ),
        vec![Change::Modified {
            name: "parse".into(),
            signature: false,
            body: true
        }]
    );
    assert_eq!(
        one(
            "a.rs",
            base,
            "fn tokenize(input: &str) -> u32 {\n    input.len() as u32\n}\n"
        ),
        vec![Change::Renamed {
            from: "parse".into(),
            to: "tokenize".into()
        }]
    );
}

#[test]
fn moves_across_files() {
    let f = "def normalize(s):\n    return s.strip().lower()\n";
    let r = diff_files(&[
        Version {
            path: "util.py",
            old: Some(&format!("{f}def other():\n    pass\n")),
            new: Some("def other():\n    pass\n"),
        },
        Version {
            path: "text/clean.py",
            old: None,
            new: Some(f),
        },
    ]);
    let all: Vec<&Change> = r.iter().flat_map(|f| &f.changes).collect();
    assert!(
        all.contains(&&Change::MovedTo {
            name: "normalize".into(),
            file: "text/clean.py".into()
        }),
        "{all:?}"
    );
    assert!(all.contains(&&Change::MovedFrom {
        name: "normalize".into(),
        file: "util.py".into()
    }));
}

#[test]
fn every_language_sees_a_body_change() {
    for (path, old, new) in [
        ("a.py", "def f():\n    return 1\n", "def f():\n    return 2\n"),
        (
            "a.js",
            "function f() { return 1 }\n",
            "function f() { return 2 }\n",
        ),
        (
            "a.ts",
            "function f(): number { return 1 }\n",
            "function f(): number { return 2 }\n",
        ),
        (
            "a.tsx",
            "function f() { return <a/> }\n",
            "function f() { return <b/> }\n",
        ),
        (
            "a.go",
            "package m\nfunc F() int { return 1 }\n",
            "package m\nfunc F() int { return 2 }\n",
        ),
        (
            "A.java",
            "class A { int f() { return 1; } }\n",
            "class A { int f() { return 2; } }\n",
        ),
        (
            "A.cs",
            "class A { int F() { return 1; } }\n",
            "class A { int F() { return 2; } }\n",
        ),
    ] {
        let c = one(path, old, new);
        assert!(
            c.iter().any(|c| matches!(c, Change::Modified { body: true, .. })),
            "{path}: {c:?}"
        );
    }
    // Unsupported: nothing (the line diff covers it).
    assert!(one("notes.md", "a\n", "b\n").is_empty());
}

#[test]
fn timeline_events() {
    let v1 = symbols(Lang::Rust, "fn f() { 1 }\n");
    let v2 = symbols(Lang::Rust, "fn f() {\n    1\n}\n");
    let v3 = symbols(Lang::Rust, "fn f(x: u8) {\n    1\n}\n");
    assert_eq!(event(&[], &v1, "f"), Some(Event::Created));
    assert_eq!(event(&v1, &v2, "f"), Some(Event::Reformatted));
    assert_eq!(event(&v2, &v3, "f"), Some(Event::Changed { signature: true }));
    assert_eq!(event(&v3, &v3, "f"), None);
    assert_eq!(event(&v3, &[], "f"), Some(Event::Deleted));
}
