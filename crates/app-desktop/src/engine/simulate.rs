//! Simulating a risky operation in a sandbox (see `ops::sandbox`), on the worker.
use super::*;

impl Engine {
    pub fn simulate(&self, id: ProjectId, path: &Path, op: GitOp, upstream: Option<String>) {
        let (Some(git), Some(repo)) = (self.git.clone(), self.repo(path)) else {
            return;
        };
        self.submit(
            Some(id),
            Priority::P0,
            Some(format!("simulate:{id}")),
            format!("preview {}", op.label()),
            move |c| {
                let r = crate::ops::sandbox::simulate(&git, &repo, &op, upstream.as_deref(), c);
                Job::Simulation(id, Box::new(op), r)
            },
        );
    }
}
