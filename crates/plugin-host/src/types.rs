//! Data exchanged with plugins. Everything a plugin sends is sanitized before the app
//! draws it: plain text, no control characters, bounded length.
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What a command receives: only what its `when` implies.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Context {
    pub repo: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    #[default]
    Info,
    Ok,
    Warn,
    Error,
}

/// A badge on a graph row (`commit-badge`) or a line in the Commit view (`commit-line`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Badge {
    pub text: String,
    #[serde(default)]
    pub tooltip: String,
    #[serde(default)]
    pub tone: Tone,
    #[serde(default)]
    pub url: Option<String>,
}

pub const BADGE_MAX: usize = 24;
pub const LINE_MAX: usize = 200;
pub const MESSAGE_MAX: usize = 20_000;

/// Plain text: control characters (but newlines when `multiline`) removed, at most `max`
/// characters (an ellipsis marks the cut).
pub fn clean(s: &str, max: usize, multiline: bool) -> String {
    let t: String = s
        .chars()
        .filter(|c| !c.is_control() || (multiline && (*c == '\n' || *c == '\t')))
        // Bidirectional overrides could make text read differently from what it is.
        .filter(|c| !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .collect();
    let t = if multiline { t } else { t.trim().to_owned() };
    if t.chars().count() > max {
        let mut s: String = t.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    } else {
        t
    }
}

/// Only `http(s)` links are kept.
pub fn clean_url(u: Option<String>) -> Option<String> {
    u.map(|u| u.trim().to_owned()).filter(|u| {
        (u.starts_with("https://") || u.starts_with("http://"))
            && u.len() <= 2048
            && !u.contains(char::is_whitespace)
            && !u.chars().any(char::is_control)
    })
}

impl Badge {
    pub fn sanitized(self, max: usize) -> Option<Self> {
        let text = clean(&self.text, max, false);
        (!text.is_empty()).then(|| Self {
            text,
            tooltip: clean(&self.tooltip, LINE_MAX, false),
            tone: self.tone,
            url: clean_url(self.url),
        })
    }
}

/// A command's answer to the user: a toast, or a read-only text window when `long`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub text: String,
    #[serde(default)]
    pub long: bool,
}

/// The result of `command/run`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandResult {
    #[serde(default)]
    pub result: Option<Message>,
    /// Git operations the plugin proposes; the app confirms and runs them itself.
    #[serde(default)]
    pub ops: Vec<Value>,
}

impl CommandResult {
    pub fn sanitized(mut self) -> Self {
        self.result = self.result.map(|m| Message {
            text: clean(&m.text, MESSAGE_MAX, true),
            long: m.long,
        });
        self.ops.truncate(10);
        self
    }
}

/// A command offered by an enabled plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferedCommand {
    pub plugin: String,
    pub plugin_name: String,
    pub id: String,
    pub title: String,
    pub when: crate::When,
}

/// A decoration with the plugin it came from (always shown next to its name).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoration {
    pub plugin_name: String,
    pub badge: Badge,
}

/// State of one plugin for *Settings → Plugins*.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub dir: PathBuf,
    pub command: Vec<String>,
    pub permissions: Vec<crate::Permission>,
    pub enabled: bool,
    /// Enabled before, but its command or permissions changed since the user confirmed.
    pub needs_reconsent: bool,
    pub running: bool,
    /// Turned off for this session after repeated timeouts.
    pub suspended: bool,
    pub last_error: Option<String>,
}
