//! Dependency map between the workspace's repositories, read from their manifests:
//! Cargo (`path` / `git` dependencies and package names), npm (`package.json` names,
//! `file:` / `link:` / git specs), Go (`go.mod` module, require, replace), Python
//! (`pyproject.toml` names and path dependencies), Git submodules and docker compose
//! build contexts. An edge `a → b` means *a depends on b*: a change in b ripples to a.
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use repo_store::ProjectId;
use serde_json::Value;

/// What a repository is known as, and what it points at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    /// Package / module names it publishes.
    pub names: BTreeSet<String>,
    /// (dependency name, how) — matched against other repositories' names.
    pub deps: Vec<(String, &'static str)>,
    /// Paths it points at (path deps, replace, build contexts), relative to its root.
    pub paths: Vec<(PathBuf, &'static str)>,
    /// Git URLs it points at (git deps, submodules).
    pub urls: Vec<(String, &'static str)>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Edge {
    pub from: ProjectId,
    pub to: ProjectId,
    /// "Cargo", "npm", "Go", "Python", "submodule", "compose".
    pub via: &'static str,
}

fn read(root: &Path, file: &str) -> Option<String> {
    std::fs::read_to_string(root.join(file)).ok()
}

fn cargo(src: &str, m: &mut Manifest) {
    let Ok(v) = src.parse::<toml::Table>() else { return };
    if let Some(n) = v
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
    {
        m.names.insert(n.to_owned());
    }
    let tables = ["dependencies", "dev-dependencies", "build-dependencies"];
    let mut sections: Vec<&toml::Table> = tables.iter().filter_map(|t| v.get(*t)?.as_table()).collect();
    if let Some(ws) = v
        .get("workspace")
        .and_then(|w| w.get("dependencies"))
        .and_then(|d| d.as_table())
    {
        sections.push(ws);
    }
    for t in sections {
        for (name, spec) in t {
            let real = spec.get("package").and_then(|p| p.as_str()).unwrap_or(name);
            m.deps.push((real.to_owned(), "Cargo"));
            if let Some(p) = spec.get("path").and_then(|p| p.as_str()) {
                m.paths.push((p.into(), "Cargo"));
            }
            if let Some(u) = spec.get("git").and_then(|g| g.as_str()) {
                m.urls.push((u.to_owned(), "Cargo"));
            }
        }
    }
}

fn npm(src: &str, m: &mut Manifest) {
    let Ok(v) = serde_json::from_str::<Value>(src) else {
        return;
    };
    if let Some(n) = v.get("name").and_then(Value::as_str) {
        m.names.insert(n.to_owned());
    }
    for key in [
        "dependencies",
        "devDependencies",
        "peerDependencies",
        "optionalDependencies",
    ] {
        for (name, spec) in v.get(key).and_then(Value::as_object).into_iter().flatten() {
            m.deps.push((name.clone(), "npm"));
            let spec = spec.as_str().unwrap_or("");
            if let Some(p) = spec.strip_prefix("file:").or_else(|| spec.strip_prefix("link:")) {
                m.paths.push((p.into(), "npm"));
            } else if spec.starts_with("git") || spec.contains("://") {
                m.urls.push((spec.trim_start_matches("git+").to_owned(), "npm"));
            }
        }
    }
}

fn go_mod(src: &str, m: &mut Manifest) {
    let mut in_require = false;
    for l in src.lines().map(str::trim) {
        if let Some(n) = l.strip_prefix("module ") {
            m.names.insert(n.trim().to_owned());
        } else if l.starts_with("require (") {
            in_require = true;
        } else if in_require && l == ")" {
            in_require = false;
        } else if let Some(r) = l.strip_prefix("require ").or(in_require.then_some(l)) {
            if let Some(name) = r.split_whitespace().next().filter(|n| !n.starts_with("//")) {
                m.deps.push((name.to_owned(), "Go"));
            }
        } else if let Some(r) = l.strip_prefix("replace ")
            && let Some((_, to)) = r.split_once("=>")
        {
            let to = to.split_whitespace().next().unwrap_or("");
            if to.starts_with('.') || to.starts_with('/') {
                m.paths.push((to.into(), "Go"));
            }
        }
    }
}

fn pyproject(src: &str, m: &mut Manifest) {
    let Ok(v) = src.parse::<toml::Table>() else { return };
    let project = v.get("project");
    if let Some(n) = project.and_then(|p| p.get("name")).and_then(|n| n.as_str()) {
        m.names.insert(n.to_owned());
    }
    for d in project
        .and_then(|p| p.get("dependencies"))
        .and_then(|d| d.as_array())
        .into_iter()
        .flatten()
    {
        if let Some(s) = d.as_str() {
            // "requests>=2", "pkg @ file:///…": the name is the leading identifier.
            let name: String = s
                .chars()
                .take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
                .collect();
            m.deps.push((name, "Python"));
        }
    }
    let poetry = v.get("tool").and_then(|t| t.get("poetry"));
    if let Some(n) = poetry.and_then(|p| p.get("name")).and_then(|n| n.as_str()) {
        m.names.insert(n.to_owned());
    }
    for (name, spec) in poetry
        .and_then(|p| p.get("dependencies"))
        .and_then(|d| d.as_table())
        .into_iter()
        .flatten()
    {
        m.deps.push((name.clone(), "Python"));
        if let Some(p) = spec.get("path").and_then(|p| p.as_str()) {
            m.paths.push((p.into(), "Python"));
        }
    }
}

fn gitmodules(src: &str, m: &mut Manifest) {
    for l in src.lines().map(str::trim) {
        if let Some(u) = l.strip_prefix("url") {
            let u = u.trim_start_matches([' ', '=']).trim();
            m.urls.push((u.to_owned(), "submodule"));
        }
    }
}

fn compose(src: &str, m: &mut Manifest) {
    for l in src.lines().map(str::trim) {
        let v = l
            .strip_prefix("build:")
            .or_else(|| l.strip_prefix("context:"))
            .map(str::trim);
        if let Some(p) = v.filter(|p| p.starts_with('.') || p.starts_with('/')) {
            m.paths.push((p.trim_matches(['"', '\'']).into(), "compose"));
        }
    }
}

/// The manifest facts of the repository at `root` (work tree).
pub fn read_manifest(root: &Path) -> Manifest {
    let mut m = Manifest::default();
    if let Some(s) = read(root, "Cargo.toml") {
        cargo(&s, &mut m);
    }
    if let Some(s) = read(root, "package.json") {
        npm(&s, &mut m);
    }
    if let Some(s) = read(root, "go.mod") {
        go_mod(&s, &mut m);
    }
    if let Some(s) = read(root, "pyproject.toml") {
        pyproject(&s, &mut m);
    }
    if let Some(s) = read(root, ".gitmodules") {
        gitmodules(&s, &mut m);
    }
    for f in [
        "docker-compose.yml",
        "docker-compose.yaml",
        "compose.yml",
        "compose.yaml",
    ] {
        if let Some(s) = read(root, f) {
            compose(&s, &mut m);
        }
    }
    m
}

/// `https://host/o/r.git`, `git@host:o/r` → `host/o/r` (to compare URLs).
pub fn normalize_url(u: &str) -> String {
    let u = u.trim().trim_end_matches('/').trim_end_matches(".git");
    let rest = u.split("://").nth(1).unwrap_or(u);
    let rest = rest.rsplit('@').next().unwrap_or(rest);
    rest.replacen(':', "/", 1).to_ascii_lowercase()
}

/// One repository: id, root, remote URLs and its manifest.
pub struct RepoFacts {
    pub id: ProjectId,
    pub root: PathBuf,
    pub remotes: Vec<String>,
    pub manifest: Manifest,
}

/// `a/b/../c` → `a/c` without touching the disk (for paths that do not exist).
fn lexical(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// Edges `a → b` (a depends on b), sorted and without duplicates.
pub fn edges(repos: &[RepoFacts]) -> Vec<Edge> {
    let canon = |p: &Path| p.canonicalize().unwrap_or_else(|_| lexical(p));
    let roots: Vec<(ProjectId, PathBuf)> = repos.iter().map(|r| (r.id, canon(&r.root))).collect();
    let mut by_name: HashMap<&str, ProjectId> = HashMap::new();
    let mut by_url: HashMap<String, ProjectId> = HashMap::new();
    for r in repos {
        for n in &r.manifest.names {
            by_name.insert(n.as_str(), r.id);
        }
        for u in &r.remotes {
            by_url.insert(normalize_url(u), r.id);
        }
    }
    let mut out = BTreeSet::new();
    for r in repos {
        let mut add = |to: ProjectId, via| {
            if to != r.id {
                out.insert(Edge { from: r.id, to, via });
            }
        };
        for (name, via) in &r.manifest.deps {
            if let Some(&to) = by_name.get(name.as_str()) {
                add(to, via);
            }
        }
        for (u, via) in &r.manifest.urls {
            if let Some(&to) = by_url.get(&normalize_url(u)) {
                add(to, via);
            }
        }
        for (p, via) in &r.manifest.paths {
            let target = canon(&r.root.join(p));
            // The repository whose root contains the target (the deepest one).
            if let Some((to, _)) = roots
                .iter()
                .filter(|(_, root)| target.starts_with(root))
                .max_by_key(|(_, root)| root.components().count())
            {
                add(*to, via);
            }
        }
    }
    out.into_iter().collect()
}

/// Repositories in an order where each one comes after what it depends on (cycles
/// broken by the given order).
pub fn dependency_order(ids: &[ProjectId], edges: &[Edge]) -> Vec<ProjectId> {
    let mut out: Vec<ProjectId> = Vec::new();
    let mut visiting = BTreeSet::new();
    fn visit(
        id: ProjectId,
        ids: &[ProjectId],
        edges: &[Edge],
        seen: &mut BTreeSet<ProjectId>,
        out: &mut Vec<ProjectId>,
    ) {
        if out.contains(&id) || !seen.insert(id) {
            return;
        }
        for e in edges.iter().filter(|e| e.from == id && ids.contains(&e.to)) {
            visit(e.to, ids, edges, seen, out);
        }
        out.push(id);
    }
    for &id in ids {
        visit(id, ids, edges, &mut visiting, &mut out);
    }
    out
}

/// Repositories affected by a change in `id` (everything that depends on it, directly
/// or not).
pub fn ripple(id: ProjectId, edges: &[Edge]) -> Vec<ProjectId> {
    let mut out: Vec<ProjectId> = Vec::new();
    let mut stack = vec![id];
    while let Some(x) = stack.pop() {
        for e in edges.iter().filter(|e| e.to == x) {
            if e.from != id && !out.contains(&e.from) {
                out.push(e.from);
                stack.push(e.from);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(id: ProjectId, root: &str, remotes: &[&str], m: Manifest) -> RepoFacts {
        RepoFacts {
            id,
            root: root.into(),
            remotes: remotes.iter().map(|s| s.to_string()).collect(),
            manifest: m,
        }
    }

    fn parse(f: fn(&str, &mut Manifest), src: &str) -> Manifest {
        let mut m = Manifest::default();
        f(src, &mut m);
        m
    }

    #[test]
    fn each_ecosystem() {
        let c = parse(
            cargo,
            "[package]\nname = \"api\"\n[dependencies]\ncore-lib = { path = \"../core\" }\nnet = { git = \"https://github.com/o/net\" }\nserde = \"1\"\n",
        );
        assert!(c.names.contains("api"));
        assert_eq!(c.paths, vec![(PathBuf::from("../core"), "Cargo")]);
        assert_eq!(c.urls[0].0, "https://github.com/o/net");
        let n = parse(
            npm,
            r#"{"name":"@o/web","dependencies":{"@o/ui":"file:../ui","left-pad":"^1"}}"#,
        );
        assert!(n.names.contains("@o/web") && n.deps.iter().any(|d| d.0 == "@o/ui"));
        assert_eq!(n.paths[0].0, PathBuf::from("../ui"));
        let g = parse(
            go_mod,
            "module github.com/o/svc\nrequire (\n\tgithub.com/o/lib v1.2.0\n)\nreplace github.com/o/lib => ../lib\n",
        );
        assert!(g.names.contains("github.com/o/svc") && g.deps.iter().any(|d| d.0 == "github.com/o/lib"));
        assert_eq!(g.paths[0].0, PathBuf::from("../lib"));
        let p = parse(
            pyproject,
            "[project]\nname = \"worker\"\ndependencies = [\"shared-models>=2\", \"requests\"]\n",
        );
        assert!(p.names.contains("worker") && p.deps.iter().any(|d| d.0 == "shared-models"));
        let s = parse(
            gitmodules,
            "[submodule \"vendor/proto\"]\n\tpath = vendor/proto\n\turl = git@github.com:o/proto.git\n",
        );
        assert_eq!(s.urls[0].0, "git@github.com:o/proto.git");
        let d = parse(compose, "services:\n  api:\n    build: ../api\n");
        assert_eq!(d.paths[0].0, PathBuf::from("../api"));
    }

    #[test]
    fn edges_by_name_url_and_path_and_order() {
        let mut web = Manifest::default();
        web.deps.push(("@o/ui".into(), "npm"));
        let mut ui = Manifest::default();
        ui.names.insert("@o/ui".into());
        ui.urls
            .push(("https://github.com/o/proto.git".into(), "submodule"));
        let mut api = Manifest::default();
        api.paths.push(("../proto".into(), "Cargo"));
        let repos = vec![
            facts(1, "/w/web", &[], web),
            facts(2, "/w/ui", &[], ui),
            facts(
                3,
                "/w/proto",
                &["git@github.com:o/proto.git"],
                Manifest::default(),
            ),
            facts(4, "/w/api", &[], api),
        ];
        let e = edges(&repos);
        assert_eq!(
            e,
            vec![
                Edge {
                    from: 1,
                    to: 2,
                    via: "npm"
                },
                Edge {
                    from: 2,
                    to: 3,
                    via: "submodule"
                },
                Edge {
                    from: 4,
                    to: 3,
                    via: "Cargo"
                },
            ]
        );
        assert_eq!(dependency_order(&[1, 2, 3, 4], &e), vec![3, 2, 1, 4]);
        let mut r = ripple(3, &e);
        r.sort();
        assert_eq!(r, vec![1, 2, 4], "a change in proto ripples to ui, web and api");
    }
}
