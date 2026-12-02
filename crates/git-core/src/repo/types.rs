//! Option and result types of repository operations.

/// Options for [`super::Repo::commit`].
#[derive(Clone, Debug, Default)]
pub struct CommitOptions {
    pub amend: bool,
    pub allow_empty: bool,
    pub no_verify: bool,
    pub signoff: bool,
}

#[derive(Clone, Debug, Default)]
pub struct PushOptions {
    pub remote: Option<String>,
    pub branch: Option<String>,
    pub set_upstream: bool,
    pub force_with_lease: bool,
    pub expected_remote_oid: Option<String>,
    pub tags: bool,
}

#[derive(Clone, Debug)]
pub struct CloneOptions {
    pub depth: Option<u32>,
    pub blobless: bool,
    pub recurse_submodules: bool,
    pub background: bool,
}

impl Default for CloneOptions {
    fn default() -> Self {
        Self {
            depth: None,
            blobless: false,
            recurse_submodules: false,
            background: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SequencerAction {
    Continue,
    Skip,
    Abort,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SignatureStatus {
    None,
    Good,
    Bad,
    UnknownValidity,
    Expired,
    ExpiredKey,
    Revoked,
    CannotCheck,
}

impl SignatureStatus {
    pub(crate) fn from_code(c: &str) -> Self {
        match c {
            "G" => Self::Good,
            "B" => Self::Bad,
            "U" => Self::UnknownValidity,
            "X" => Self::Expired,
            "Y" => Self::ExpiredKey,
            "R" => Self::Revoked,
            "E" => Self::CannotCheck,
            _ => Self::None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Not signed",
            Self::Good => "Good signature",
            Self::Bad => "BAD signature",
            Self::UnknownValidity => "Signed (unknown validity)",
            Self::Expired => "Signature expired",
            Self::ExpiredKey => "Signed by expired key",
            Self::Revoked => "Signed by revoked key",
            Self::CannotCheck => "Signature cannot be checked",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CommitDetails {
    pub oid: String,
    pub parents: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    pub author_time: i64,
    pub committer_name: String,
    pub committer_email: String,
    pub committer_time: i64,
    pub signature: SignatureStatus,
    pub signer: Option<String>,
    pub message: String,
    pub contained_in: Vec<String>,
    /// The commit's note (`refs/notes/commits`), if any.
    #[serde(default)]
    pub note: Option<String>,
}
