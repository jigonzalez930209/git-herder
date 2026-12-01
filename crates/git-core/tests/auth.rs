//! Authentication matrix, automated: real servers on 127.0.0.1 and keys made for the
//! test. Background commands must use the user's own Git configuration and never wait
//! for a human (wrong credentials fail fast as `AuthRequired`).
//!
//! * SSH with a key (`core.sshCommand`) and through `ssh-agent`;
//! * HTTP with Basic auth served by `git http-backend`, credentials from a helper;
//! * signed commits with GPG and with SSH keys.
//!
//! A case whose tool is missing is reported and skipped, except under CI (`CI` set),
//! where a missing tool is a failure.
//!
//! Windows runs the HTTP (credential helper) and SSH-signing cases; the `sshd`, agent
//! and GPG-wrapper cases are Unix-only.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use git_core::repo::{CommitOptions, PushOptions, SignatureStatus};
use git_core::*;
use test_fixtures::{TestRepo, hermetic_env};

fn c() -> CancelToken {
    CancelToken::new()
}

fn have(tool: &str) -> bool {
    let probe = if cfg!(windows) { "where" } else { "which" };
    let found = Command::new(probe)
        .arg(tool)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
        || Path::new(tool).exists();
    if !found {
        assert!(std::env::var_os("CI").is_none(), "{tool} is required in CI");
        eprintln!("skipped: {tool} not installed");
    }
    found
}

fn run(cmd: &mut Command) -> String {
    let out = cmd.output().expect("spawn");
    assert!(
        out.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[cfg(unix)]
fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn wait_port(port: u16) {
    let start = Instant::now();
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "server on {port} did not start"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn keygen(path: &Path) {
    run(Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "test", "-f"])
        .arg(path));
}

/// A bare remote with one commit on `main`, and a clone that will fetch / push to it.
fn remote_and_work() -> (tempfile::TempDir, TestRepo) {
    hermetic_env();
    let mut seed = TestRepo::new();
    seed.commit_file("a.txt", "a\n", "init");
    let bare = seed.add_bare_remote();
    let work = TestRepo::clone_from(bare.path());
    (bare, work)
}

fn push_and_fetch(work: &mut TestRepo, url: &str) -> Result<(), GitError> {
    work.git(&["remote", "set-url", "origin", url]);
    work.commit_file("b.txt", "b\n", "from the app");
    let repo = Repo::new(Git::discover().unwrap(), work.path());
    repo.push(
        &PushOptions {
            remote: Some("origin".into()),
            branch: Some("main".into()),
            ..Default::default()
        },
        &c(),
    )?;
    repo.fetch(Some("origin"), true, &c())?;
    Ok(())
}

// ----------------------------------------------------------------------------- SSH

#[cfg(unix)]
struct Sshd {
    _server: Server,
    port: u16,
    dir: tempfile::TempDir,
}

#[cfg(unix)]
fn sshd() -> Option<Sshd> {
    let sshd = ["/usr/sbin/sshd", "/usr/bin/sshd"]
        .into_iter()
        .find(|p| Path::new(p).exists());
    let Some(sshd) = sshd else {
        have("sshd");
        return None;
    };
    if !have("ssh-keygen") || !have("ssh") {
        return None;
    }
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    keygen(&d.join("host"));
    keygen(&d.join("client"));
    std::fs::copy(d.join("client.pub"), d.join("authorized_keys")).unwrap();
    let port = free_port();
    std::fs::write(
        d.join("sshd_config"),
        format!(
            "Port {port}\nListenAddress 127.0.0.1\nHostKey {host}\nAuthorizedKeysFile {ak}\n\
             PasswordAuthentication no\nKbdInteractiveAuthentication no\nStrictModes no\n\
             PidFile {pid}\nLogLevel ERROR\n",
            host = d.join("host").display(),
            ak = d.join("authorized_keys").display(),
            pid = d.join("sshd.pid").display(),
        ),
    )
    .unwrap();
    let child = Command::new(sshd)
        .args(["-D", "-e", "-f"])
        .arg(d.join("sshd_config"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let server = Server(child);
    wait_port(port);
    Some(Sshd {
        _server: server,
        port,
        dir,
    })
}

#[cfg(unix)]
fn ssh_url(s: &Sshd, bare: &Path) -> String {
    let user = std::env::var("USER").unwrap_or_else(|_| run(Command::new("id").arg("-un")).trim().to_owned());
    format!("ssh://{user}@127.0.0.1:{}{}", s.port, bare.display())
}

#[cfg(unix)]
fn ssh_options(s: &Sshd) -> String {
    format!(
        "-o StrictHostKeyChecking=no -o UserKnownHostsFile={} -o IdentitiesOnly=yes",
        s.dir.path().join("known_hosts").display()
    )
}

#[cfg(unix)]
#[test]
fn ssh_key_from_core_ssh_command() {
    let Some(s) = sshd() else { return };
    let (bare, mut work) = remote_and_work();
    // The user's own ssh command (a specific key) must be used, made non-interactive.
    work.git(&[
        "config",
        "core.sshCommand",
        &format!(
            "ssh -i {} {}",
            s.dir.path().join("client").display(),
            ssh_options(&s)
        ),
    ]);
    push_and_fetch(&mut work, &ssh_url(&s, bare.path())).expect("push and fetch over ssh");
    let remote_log =
        run(Command::new("git")
            .arg("-C")
            .arg(bare.path())
            .args(["log", "--format=%s", "-1", "main"]));
    assert_eq!(remote_log.trim(), "from the app");
}

#[cfg(unix)]
#[test]
fn ssh_through_the_agent() {
    let Some(s) = sshd() else { return };
    if !have("ssh-agent") || !have("ssh-add") {
        return;
    }
    let sock = s.dir.path().join("agent.sock");
    let _agent = Server(
        Command::new("ssh-agent")
            .args(["-D", "-a"])
            .arg(&sock)
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let start = Instant::now();
    while !sock.exists() {
        assert!(start.elapsed() < Duration::from_secs(10), "agent did not start");
        std::thread::sleep(Duration::from_millis(50));
    }
    run(Command::new("ssh-add")
        .arg(s.dir.path().join("client"))
        .env("SSH_AUTH_SOCK", &sock));
    let (bare, mut work) = remote_and_work();
    // No key file: only the agent can authenticate.
    work.git(&[
        "config",
        "core.sshCommand",
        &format!(
            "ssh -o IdentityAgent={} {}",
            sock.display(),
            ssh_options(&s).replace(" -o IdentitiesOnly=yes", "")
        ),
    ]);
    push_and_fetch(&mut work, &ssh_url(&s, bare.path())).expect("push and fetch through the agent");
}

#[cfg(unix)]
#[test]
fn ssh_without_a_usable_key_fails_fast() {
    let Some(s) = sshd() else { return };
    let (bare, mut work) = remote_and_work();
    let other = s.dir.path().join("stranger");
    keygen(&other);
    work.git(&[
        "config",
        "core.sshCommand",
        &format!("ssh -i {} {}", other.display(), ssh_options(&s)),
    ]);
    let start = Instant::now();
    let err = push_and_fetch(&mut work, &ssh_url(&s, bare.path())).expect_err("must be refused");
    assert!(start.elapsed() < Duration::from_secs(30), "waited for a human");
    assert_eq!(err.kind(), Some(FailureKind::AuthRequired), "{err}");
}

// ---------------------------------------------------------------------------- HTTP

/// Basic-auth HTTP front for `git http-backend` (CGI), user `u`, password `p`.
const HTTP_SERVER: &str = r#"
import base64, http.server, os, subprocess, sys
root = sys.argv[1]
want = "Basic " + base64.b64encode(b"u:p").decode()
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def handle_any(self):
        if self.headers.get("Authorization") != want:
            self.send_response(401)
            self.send_header("WWW-Authenticate", 'Basic realm="git"')
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        path, _, query = self.path.partition("?")
        length = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(length) if length else b""
        env = dict(os.environ, GIT_PROJECT_ROOT=root, GIT_HTTP_EXPORT_ALL="1",
                   PATH_INFO=path, QUERY_STRING=query, REQUEST_METHOD=self.command,
                   CONTENT_TYPE=self.headers.get("Content-Type") or "",
                   CONTENT_LENGTH=str(len(body)), REMOTE_USER="u", REMOTE_ADDR="127.0.0.1",
                   GIT_HTTP_RECEIVE_PACK="1")
        out = subprocess.run(["git", "http-backend"], input=body, env=env, capture_output=True).stdout
        head, _, payload = out.partition(b"\r\n\r\n")
        status = 200
        headers = []
        for line in head.split(b"\r\n"):
            k, _, v = line.decode().partition(":")
            if k.lower() == "status":
                status = int(v.strip().split()[0])
            elif k:
                headers.append((k, v.strip()))
        self.send_response(status)
        for k, v in headers:
            self.send_header(k, v)
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)
    do_GET = do_POST = handle_any
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
print(srv.server_address[1], flush=True)  # the port actually bound, no race
srv.serve_forever()
"#;

fn http_server(bare: &Path) -> Option<(Server, String)> {
    let python = if cfg!(windows) { "python" } else { "python3" };
    if !have(python) {
        return None;
    }
    let dir = tempfile::tempdir().unwrap().keep();
    let script = dir.join("server.py");
    std::fs::write(&script, HTTP_SERVER).unwrap();
    let parent = bare.parent().unwrap();
    let mut child = Command::new(python)
        .arg(&script)
        .arg(parent)
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    // The server binds port 0 and prints the port it got: nothing can take it meanwhile.
    let mut line = String::new();
    std::io::BufRead::read_line(
        &mut std::io::BufReader::new(child.stdout.take().unwrap()),
        &mut line,
    )
    .unwrap();
    let port: u16 = line.trim().parse().expect("server port");
    let server = Server(child);
    wait_port(port);
    let name = bare.file_name().unwrap().to_string_lossy();
    Some((server, format!("http://127.0.0.1:{port}/{name}")))
}

fn helper(markers: &Path, user: &str, pass: &str) -> String {
    // A credential helper as users configure one (`!` = shell snippet).
    format!(
        "!f() {{ touch {}; echo username={user}; echo password={pass}; }}; f",
        markers
            .join("helper-used")
            .display()
            .to_string()
            .replace('\\', "/")
    )
}

#[test]
fn http_credentials_from_the_users_helper() {
    let (bare, mut work) = remote_and_work();
    let Some((_server, url)) = http_server(bare.path()) else {
        return;
    };
    let markers = tempfile::tempdir().unwrap();
    work.git(&["config", "credential.helper", &helper(markers.path(), "u", "p")]);
    push_and_fetch(&mut work, &url).expect("push and fetch over http with a helper");
    assert!(markers.path().join("helper-used").exists());
}

#[test]
fn http_wrong_credentials_fail_fast() {
    let (bare, mut work) = remote_and_work();
    let Some((_server, url)) = http_server(bare.path()) else {
        return;
    };
    let markers = tempfile::tempdir().unwrap();
    work.git(&[
        "config",
        "credential.helper",
        &helper(markers.path(), "u", "wrong"),
    ]);
    let start = Instant::now();
    let err = push_and_fetch(&mut work, &url).expect_err("must be refused");
    assert!(start.elapsed() < Duration::from_secs(30), "waited for a human");
    assert_eq!(err.kind(), Some(FailureKind::AuthRequired), "{err}");
}

// ------------------------------------------------------------------------- signing

fn signed_commit_status(work: &TestRepo) -> SignatureStatus {
    let repo = Repo::new(Git::discover().unwrap(), work.path());
    work.write("s.txt", "signed\n");
    repo.stage(&["s.txt"], &c()).unwrap();
    repo.commit("signed commit", &CommitOptions::default(), &c())
        .expect("signed commit");
    let head = repo.head_oid(&c()).unwrap().unwrap();
    repo.commit_details(&head, &c()).unwrap().signature
}

#[test]
fn ssh_signed_commits() {
    if !have("ssh-keygen") {
        return;
    }
    hermetic_env();
    let mut work = TestRepo::new();
    work.commit_file("a.txt", "a\n", "init");
    let keys = tempfile::tempdir().unwrap();
    let key = keys.path().join("sign");
    keygen(&key);
    let pubkey = std::fs::read_to_string(key.with_extension("pub")).unwrap();
    let allowed = keys.path().join("allowed_signers");
    std::fs::write(
        &allowed,
        format!("author@example.com namespaces=\"git\" {pubkey}"),
    )
    .unwrap();
    for (k, v) in [
        ("gpg.format", "ssh".to_owned()),
        ("user.signingkey", key.with_extension("pub").display().to_string()),
        ("commit.gpgsign", "true".to_owned()),
        ("gpg.ssh.allowedSignersFile", allowed.display().to_string()),
    ] {
        work.git(&["config", k, &v]);
    }
    assert_eq!(signed_commit_status(&work), SignatureStatus::Good);
}

#[cfg(unix)]
#[test]
fn gpg_signed_commits() {
    if !have("gpg") {
        return;
    }
    hermetic_env();
    let home = tempfile::Builder::new()
        .prefix("gh-gpg")
        .tempdir_in("/tmp")
        .unwrap();
    let gpg = |args: &[&str]| {
        run(Command::new("gpg")
            .env("GNUPGHOME", home.path())
            .args(["--batch", "--pinentry-mode", "loopback", "--passphrase", ""])
            .args(args))
    };
    std::fs::set_permissions(home.path(), std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    gpg(&[
        "--quick-gen-key",
        "Test Author <author@example.com>",
        "ed25519",
        "sign",
        "never",
    ]);
    let listing = gpg(&["--list-secret-keys", "--with-colons"]);
    let fpr = listing
        .lines()
        .find_map(|l| l.strip_prefix("fpr:").map(|r| r.trim_matches(':').to_owned()))
        .expect("fingerprint");
    // Git runs gpg with the user's environment; the wrapper points it at this keyring.
    let wrapper = home.path().join("gpg-wrapper");
    std::fs::write(
        &wrapper,
        format!("#!/bin/sh\nGNUPGHOME={} exec gpg \"$@\"\n", home.path().display()),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let mut work = TestRepo::new();
    work.commit_file("a.txt", "a\n", "init");
    for (k, v) in [
        ("gpg.program", wrapper.display().to_string()),
        ("user.signingkey", fpr),
        ("commit.gpgsign", "true".to_owned()),
    ] {
        work.git(&["config", k, &v]);
    }
    assert_eq!(signed_commit_status(&work), SignatureStatus::Good);
}
