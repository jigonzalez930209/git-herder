//! Schema migrations, applied to raw JSON before deserialization.
//!
//! * v1: `{ "version": 1, "repos": ["/path", ...] }`
//! * v2: `{ "schema_version": 2, "projects": [{ id, path, name, color }] }`
//! * v3: + groups, favorites, order, settings, session (current)
use serde_json::{Value, json};

use crate::{PROJECT_PALETTE, StoreError};

pub const CURRENT_VERSION: u32 = 3;

/// Migrate a document to [`CURRENT_VERSION`]. Returns the migrated value and the
/// version it started at.
pub fn migrate(mut v: Value) -> Result<(Value, u32), StoreError> {
    let from_u64 = v
        .get("schema_version")
        .or_else(|| v.get("version"))
        .and_then(Value::as_u64)
        .unwrap_or(1);
    if from_u64 == 0 {
        return Err(StoreError::Json(
            serde_json::from_str::<()>("x").expect_err("invalid"),
        ));
    }
    if from_u64 > u64::from(CURRENT_VERSION) {
        return Err(StoreError::TooNew(u32::try_from(from_u64).unwrap_or(u32::MAX)));
    }
    let from = from_u64 as u32;
    if !v.is_object() {
        return Err(StoreError::Json(
            serde_json::from_str::<()>("x").expect_err("invalid"),
        ));
    }
    let mut version = from;
    if version == 1 {
        let repos = v
            .get("repos")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let projects: Vec<Value> = repos
            .iter()
            .filter_map(Value::as_str)
            .enumerate()
            .map(|(i, p)| {
                let name = std::path::Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_owned());
                json!({ "id": i + 1, "path": p, "name": name, "color": PROJECT_PALETTE[i % PROJECT_PALETTE.len()] })
            })
            .collect();
        v = json!({ "schema_version": 2, "projects": projects });
        version = 2;
    }
    if version == 2 {
        let obj = v.as_object_mut().expect("object");
        if let Some(projects) = obj.get_mut("projects").and_then(Value::as_array_mut) {
            for (i, p) in projects.iter_mut().enumerate() {
                if let Some(o) = p.as_object_mut() {
                    o.entry("group").or_insert(Value::Null);
                    o.entry("favorite").or_insert(json!(false));
                    o.entry("order").or_insert(json!(i));
                }
            }
        }
        obj.entry("groups").or_insert(json!([]));
        obj.insert("schema_version".into(), json!(3));
        version = 3;
    }
    debug_assert_eq!(version, CURRENT_VERSION);
    Ok((v, from))
}
