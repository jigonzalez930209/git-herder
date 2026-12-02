//! Secret scanner run before a commit (staged changes) or a push (commits to push):
//! private keys, cloud and forge tokens, credentials in URLs, `password = "…"`
//! assignments and `.env` files. A finding blocks the operation until the user unstages
//! the file, ignores it, or explicitly continues. A line containing
//! `githerder:allow-secret` is never reported (known test fixtures).
use git_core::diff::{FileDiff, LineKind};

/// One possible secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub path: String,
    /// Line in the new file (0 for path-only findings such as `.env`).
    pub line: usize,
    pub rule: &'static str,
    /// The line with the secret masked (safe to show).
    pub excerpt: String,
}

const ALLOW: &str = "githerder:allow-secret";

fn token_chars(s: &str) -> usize {
    s.chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .count()
}

/// `prefix` followed by at least `min` token characters.
fn prefixed(line: &str, prefix: &str, min: usize) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = line[from..].find(prefix) {
        let at = from + i;
        // Not the middle of a longer word.
        let before_ok = at == 0
            || !line[..at]
                .chars()
                .last()
                .is_some_and(|c| c.is_ascii_alphanumeric());
        if before_ok && token_chars(&line[at + prefix.len()..]) >= min {
            return Some(at);
        }
        from = at + prefix.len();
    }
    None
}

/// Values that look like placeholders, not secrets.
fn placeholder(v: &str) -> bool {
    let l = v.to_ascii_lowercase();
    v.len() < 8
        || v.starts_with('$')
        || v.starts_with('<')
        || v.starts_with('{')
        || v.starts_with('%')
        || [
            "changeme",
            "example",
            "password",
            "xxxx",
            "****",
            "your_",
            "your-",
            "placeholder",
            "dummy",
            "test",
            "secret",
        ]
        .iter()
        .any(|p| l.contains(p))
}

/// `password = "…"`, `api_key: '…'`, `token="…"` with a non-placeholder value.
fn assignment(line: &str) -> Option<usize> {
    let l = line.to_ascii_lowercase();
    for key in [
        "password",
        "passwd",
        "secret_key",
        "api_key",
        "apikey",
        "access_token",
        "auth_token",
        "client_secret",
    ] {
        let Some(k) = l.find(key) else { continue };
        let rest = &line[k + key.len()..];
        let rest = rest.trim_start_matches(|c: char| c == '"' || c == '\'' || c.is_whitespace());
        let Some(rest) = rest.strip_prefix('=').or_else(|| rest.strip_prefix(':')) else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(q) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') else {
            continue;
        };
        let value: String = rest[1..].chars().take_while(|c| *c != q).collect();
        if !placeholder(&value) {
            return Some(k);
        }
    }
    None
}

/// `scheme://user:password@host`
fn url_credentials(line: &str) -> Option<usize> {
    let i = line.find("://")?;
    let rest = &line[i + 3..];
    let at = rest.find('@')?;
    let userinfo = &rest[..at];
    let (_, pass) = userinfo.split_once(':')?;
    (!userinfo.contains('/') && !userinfo.contains(' ') && !placeholder(pass)).then_some(i)
}

fn jwt(line: &str) -> Option<usize> {
    let i = line.find("eyJ")?;
    let tok: String = line[i..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    let parts: Vec<&str> = tok.split('.').collect();
    (parts.len() == 3 && parts.iter().all(|p| p.len() >= 10) && parts[1].starts_with("eyJ")).then_some(i)
}

type Rule = (&'static str, fn(&str) -> Option<usize>);

const RULES: &[Rule] = &[
    ("private key", |l| {
        l.find("PRIVATE KEY-----").filter(|_| l.contains("-----BEGIN"))
    }),
    ("AWS access key", |l| {
        let i = prefixed(l, "AKIA", 16)?;
        l[i + 4..i + 20]
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            .then_some(i)
    }),
    ("GitHub token", |l| {
        ["ghp_", "gho_", "ghu_", "ghs_", "ghr_"]
            .iter()
            .find_map(|p| prefixed(l, p, 36))
            .or_else(|| prefixed(l, "github_pat_", 60))
    }),
    ("GitLab token", |l| prefixed(l, "glpat-", 20)),
    ("Slack token", |l| {
        ["xoxb-", "xoxp-", "xoxa-", "xoxs-"]
            .iter()
            .find_map(|p| prefixed(l, p, 20))
    }),
    ("Stripe key", |l| {
        prefixed(l, "sk_live_", 20).or_else(|| prefixed(l, "rk_live_", 20))
    }),
    ("Google API key", |l| prefixed(l, "AIza", 35)),
    ("JSON Web Token", jwt),
    ("credentials in a URL", url_credentials),
    ("password or key assignment", assignment),
];

fn mask(line: &str, at: usize) -> String {
    let line = line.trim_end();
    let keep = at.min(line.len()) + 6;
    let shown: String = line.chars().take(keep.min(line.chars().count())).collect();
    let hidden = line.chars().count().saturating_sub(keep);
    let mut s = shown;
    if hidden > 0 {
        s.push_str(&"•".repeat(hidden.min(12)));
    }
    s
}

/// A `.env` file (not an example / template).
fn env_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    (name == ".env" || name.starts_with(".env."))
        && ![".example", ".sample", ".template", ".dist"]
            .iter()
            .any(|s| name.ends_with(s))
}

/// Scans the added lines of `files` (a staged diff, or the diff of commits to push).
pub fn scan(files: &[FileDiff]) -> Vec<Finding> {
    let mut out = Vec::new();
    for f in files {
        let path = f.path().to_owned();
        if env_file(&path)
            && f.hunks
                .iter()
                .any(|h| h.lines.iter().any(|l| l.kind == LineKind::Added))
        {
            out.push(Finding {
                path: path.clone(),
                line: 0,
                rule: "environment file",
                excerpt: String::new(),
            });
        }
        for h in &f.hunks {
            for l in h.lines.iter().filter(|l| l.kind == LineKind::Added) {
                if l.content.contains(ALLOW) {
                    continue;
                }
                if let Some((rule, at)) = RULES.iter().find_map(|(r, f)| f(&l.content).map(|at| (*r, at))) {
                    out.push(Finding {
                        path: path.clone(),
                        line: l.new_no.unwrap_or(0) as usize,
                        rule,
                        excerpt: mask(&l.content, at),
                    });
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(line: &str) -> Option<&'static str> {
        RULES.iter().find_map(|(r, f)| f(line).map(|_| *r))
    }

    /// Fake secrets with the real shapes (none of them is valid anywhere).
    const TRUE_POSITIVES: &[(&str, &str)] = &[
        ("-----BEGIN OPENSSH PRIVATE KEY-----", "private key"),
        ("-----BEGIN RSA PRIVATE KEY-----", "private key"),
        (
            concat!("aws_access_key_id = AK", "IAIOSFODNN7EXAMPLE"),
            "AWS access key",
        ),
        (
            concat!("token: gh", "p_abcdefghijklmnopqrstuvwxyz0123456789"),
            "GitHub token",
        ),
        (concat!("GITLAB=gl", "pat-abcdefghij0123456789"), "GitLab token"),
        (concat!("SLACK=xo", "xb-123456789012-abcdefghijkl"), "Slack token"),
        (
            concat!("stripe.key = 'sk_", "live_abcdefghijklmnopqrstuvwx'"),
            "Stripe key",
        ),
        (
            concat!("key=AI", "zaSyA1234567890abcdefghijklmnopqrstuv"),
            "Google API key",
        ),
        (
            "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghijklmnop",
            "JSON Web Token",
        ),
        (
            "url = https://deploy:Sup3rS3cr3tPass@git.example.org/repo.git",
            "credentials in a URL",
        ),
        ("DB_PASSWORD = \"h7#kLp9!qZ2w\"", "password or key assignment"),
        (
            "\"api_key\": \"9f8e7d6c5b4a3f2e1d0c\"",
            "password or key assignment",
        ),
    ];

    /// Look alike but are not secrets: must not be reported.
    const FALSE_POSITIVES: &[&str] = &[
        "let password = read_password();",
        "password = \"changeme\"",
        "PASSWORD=${DB_PASSWORD}",
        "api_key: \"<your-api-key>\"",
        "password = \"\"",
        "// see https://github.com/o/r for the AKIA prefix of AWS keys",
        "const PREFIX: &str = \"ghp_\";",
        "git clone https://github.com/o/r.git",
        "ssh://git@github.com/o/r.git",
        "url = https://user@host/repo",
        "token = \"test-token-value\"",
        "SHAKIAPROXY",
        "eyJ not a jwt",
        "-----BEGIN CERTIFICATE-----",
        "-----BEGIN PUBLIC KEY-----",
    ];

    #[test]
    fn corpus_true_positives() {
        for (line, rule) in TRUE_POSITIVES {
            assert_eq!(hit(line), Some(*rule), "missed: {line}");
        }
    }

    #[test]
    fn corpus_false_positives() {
        for line in FALSE_POSITIVES {
            assert_eq!(hit(line), None, "false positive: {line}");
        }
    }

    #[test]
    fn env_files_and_masking() {
        assert!(env_file(".env") && env_file("api/.env.production"));
        assert!(!env_file(".env.example") && !env_file("docs/env.md"));
        let m = mask(concat!("token: gh", "p_abcdefghijklmnopqrstuvwxyz0123456789"), 7);
        assert!(m.starts_with("token: ghp_ab") && m.contains('•') && !m.contains("0123456789"));
    }
}
