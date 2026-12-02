//! Pull / merge requests and CI status through the forge's own command-line tool — `gh`
//! (GitHub), `glab` (GitLab) or `tea` (Gitea / Forgejo) — with the user's existing login:
//! Git Herder stores no token. The forge is picked from the remote's host; parsers are
//! pure and tested against recorded CLI output (no network in tests).
mod cli;
pub use cli::{Forge, ForgeCli};

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CiState {
    Failure,
    Running,
    Success,
}

impl CiState {
    pub fn symbol(self) -> &'static str {
        match self {
            CiState::Success => "✔",
            CiState::Failure => "✖",
            CiState::Running => "…",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrState {
    Open,
    Draft,
    Merged,
    Closed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    /// Source branch.
    pub branch: String,
    pub state: PrState,
    pub url: String,
    pub checks: Option<CiState>,
    /// "APPROVED", "CHANGES_REQUESTED", "REVIEW_REQUIRED"… when the forge reports it.
    pub review: Option<String>,
}

/// Latest CI run of a branch / commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CiRun {
    pub branch: String,
    pub sha: String,
    pub state: CiState,
}

/// What the forge knows about a repository.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForgeData {
    pub forge: Option<Forge>,
    pub prs: Vec<PullRequest>,
    pub runs: Vec<CiRun>,
    /// Why nothing could be read (CLI missing, not logged in…).
    pub error: Option<String>,
}

impl ForgeData {
    pub fn pr_for(&self, branch: &str) -> Option<&PullRequest> {
        self.prs.iter().find(|p| p.branch == branch)
    }
    /// CI of a branch: its PR's checks, else its latest run.
    pub fn ci_for_branch(&self, branch: &str) -> Option<CiState> {
        self.pr_for(branch)
            .and_then(|p| p.checks)
            .or_else(|| self.runs.iter().find(|r| r.branch == branch).map(|r| r.state))
    }
    pub fn ci_for_commit(&self, sha: &str) -> Option<CiState> {
        self.runs.iter().find(|r| r.sha == sha).map(|r| r.state)
    }
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_owned()
}

/// Worst state wins: any failure → failure, else anything running → running.
fn combine(states: impl Iterator<Item = CiState>) -> Option<CiState> {
    states.min()
}

fn ci_word(w: &str) -> Option<CiState> {
    match w.to_ascii_lowercase().as_str() {
        "success" | "passed" | "neutral" | "skipped" => Some(CiState::Success),
        "failure" | "failed" | "error" | "cancelled" | "canceled" | "timed_out" | "action_required" => {
            Some(CiState::Failure)
        }
        "pending" | "running" | "queued" | "in_progress" | "waiting" | "created" | "requested" => {
            Some(CiState::Running)
        }
        _ => None,
    }
}

/// `gh pr list --json number,title,headRefName,state,isDraft,url,reviewDecision,statusCheckRollup`
pub fn parse_gh_prs(json: &str) -> Result<Vec<PullRequest>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    Ok(v.as_array()
        .ok_or("expected a list")?
        .iter()
        .map(|p| {
            let checks = combine(
                p.get("statusCheckRollup")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|c| {
                        // Check runs: status + conclusion; status contexts: state.
                        let concl = s(c, "conclusion");
                        let status = s(c, "status");
                        if !concl.is_empty() {
                            ci_word(&concl)
                        } else if !status.is_empty() && status != "COMPLETED" {
                            Some(CiState::Running)
                        } else {
                            ci_word(&s(c, "state"))
                        }
                    }),
            );
            let state = match (s(p, "state").as_str(), p.get("isDraft").and_then(Value::as_bool)) {
                ("MERGED", _) => PrState::Merged,
                ("CLOSED", _) => PrState::Closed,
                (_, Some(true)) => PrState::Draft,
                _ => PrState::Open,
            };
            let review = Some(s(p, "reviewDecision")).filter(|r| !r.is_empty());
            PullRequest {
                number: p.get("number").and_then(Value::as_u64).unwrap_or(0),
                title: s(p, "title"),
                branch: s(p, "headRefName"),
                state,
                url: s(p, "url"),
                checks,
                review,
            }
        })
        .collect())
}

/// `gh run list --json headBranch,headSha,status,conclusion` (newest first).
pub fn parse_gh_runs(json: &str) -> Result<Vec<CiRun>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let mut out: Vec<CiRun> = Vec::new();
    for r in v.as_array().ok_or("expected a list")? {
        let state = if s(r, "status") != "completed" {
            Some(CiState::Running)
        } else {
            ci_word(&s(r, "conclusion"))
        };
        let (branch, sha) = (s(r, "headBranch"), s(r, "headSha"));
        // Newest first: keep the first run of each commit.
        if let Some(state) = state
            && !out.iter().any(|x| x.sha == sha)
        {
            out.push(CiRun { branch, sha, state });
        }
    }
    Ok(out)
}

/// `glab mr list -F json`
pub fn parse_glab_mrs(json: &str) -> Result<Vec<PullRequest>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    Ok(v.as_array()
        .ok_or("expected a list")?
        .iter()
        .map(|m| {
            let draft = m.get("draft").and_then(Value::as_bool).unwrap_or(false);
            let state = match s(m, "state").as_str() {
                "merged" => PrState::Merged,
                "closed" => PrState::Closed,
                _ if draft => PrState::Draft,
                _ => PrState::Open,
            };
            let checks = m
                .get("head_pipeline")
                .and_then(|p| p.get("status"))
                .and_then(Value::as_str)
                .and_then(ci_word);
            PullRequest {
                number: m.get("iid").and_then(Value::as_u64).unwrap_or(0),
                title: s(m, "title"),
                branch: s(m, "source_branch"),
                state,
                url: s(m, "web_url"),
                checks,
                review: None,
            }
        })
        .collect())
}

/// `glab ci list -F json`
pub fn parse_glab_pipelines(json: &str) -> Result<Vec<CiRun>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let mut out: Vec<CiRun> = Vec::new();
    for p in v.as_array().ok_or("expected a list")? {
        if let Some(state) = ci_word(&s(p, "status")) {
            let sha = s(p, "sha");
            if !out.iter().any(|x| x.sha == sha) {
                out.push(CiRun {
                    branch: s(p, "ref"),
                    sha,
                    state,
                });
            }
        }
    }
    Ok(out)
}

/// `tea pulls list --output json --fields index,title,head,state,url`
pub fn parse_tea_prs(json: &str) -> Result<Vec<PullRequest>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    Ok(v.as_array()
        .ok_or("expected a list")?
        .iter()
        .map(|p| {
            let number = p
                .get("index")
                .and_then(|i| i.as_u64().or_else(|| i.as_str()?.parse().ok()))
                .unwrap_or(0);
            PullRequest {
                number,
                title: s(p, "title"),
                branch: s(p, "head"),
                state: match s(p, "state").as_str() {
                    "merged" => PrState::Merged,
                    "closed" => PrState::Closed,
                    _ => PrState::Open,
                },
                url: s(p, "url"),
                checks: None,
                review: None,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GH_PRS: &str = r#"[
      {"number":12,"title":"Retry with backoff","headRefName":"feat/retry","state":"OPEN","isDraft":false,
       "url":"https://github.com/o/r/pull/12","reviewDecision":"APPROVED",
       "statusCheckRollup":[{"__typename":"CheckRun","status":"COMPLETED","conclusion":"SUCCESS"},
                            {"__typename":"StatusContext","state":"SUCCESS"}]},
      {"number":13,"title":"WIP parser","headRefName":"wip/parser","state":"OPEN","isDraft":true,
       "url":"u","reviewDecision":"","statusCheckRollup":[{"status":"IN_PROGRESS","conclusion":""},
                                                          {"status":"COMPLETED","conclusion":"FAILURE"}]},
      {"number":9,"title":"Old","headRefName":"old","state":"MERGED","isDraft":false,"url":"u","statusCheckRollup":[]}
    ]"#;

    #[test]
    fn gh_pull_requests() {
        let p = parse_gh_prs(GH_PRS).unwrap();
        assert_eq!(p.len(), 3);
        assert_eq!((p[0].number, p[0].branch.as_str()), (12, "feat/retry"));
        assert_eq!(p[0].checks, Some(CiState::Success));
        assert_eq!(p[0].review.as_deref(), Some("APPROVED"));
        assert_eq!(p[1].state, PrState::Draft);
        assert_eq!(
            p[1].checks,
            Some(CiState::Failure),
            "a failure beats a running check"
        );
        assert_eq!(p[2].state, PrState::Merged);
        assert_eq!(p[2].checks, None);
        assert!(parse_gh_prs("not json").is_err());
    }

    #[test]
    fn gh_runs_keep_the_newest_per_commit() {
        let j = r#"[{"headBranch":"main","headSha":"aaa","status":"in_progress","conclusion":""},
                    {"headBranch":"main","headSha":"aaa","status":"completed","conclusion":"failure"},
                    {"headBranch":"feat","headSha":"bbb","status":"completed","conclusion":"success"}]"#;
        let r = parse_gh_runs(j).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].state, CiState::Running);
        let d = ForgeData {
            runs: r,
            ..Default::default()
        };
        assert_eq!(d.ci_for_branch("feat"), Some(CiState::Success));
        assert_eq!(d.ci_for_commit("aaa"), Some(CiState::Running));
    }

    #[test]
    fn glab_merge_requests_and_pipelines() {
        let mrs = r#"[{"iid":4,"title":"Fix login","source_branch":"fix/login","state":"opened","draft":false,
                       "web_url":"https://gitlab.com/o/r/-/merge_requests/4","head_pipeline":{"status":"failed"}}]"#;
        let m = parse_glab_mrs(mrs).unwrap();
        assert_eq!(
            (m[0].number, m[0].state, m[0].checks),
            (4, PrState::Open, Some(CiState::Failure))
        );
        let pipes =
            r#"[{"ref":"main","sha":"c1","status":"running"},{"ref":"main","sha":"c0","status":"success"}]"#;
        let p = parse_glab_pipelines(pipes).unwrap();
        assert_eq!(p[0].state, CiState::Running);
        assert_eq!(p[1].state, CiState::Success);
    }

    #[test]
    fn tea_pull_requests() {
        let j = r#"[{"index":"7","title":"Docs","head":"docs","state":"open","url":"https://codeberg.org/o/r/pulls/7"}]"#;
        let p = parse_tea_prs(j).unwrap();
        assert_eq!(
            (p[0].number, p[0].branch.as_str(), p[0].state),
            (7, "docs", PrState::Open)
        );
    }
}
