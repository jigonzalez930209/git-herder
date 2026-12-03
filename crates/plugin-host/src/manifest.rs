//! `plugin.toml`: what a plugin is, what it may do and what it contributes.
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Protocol versions this build speaks.
pub const API_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Permission {
    /// `repo/log`, `repo/show`, `repo/status`, `repo/refs`.
    ReadRepo,
    /// `ops/request`: propose a Git operation the user confirms.
    WriteRepo,
    /// `ui/notify`.
    Notify,
    /// `ui/open-url`.
    OpenUrl,
}

/// Where a command shows up and which context it receives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum When {
    Palette,
    Commit,
    Branch,
    File,
    Repo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DecorationKind {
    CommitBadge,
    CommitLine,
    StatusItem,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EventName {
    AfterCommit,
    AfterFetch,
    AfterCheckout,
    AfterPush,
    AfterPull,
    AfterMerge,
}

impl EventName {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AfterCommit => "after-commit",
            Self::AfterFetch => "after-fetch",
            Self::AfterCheckout => "after-checkout",
            Self::AfterPush => "after-push",
            Self::AfterPull => "after-pull",
            Self::AfterMerge => "after-merge",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandSpec {
    pub id: String,
    pub title: String,
    #[serde(default = "palette")]
    pub when: When,
}

fn palette() -> When {
    When::Palette
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecorationSpec {
    pub kind: DecorationKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventSpec {
    pub on: Vec<EventName>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contributes {
    #[serde(default)]
    pub commands: Vec<CommandSpec>,
    #[serde(default)]
    pub decorations: Vec<DecorationSpec>,
    #[serde(default)]
    pub events: Vec<EventSpec>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api: u32,
    /// Program and arguments, run in the plugin folder.
    pub command: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<Permission>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub contributes: Contributes,
}

#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum ManifestError {
    #[error("cannot read plugin.toml: {0}")]
    Read(String),
    #[error("plugin.toml: {0}")]
    Parse(String),
    #[error("{0}")]
    Invalid(String),
}

fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !s.starts_with('-')
}

fn has_unsafe_chars(s: &str) -> bool {
    s.chars().any(|c| {
        c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    })
}

fn check_field(label: &str, value: &str, max: usize) -> Result<(), ManifestError> {
    if value.chars().count() > max {
        return Err(ManifestError::Invalid(format!("{label} is too long (max {max})")));
    }
    if has_unsafe_chars(value) {
        return Err(ManifestError::Invalid(format!(
            "{label} contains control or bidirectional characters"
        )));
    }
    Ok(())
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let m: Manifest = toml::from_str(text).map_err(|e| ManifestError::Parse(e.message().to_owned()))?;
        m.validate()?;
        Ok(m)
    }

    fn validate(&self) -> Result<(), ManifestError> {
        let bad = |s: String| Err(ManifestError::Invalid(s));
        if !valid_id(&self.id) {
            return bad(format!(
                "id \"{}\" must be lowercase letters, digits and '-'",
                self.id
            ));
        }
        if self.name.trim().is_empty() {
            return bad("name is empty".into());
        }
        check_field("name", &self.name, 120)?;
        check_field("version", &self.version, 64)?;
        check_field("description", &self.description, 500)?;
        if self.api != API_VERSION {
            return bad(format!(
                "api {} is not supported (this build speaks {API_VERSION})",
                self.api
            ));
        }
        if self.command.first().is_none_or(|c| c.trim().is_empty()) {
            return bad("command is empty".into());
        }
        for arg in &self.command {
            check_field("command", arg, 512)?;
        }
        let mut seen = std::collections::HashSet::new();
        for c in &self.contributes.commands {
            if !valid_id(&c.id) {
                return bad(format!(
                    "command id \"{}\" must be lowercase letters, digits and '-'",
                    c.id
                ));
            }
            if !seen.insert(&c.id) {
                return bad(format!("command \"{}\" is declared twice", c.id));
            }
            if c.title.trim().is_empty() {
                return bad(format!("command \"{}\" has no title", c.id));
            }
            check_field("command title", &c.title, 120)?;
        }
        Ok(())
    }

    /// What the user consented to: the command line and the permissions. When either
    /// changes the plugin is turned off until the user confirms it again.
    pub fn consent_key(&self) -> String {
        let mut perms: Vec<&str> = self.permissions.iter().map(|p| perm_str(*p)).collect();
        perms.sort_unstable();
        format!("{}\u{1f}{}", self.command.join("\u{1e}"), perms.join(","))
    }

    pub fn has(&self, p: Permission) -> bool {
        self.permissions.contains(&p)
    }

    pub fn subscribes(&self, e: EventName) -> bool {
        self.contributes.events.iter().any(|s| s.on.contains(&e))
    }

    pub fn decorates(&self, k: DecorationKind) -> bool {
        self.contributes.decorations.iter().any(|d| d.kind == k)
    }
}

pub fn perm_str(p: Permission) -> &'static str {
    match p {
        Permission::ReadRepo => "read-repo",
        Permission::WriteRepo => "write-repo",
        Permission::Notify => "notify",
        Permission::OpenUrl => "open-url",
    }
}

/// A plugin found on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub dir: PathBuf,
    pub manifest: Manifest,
}

/// A folder whose manifest could not be used (listed with its error, never fatal).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Broken {
    pub dir: PathBuf,
    pub error: ManifestError,
}

/// Every `<dir>/<folder>/plugin.toml`, sorted by folder name. Duplicate ids: the first
/// folder wins, the others are reported broken.
pub fn discover(dir: &Path) -> (Vec<Installed>, Vec<Broken>) {
    let mut ok: Vec<Installed> = Vec::new();
    let mut broken = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return (ok, broken);
    };
    let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    for d in dirs {
        let file = d.join("plugin.toml");
        let res = std::fs::read_to_string(&file)
            .map_err(|e| ManifestError::Read(e.to_string()))
            .and_then(|t| Manifest::parse(&t));
        match res {
            Ok(m) if ok.iter().any(|i| i.manifest.id == m.id) => broken.push(Broken {
                dir: d,
                error: ManifestError::Invalid(format!("id \"{}\" is already used by another plugin", m.id)),
            }),
            Ok(manifest) => ok.push(Installed { dir: d, manifest }),
            Err(error) => broken.push(Broken { dir: d, error }),
        }
    }
    (ok, broken)
}
