//! Forge tasks on the scheduler: read pull requests and CI (P3, cached per repository),
//! create a pull request, check one out. Untrusted repositories are never queried.
use super::*;
use crate::forge::Forge;

impl Engine {
    /// Pull requests and CI status of `id`, from the forge of `remote_url`.
    pub fn load_forge(&self, id: ProjectId, path: &Path, remote_url: &str) {
        let Some(forge) = Forge::from_url(remote_url) else {
            return;
        };
        if !self.trusted.contains(path) {
            return;
        }
        let dir = path.to_path_buf();
        self.submit(
            Some(id),
            Priority::P3,
            Some(format!("forge:{id}")),
            format!("{} {}", forge.cli().program, short_name(path)),
            move |c| Job::Forge(id, Box::new(forge.cli().fetch(&dir, c))),
        );
    }

    pub fn forge_create(&self, id: ProjectId, path: &Path, forge: Forge, branch: String, title: String) {
        if !self.trusted.contains(path) {
            return;
        }
        let dir = path.to_path_buf();
        self.submit(
            Some(id),
            Priority::P1,
            None,
            format!("{} pr create {branch}", forge.cli().program),
            move |c| Job::ForgeAction(id, forge.cli().create(&dir, &branch, &title, c)),
        );
    }

    pub fn forge_checkout(&self, id: ProjectId, path: &Path, forge: Forge, number: u64) {
        if !self.trusted.contains(path) {
            return;
        }
        let dir = path.to_path_buf();
        self.submit(
            Some(id),
            Priority::P1,
            None,
            format!("{} pr checkout {number}", forge.cli().program),
            move |c| {
                Job::ForgeAction(
                    id,
                    forge
                        .cli()
                        .checkout(&dir, number, c)
                        .map(|_| format!("#{number}")),
                )
            },
        );
    }
}

/// The URL of the remote to ask the forge about: `origin`, else the first one.
pub fn forge_remote(info: Option<&RepoInfo>) -> Option<String> {
    let remotes = &info?.remotes;
    remotes
        .iter()
        .find(|r| r.name == "origin")
        .or_else(|| remotes.first())
        .map(|r| r.fetch_url.clone())
}
