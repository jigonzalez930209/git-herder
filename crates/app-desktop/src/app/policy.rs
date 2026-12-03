//! Per-repository rules for protected branches: no force push, signed commits only,
//! Conventional Commits only. Checked when an operation is requested.
use super::*;

impl App {
    /// Why `op` is refused on this repository's protected branch, if it is.
    pub(crate) fn policy_refusal(&self, id: ProjectId, op: &GitOp) -> Option<String> {
        // Read-only mode: every change needs system Git.
        if self.engine.git.is_none() {
            return Some(t("error.needs_git").to_owned());
        }
        let p = &self.store.project(id)?.overrides.policy;
        let v = self.views.get(&id)?;
        let current = v.status.as_ref().and_then(|s| s.branch.clone());
        let protected = |b: &Option<String>| {
            b.as_deref()
                .is_some_and(|b| self.store.data.settings.is_protected(b))
        };
        match op {
            GitOp::Push {
                force_with_lease: true,
                branch,
                ..
            } if p.no_force_push && protected(&branch.clone().or_else(|| current.clone())) => {
                Some(t("policy.no_force_push").to_owned())
            }
            GitOp::Commit { message, .. } if protected(&current) => {
                if p.require_conventional
                    && let Some(e) = crate::ops::lint_conventional(message.lines().next().unwrap_or(""))
                {
                    return Some(tf("policy.conventional", &[&e]));
                }
                let signing = v.info.as_ref().is_some_and(|i| i.signing.enabled);
                (p.require_signed && !signing).then(|| t("policy.signed").to_owned())
            }
            _ => None,
        }
    }
}
