//! Opt-in AI assistant: drafts commit messages and pull-request titles, explains a
//! commit or a conflict, and turns a question about the history into a search the user
//! sees and can edit. Off by default; per repository consent; never for untrusted
//! repositories; files with possible secrets and `.env` files are never sent.
pub mod transport;

use git_core::diff::{FileDiff, LineKind};

use crate::engine::SearchSpec;

/// What the assistant is asked to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AiTask {
    /// A commit message for the staged changes.
    CommitMessage,
    /// A pull-request title for the commits not on the upstream.
    PrTitle,
    /// Explain a commit (its hash).
    ExplainCommit(String),
    /// Explain a merge conflict in a file (base / ours / theirs).
    ExplainConflict(String),
    /// Turn a question into a history search.
    AskHistory(String),
}

/// Characters of diff sent at most; beyond it whole files are left out and the user is
/// told which.
pub const MAX_DIFF_CHARS: usize = 60_000;

pub const SYSTEM: &str = "You help a developer with their Git repository inside a desktop Git client. \
Answer with only what is asked: no preamble, no Markdown fences.";

/// Files that must not leave the machine: anything the secret scan flags, `.env` files.
pub fn private_files(files: &[FileDiff]) -> Vec<String> {
    let mut out: Vec<String> = crate::ops::secrets::scan(files)
        .into_iter()
        .map(|f| f.path)
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The diff as text, without private files and within [`MAX_DIFF_CHARS`]; plus a note
/// for the user listing what was left out (and why).
pub fn diff_text(files: &[FileDiff]) -> (String, Option<String>) {
    let private = private_files(files);
    let mut text = String::new();
    let mut too_long = Vec::new();
    for f in files.iter().filter(|f| !private.contains(&f.path().to_owned())) {
        let mut one = format!("--- a/{0}\n+++ b/{0}\n", f.path());
        for h in &f.hunks {
            for l in &h.lines {
                let sign = match l.kind {
                    LineKind::Added => '+',
                    LineKind::Removed => '-',
                    _ => ' ',
                };
                one.push(sign);
                one.push_str(l.content.trim_end_matches('\r'));
                one.push('\n');
            }
        }
        if text.len() + one.len() > MAX_DIFF_CHARS {
            too_long.push(f.path().to_owned());
        } else {
            text.push_str(&one);
        }
    }
    let mut note = Vec::new();
    if !private.is_empty() {
        note.push(format!("not sent (possible secrets): {}", private.join(", ")));
    }
    if !too_long.is_empty() {
        note.push(format!("not sent (diff too long): {}", too_long.join(", ")));
    }
    (text, (!note.is_empty()).then(|| note.join("; ")))
}

/// Formats conflict versions after checking for `.env` / secret leaks and capping length.
pub fn conflict_text(file: &str, versions: [Option<String>; 3]) -> Result<(String, Option<String>), String> {
    let mut lines = Vec::new();
    for v in versions.iter().flatten() {
        for line in v.lines() {
            lines.push(git_core::diff::DiffLine {
                kind: LineKind::Added,
                old_no: None,
                new_no: Some(lines.len() as u32 + 1),
                content: line.to_owned(),
            });
        }
    }
    let synthetic = FileDiff {
        old_path: file.to_owned(),
        new_path: file.to_owned(),
        status: git_core::diff::FileStatus::Modified,
        binary: false,
        old_mode: None,
        new_mode: None,
        similarity: None,
        header: Vec::new(),
        hunks: vec![git_core::diff::Hunk {
            header: String::new(),
            old_start: 0,
            old_lines: 0,
            new_start: 1,
            new_lines: lines.len() as u32,
            lines,
        }],
    };
    if !crate::ops::secrets::scan(&[synthetic]).is_empty() {
        return Err(format!("not sent (possible secrets): {file}"));
    }
    let [base, ours, theirs] = versions;
    let v = |x: Option<String>| x.unwrap_or_else(|| "(absent)".into());
    let mut out = format!(
        "Base version:\n{}\n\nOur version:\n{}\n\nTheir version:\n{}",
        v(base),
        v(ours),
        v(theirs)
    );
    let mut note = None;
    if out.len() > MAX_DIFF_CHARS {
        let mut end = MAX_DIFF_CHARS;
        while !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
        note = Some("conflict truncated to fit limit".to_owned());
    }
    Ok((out, note))
}

/// The instruction for `task` with its material.
pub fn prompt(task: &AiTask, material: &str) -> (String, String) {
    let ask = match task {
        AiTask::CommitMessage => {
            "Write a commit message for these staged changes: a subject line of at most \
72 characters in the imperative mood (Conventional Commits style when it fits), a blank line, then a \
short body only if the change needs explaining."
                .to_owned()
        }
        AiTask::PrTitle => {
            "Write a pull-request title (one line, at most 72 characters) for these commits.".into()
        }
        AiTask::ExplainCommit(_) => {
            "Explain what this commit changes and why it may have been made, in a few \
short paragraphs for a teammate reviewing it."
                .into()
        }
        AiTask::ExplainConflict(path) => format!(
            "Explain this merge conflict in {path}: what each side changed and how they could be combined. \
Do not invent code that is not implied by the versions."
        ),
        AiTask::AskHistory(_) => {
            return (
                format!("{SYSTEM} Reply with a single JSON object and nothing else."),
                format!(
                    "Turn this question about a repository's history into a commit search. Reply with JSON \
{{\"text\": string, \"content\": bool, \"path\": string|null}} where text is what to look for, content is \
true to search the code changes (git log -S) rather than commit messages, and path limits to a folder or \
file.\n\nQuestion: {material}"
                ),
            );
        }
    };
    (SYSTEM.to_owned(), format!("{ask}\n\n{material}"))
}

/// The search in an answer to [`AiTask::AskHistory`] (the first JSON object in it).
pub fn parse_search(answer: &str) -> Option<SearchSpec> {
    let start = answer.find('{')?;
    let end = answer.rfind('}')?;
    let v: serde_json::Value = serde_json::from_str(answer.get(start..=end)?).ok()?;
    let text = v.get("text")?.as_str()?.trim().to_owned();
    if text.is_empty() {
        return None;
    }
    Some(SearchSpec {
        text,
        content: v
            .get("content")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        path: v
            .get("path")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use git_core::diff::{DiffLine, Hunk};

    fn file(path: &str, added: &[&str]) -> FileDiff {
        FileDiff {
            old_path: path.into(),
            new_path: path.into(),
            status: git_core::diff::FileStatus::Added,
            binary: false,
            old_mode: None,
            new_mode: None,
            similarity: None,
            header: Vec::new(),
            hunks: vec![Hunk {
                header: String::new(),
                old_start: 0,
                old_lines: 0,
                new_start: 1,
                new_lines: added.len() as u32,
                lines: added
                    .iter()
                    .enumerate()
                    .map(|(i, l)| DiffLine {
                        kind: LineKind::Added,
                        content: (*l).into(),
                        old_no: None,
                        new_no: Some(i as u32 + 1),
                    })
                    .collect(),
            }],
        }
    }

    #[test]
    fn secrets_and_env_files_are_never_sent() {
        let files = vec![
            file("src/a.rs", &["fn a() {}"]),
            file(".env", &["DB=postgres://x"]),
            file(
                "conf.yml",
                &[concat!("token: gh", "p_abcdefghijklmnopqrstuvwxyz0123456789")],
            ),
        ];
        let (text, note) = diff_text(&files);
        assert!(text.contains("+fn a() {}"));
        assert!(!text.contains("postgres") && !text.contains("abcdefghij"));
        let note = note.unwrap();
        assert!(note.contains(".env") && note.contains("conf.yml"));
    }

    #[test]
    fn long_diffs_leave_whole_files_out_and_say_so() {
        let big = "x".repeat(MAX_DIFF_CHARS);
        let files = vec![file("small.rs", &["ok"]), file("huge.txt", &[&big])];
        let (text, note) = diff_text(&files);
        assert!(text.contains("small.rs") && !text.contains("huge.txt"));
        assert!(note.unwrap().contains("too long): huge.txt"));
    }

    #[test]
    fn search_from_an_answer() {
        let s = parse_search("Sure:\n{\"text\": \"retry_delay\", \"content\": true, \"path\": \"src/net\"}")
            .unwrap();
        assert_eq!(
            (s.text.as_str(), s.content, s.path.as_deref()),
            ("retry_delay", true, Some("src/net"))
        );
        assert!(parse_search("no json").is_none());
        assert!(parse_search("{\"text\": \"\"}").is_none());
    }

    #[test]
    fn conflict_text_blocks_env_and_secrets() {
        let err = conflict_text(".env", [None, Some("DB=secret".into()), None]).unwrap_err();
        assert!(err.contains(".env"));
        let tok = concat!("gh", "p_abcdefghijklmnopqrstuvwxyz0123456789");
        let err2 = conflict_text("cfg.yml", [None, Some(tok.into()), None]).unwrap_err();
        assert!(err2.contains("cfg.yml"));
        let (ok, _) = conflict_text("src/main.rs", [Some("fn a() {}".into()), None, None]).unwrap();
        assert!(ok.contains("fn a() {}"));
    }
}
