//! Small process-tree and URL credential helpers for the Git runner.
use std::borrow::Cow;
use std::process::Child;

/// Terminates `child` and, on Unix, its process group (`-pid`).
pub(crate) fn kill_tree(child: &mut Child) {
    // A system call, not the `kill` program: starting a process takes long exactly when
    // the machine is busy, and cancelling has to be immediate. A pid of 0 or 1 would name
    // our own group or every process: never signal those.
    #[cfg(unix)]
    if child.id() > 1
        && let Some(pid) = i32::try_from(child.id())
            .ok()
            .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Replaces embedded credentials in `scheme://user:pass@host/...` with `<credentials>`.
pub fn scrub_url_creds(s: &str) -> Cow<'_, str> {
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

    /// The children of the killed process go with it, and nothing else does.
    #[cfg(unix)]
    #[test]
    fn kills_the_whole_group() {
        use std::io::Read;
        use std::os::unix::process::CommandExt;
        let mut child = std::process::Command::new("sh")
            .args(["-c", "sleep 60 & echo started; wait"])
            .stdout(std::process::Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        let mut out = child.stdout.take().unwrap();
        let mut first = [0u8; 8];
        out.read_exact(&mut first).unwrap();
        let t0 = std::time::Instant::now();
        super::kill_tree(&mut child);
        // The pipe closes only when the grandchild that inherited it is gone too.
        out.read_to_end(&mut Vec::new()).unwrap();
        assert!(t0.elapsed() < std::time::Duration::from_secs(20));
    }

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
