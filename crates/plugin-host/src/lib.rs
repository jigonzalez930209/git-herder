//! `plugin-host`: Git Herder plugins (design: `docs/design/plugins.md`).
//!
//! A plugin is a folder with a `plugin.toml` ([`Manifest`]) and a program the app starts
//! when one of its contributions is first needed. They talk JSON-RPC 2.0, one message
//! per line on stdin / stdout ([`rpc`]). [`PluginHost`] applies the rules: off until the
//! user consents, never for untrusted repositories, host calls gated by permissions,
//! timeouts that suspend a plugin that keeps hanging, sanitized text.
pub mod host;
pub mod manifest;
pub mod rpc;
pub mod types;

pub use host::{HostApp, PluginHost, STRIKES, Timeouts};
pub use manifest::{
    API_VERSION, Broken, CommandSpec, Contributes, DecorationKind, EventName, Installed, Manifest,
    ManifestError, Permission, When, discover, perm_str,
};
pub use rpc::{Process, RpcError};
pub use types::{Badge, CommandResult, Context, Decoration, Message, OfferedCommand, PluginInfo, Tone};
