//! Small process-tree and URL credential helpers for the Git runner.
use std::borrow::Cow;
use std::process::Child;

/// Terminates `child` and, on Unix, its process group (`-pid`).
pub(crate) fn kill_tree(child: &mut Child) {
    // `-s KILL --` keeps the negative pid an operand: procps-ng 3.3 (Ubuntu 22.04)
    // misreads `kill -KILL -<pid>`, and on the CI runner that killed every process of the
    // user. A pid of 0 or 1 would name our own group or every process: never send those.
    #[cfg(unix)]
    if child.id() > 1 {
        let _ = std::process::Command::new("kill")
            .args(["-s", "KILL", "--", &format!("-{}", child.id())])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Replaces embedded credentials in `scheme://user:pass@host/...` with `<credentials>`.
pub(crate) fn scrub_url_creds(s: &str) -> Cow<'_, str> {
    let Some((scheme, rest)) = s.split_once("://") else {
        return Cow::Borrowed(s);
    };
    let authority_end = rest.find('/').unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let Some((_, host)) = authority.split_once('@') else {
        return Cow::Borrowed(s);
    };
    Cow::Owned(format!(
        "{scheme}://<credentials>@{host}{}",
        &rest[authority_end..]
    ))
}

#[cfg(test)]
mod tests {
    use super::scrub_url_creds;

    #[test]
    fn scrubs_url_credentials() {
        assert_eq!(
            scrub_url_creds("https://user:secret@example.com/org/repo.git"),
            "https://<credentials>@example.com/org/repo.git"
        );
        assert_eq!(
            scrub_url_creds("https://example.com/org/repo.git"),
            "https://example.com/org/repo.git"
        );
    }
}
