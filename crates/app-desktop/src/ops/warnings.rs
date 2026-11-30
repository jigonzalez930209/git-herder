//! Pre-commit warnings and Conventional Commits lint.
use super::*;

/// Pre-commit warnings (never blocking).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommitWarning {
    LargeFile(String, u64),
    PossibleSecret(String, String),
    ConflictMarkers(String),
    MixedLineEndings(String),
}

impl CommitWarning {
    pub fn text(&self) -> String {
        match self {
            CommitWarning::LargeFile(p, s) => format!("{p} is large ({:.1} MB)", *s as f64 / 1_048_576.0),
            CommitWarning::PossibleSecret(p, k) => format!("{p} may contain a secret ({k})"),
            CommitWarning::ConflictMarkers(p) => format!("{p} contains conflict markers"),
            CommitWarning::MixedLineEndings(p) => format!("{p} mixes CRLF and LF line endings"),
        }
    }
}

pub(crate) const SECRET_PATTERNS: &[(&str, &str)] = &[
    ("-----BEGIN RSA PRIVATE KEY-----", "private key"),
    ("-----BEGIN OPENSSH PRIVATE KEY-----", "private key"),
    ("-----BEGIN PRIVATE KEY-----", "private key"),
    ("-----BEGIN EC PRIVATE KEY-----", "private key"),
    ("AKIA", "AWS access key id"),
    ("ghp_", "GitHub token"),
    ("github_pat_", "GitHub token"),
    ("glpat-", "GitLab token"),
    ("xoxb-", "Slack token"),
    ("sk_live_", "Stripe key"),
    ("AIza", "Google API key"),
];

/// Lightweight scan of staged additions.
pub fn commit_warnings(staged: &[FileDiff], root: &std::path::Path, large_mb: u64) -> Vec<CommitWarning> {
    let mut w = Vec::new();
    for f in staged {
        let path = f.path().to_owned();
        if let Ok(m) = std::fs::metadata(root.join(&path))
            && m.len() > large_mb * 1_048_576
        {
            w.push(CommitWarning::LargeFile(path.clone(), m.len()));
        }
        let added: Vec<&str> = f
            .hunks
            .iter()
            .flat_map(|h| &h.lines)
            .filter(|l| l.kind == git_core::diff::LineKind::Added)
            .map(|l| l.content.as_str())
            .collect();
        if let Some((_, kind)) = SECRET_PATTERNS.iter().find(|(pat, _)| {
            added.iter().any(|l| match l.find(pat) {
                // Token prefixes must be followed by enough token characters.
                Some(i) if pat.len() < 10 => {
                    l[i + pat.len()..]
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                        .count()
                        >= 16
                }
                Some(_) => true,
                None => false,
            })
        }) {
            w.push(CommitWarning::PossibleSecret(path.clone(), (*kind).to_owned()));
        }
        if added
            .iter()
            .any(|l| l.starts_with("<<<<<<< ") || l.starts_with(">>>>>>> ") || *l == "=======")
        {
            w.push(CommitWarning::ConflictMarkers(path.clone()));
        }
        let crlf = added.iter().filter(|l| l.ends_with('\r')).count();
        if crlf > 0 && crlf < added.len() {
            w.push(CommitWarning::MixedLineEndings(path));
        }
    }
    w
}

/// Conventional Commits check of the first line; `None` when valid.
pub fn lint_conventional(subject: &str) -> Option<String> {
    const TYPES: &[&str] = &[
        "feat", "fix", "docs", "style", "refactor", "perf", "test", "build", "ci", "chore", "revert",
    ];
    let Some((head, desc)) = subject.split_once(": ") else {
        return Some("expected `type(scope): description`".into());
    };
    let ty = head.trim_end_matches('!').split('(').next().unwrap_or("");
    if !TYPES.contains(&ty) {
        return Some(format!("unknown type `{ty}` (use one of {})", TYPES.join(", ")));
    }
    if head.contains('(') && !head.trim_end_matches('!').ends_with(')') {
        return Some("unclosed scope parenthesis".into());
    }
    if desc.trim().is_empty() {
        return Some("description is empty".into());
    }
    None
}
