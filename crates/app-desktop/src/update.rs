//! Opt-in update check (off by default). Compares `refs/tags/vX.Y.Z[-pre]` names.

/// Parse `1.2.3` / `1.0.0-rc.1` into a comparable tuple. Pre-releases sort before releases.
pub fn parse_version(v: &str) -> Option<(u64, u64, u64, Option<Vec<String>>)> {
    let v = v.trim().trim_start_matches('v');
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, Some(p.split('.').map(str::to_owned).collect())),
        None => (v, None),
    };
    let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
    Some((it.next()??, it.next()??, it.next()??, pre))
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (Some(a), Some(b)) = (parse_version(candidate), parse_version(current)) else {
        return false;
    };
    if (a.0, a.1, a.2) != (b.0, b.1, b.2) {
        return (a.0, a.1, a.2) > (b.0, b.1, b.2);
    }
    match (&a.3, &b.3) {
        (None, Some(_)) => true,
        (Some(_), None) | (None, None) => false,
        (Some(x), Some(y)) => {
            for (p, q) in x.iter().zip(y) {
                let ord = match (p.parse::<u64>(), q.parse::<u64>()) {
                    (Ok(m), Ok(n)) => m.cmp(&n),
                    _ => p.cmp(q),
                };
                if ord != std::cmp::Ordering::Equal {
                    return ord == std::cmp::Ordering::Greater;
                }
            }
            x.len() > y.len()
        }
    }
}

/// The newest tag in `git ls-remote --tags` output that is newer than `current`.
pub fn newer_version(current: &str, ls_remote: &str) -> Option<String> {
    ls_remote
        .lines()
        .filter_map(|l| {
            l.split('\t')
                .nth(1)?
                .strip_prefix("refs/tags/")
                .map(str::to_owned)
        })
        .filter(|t| is_newer(t, current))
        .max_by(|a, b| {
            if is_newer(a, b) {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Less
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordering() {
        assert!(is_newer("1.0.0", "1.0.0-rc.1"));
        assert!(is_newer("1.0.0-rc.2", "1.0.0-rc.1"));
        assert!(is_newer("v1.0.0-rc.10", "1.0.0-rc.9"));
        assert!(!is_newer("0.9.0", "1.0.0-rc.1"));
        assert!(!is_newer("1.0.0-rc.1", "1.0.0-rc.1"));
        let out = "a\trefs/tags/v0.8.0-beta.4\nb\trefs/tags/v1.0.0-rc.1\nc\trefs/tags/v1.0.0\nd\trefs/tags/v1.0.1\n";
        assert_eq!(newer_version("1.0.0-rc.1", out).as_deref(), Some("v1.0.1"));
        assert_eq!(newer_version("2.0.0", out), None);
    }
}
