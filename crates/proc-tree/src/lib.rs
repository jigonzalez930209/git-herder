//! A child process that is stopped together with everything it started.
//!
//! Git is rarely one process: a clone runs `git-remote-https` or `ssh`, and Git for
//! Windows starts the real `git.exe` from a small launcher. Killing only the first one
//! leaves the rest working, with our pipes open, so whoever reads them waits for them.
use std::ops::{Deref, DerefMut};
use std::process::{Child, Command};

/// A running child. Dropping it stops nothing, like [`Child`].
pub struct Tree {
    child: Child,
    #[cfg(windows)]
    job: Option<job::Job>,
}

impl Tree {
    /// Starts `cmd` in its own process group (Unix) or job without a console (Windows).
    pub fn spawn(cmd: &mut Command) -> std::io::Result<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let child = cmd.spawn()?;
        Ok(Self {
            #[cfg(windows)]
            job: job::Job::with(&child),
            child,
        })
    }

    /// Kills the child and its descendants, and waits for the child.
    pub fn kill_all(&mut self) {
        // A system call, not the `kill` program: starting a process takes long exactly
        // when the machine is busy, and cancelling has to be immediate. A pid of 0 or 1
        // would name our own group or every process: never signal those.
        #[cfg(unix)]
        if self.child.id() > 1
            && let Some(pid) = i32::try_from(self.child.id())
                .ok()
                .and_then(rustix::process::Pid::from_raw)
        {
            let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
        }
        #[cfg(windows)]
        if let Some(job) = &self.job {
            job.terminate();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Deref for Tree {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.child
    }
}

impl DerefMut for Tree {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.child
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod job {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::process::Child;

    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, TerminateJobObject,
    };

    /// Not "kill on close": what a finished command leaves running on purpose (the
    /// credential cache, background maintenance) must survive it.
    pub(super) struct Job(OwnedHandle);

    impl Job {
        /// The processes `child` starts from now on belong to the job too. `None` when
        /// Windows refuses: then only the child itself can be stopped.
        pub(super) fn with(child: &Child) -> Option<Self> {
            // SAFETY: both pointers may be null (default security, no name).
            let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if raw.is_null() {
                return None;
            }
            // SAFETY: a valid handle just created, owned by nobody else.
            let job = Self(unsafe { OwnedHandle::from_raw_handle(raw) });
            // SAFETY: both handles are open for the duration of the call.
            let ok = unsafe { AssignProcessToJobObject(job.0.as_raw_handle(), child.as_raw_handle()) };
            (ok != 0).then_some(job)
        }

        pub(super) fn terminate(&self) {
            // SAFETY: the handle is open while `self` lives.
            unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) };
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    use super::Tree;

    /// A process that starts another one, which holds our pipe for a minute.
    fn parent() -> Command {
        #[cfg(unix)]
        {
            let mut c = Command::new("sh");
            c.args(["-c", "sleep 60 & echo started; wait"]);
            c
        }
        #[cfg(windows)]
        {
            let mut c = Command::new("cmd");
            c.args(["/C", "ping -n 60 127.0.0.1"]);
            c
        }
    }

    #[test]
    fn kills_the_children_too() {
        let mut tree = Tree::spawn(parent().stdin(Stdio::null()).stdout(Stdio::piped())).unwrap();
        let mut out = BufReader::new(tree.stdout.take().unwrap());
        // Something other than an empty line: on Windows it comes from the grandchild.
        let mut line = String::new();
        while line.trim().is_empty() {
            line.clear();
            assert!(out.read_line(&mut line).unwrap() > 0, "ended too early");
        }
        let t0 = Instant::now();
        tree.kill_all();
        // The pipe closes only when the grandchild that inherited it is gone too.
        out.read_to_end(&mut Vec::new()).unwrap();
        assert!(t0.elapsed() < Duration::from_secs(20), "{:?}", t0.elapsed());
    }
}
