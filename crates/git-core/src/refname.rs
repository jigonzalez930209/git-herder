//! `git check-ref-format` rules, implemented locally so invalid names never reach Git.

/// Validate a full or partial ref name (e.g. `heads/feature/x`, `v1.0`).
pub fn validate_ref_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("name is empty".into());
    }
    if name == "@" {
        return Err("'@' is not a valid name".into());
    }
    // A leading '-' would be parsed by Git as an option (argument injection).
    if name.starts_with('-') {
        return Err("name cannot start with '-'".into());
    }
    if name.starts_with('/') || name.ends_with('/') || name.contains("//") {
        return Err("slashes must separate non-empty components".into());
    }
    if name.ends_with('.') {
        return Err("name cannot end with '.'".into());
    }
    if name.contains("..") || name.contains("@{") {
        return Err("name cannot contain '..' or '@{'".into());
    }
    if let Some(c) = name.chars().find(|c| c.is_control() || " ~^:?*[\\".contains(*c)) {
        return Err(format!("name cannot contain {c:?}"));
    }
    for comp in name.split('/') {
        if comp.starts_with('.') {
            return Err("components cannot start with '.'".into());
        }
        if comp.ends_with(".lock") {
            return Err("components cannot end with '.lock'".into());
        }
    }
    Ok(())
}

/// Validate a branch name (additionally: cannot start with '-' or be `HEAD`).
pub fn validate_branch_name(name: &str) -> Result<(), String> {
    if name.starts_with('-') {
        return Err("name cannot start with '-'".into());
    }
    if name == "HEAD" {
        return Err("'HEAD' is reserved".into());
    }
    validate_ref_name(name)
}

/// Validate a commit-ish argument (oid, ref, `HEAD~2`...) so it can never be parsed as an option.
pub fn validate_revision(rev: &str) -> Result<(), String> {
    if rev.is_empty() || rev.starts_with('-') || rev.chars().any(|c| c.is_control() || c == ' ') {
        Err(format!("invalid revision: {rev:?}"))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ref_rules() {
        for ok in ["main", "feature/x-1", "v1.0.0", "ñandú/ü", "release/2024.1"] {
            assert!(validate_branch_name(ok).is_ok(), "{ok}");
        }
        for bad in [
            "", "-x", "HEAD", "a..b", "a b", "a~1", "x^", "a:b", "a?", "a*", "a[", "a\\b", "/a", "a/",
            "a//b", ".a", "a/.b", "a.lock", "a.", "a@{1}", "@",
        ] {
            assert!(validate_branch_name(bad).is_err(), "{bad}");
        }
        assert!(validate_revision("--upload-pack=x").is_err());
        assert!(validate_revision("HEAD~2").is_ok());
    }
}
