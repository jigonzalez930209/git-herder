//! The workspace as one versioned system: dependencies between repositories, snapshots
//! of every repository's state (restore, diff, the workspace at a past date), change
//! sets spanning several repositories and release trains in dependency order.
pub mod deps;
pub mod snapshot;
