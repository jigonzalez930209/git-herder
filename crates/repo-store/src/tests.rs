use super::*;

fn repo_dir(parent: &Path, name: &str) -> PathBuf {
    let p = parent.join(name);
    std::fs::create_dir_all(p.join(".git")).unwrap();
    p
}

#[test]
fn add_remove_reorder_and_persist() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("cfg/workspace.json");
    let (mut s, outcome) = Store::open(&file).unwrap();
    assert_eq!(outcome, LoadOutcome::Fresh);
    let a = s.add_project(&repo_dir(dir.path(), "alpha")).unwrap();
    let b = s.add_project(&repo_dir(dir.path(), "beta")).unwrap();
    let c = s.add_project(&repo_dir(dir.path(), "gamma")).unwrap();
    assert_ne!(
        s.project(a).unwrap().color,
        s.project(b).unwrap().color,
        "automatic distinct colors"
    );
    // duplicates (also through a different spelling of the path) and invalid paths
    let alias = dir.path().join("alpha/../alpha");
    assert!(matches!(s.add_project(&alias), Err(StoreError::Duplicate(_))));
    assert!(matches!(
        s.add_project(&dir.path().join("nope")),
        Err(StoreError::NotFound(_))
    ));
    std::fs::create_dir_all(dir.path().join("plain")).unwrap();
    assert!(matches!(
        s.add_project(&dir.path().join("plain")),
        Err(StoreError::NotARepository(_))
    ));
    s.reorder(c, 0).unwrap();
    assert_eq!(s.data.sorted_ids(), vec![c, a, b]);
    s.set_color(b, [1, 2, 3]).unwrap();
    s.data.session.open_tabs = vec![a, b];
    s.data.session.active_tab = Some(b);
    s.remove_project(b).unwrap();
    assert_eq!(s.data.session.active_tab, Some(a));
    s.save().unwrap();
    let (s2, outcome) = Store::open(&file).unwrap();
    assert_eq!(outcome, LoadOutcome::Loaded);
    assert_eq!(s2.data.sorted_ids(), vec![c, a]);
    assert_eq!(s2.data, s.data);
}

#[test]
fn groups_and_favorites() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Store::in_memory();
    let a = s.add_project(&repo_dir(dir.path(), "a")).unwrap();
    let work = s.create_group("Work");
    let personal = s.create_group("Personal");
    s.move_to_group(a, Some(work)).unwrap();
    s.rename_group(work, " Clients ").unwrap();
    assert_eq!(s.data.groups[0].name, "Clients");
    assert!(s.move_to_group(a, Some(999)).is_err());
    assert!(s.toggle_favorite(a).unwrap());
    s.delete_group(work).unwrap();
    assert_eq!(
        s.project(a).unwrap().group,
        None,
        "projects survive group deletion"
    );
    assert_eq!(s.data.groups.len(), 1);
    assert_eq!(s.data.groups[0].id, personal);
}

#[test]
fn migrations_from_every_version() {
    let v1 = serde_json::json!({ "version": 1, "repos": ["/x/api", "/x/web"] });
    let (v, from) = migrate(v1).unwrap();
    assert_eq!(from, 1);
    let d: StoreData = serde_json::from_value(v).unwrap();
    assert_eq!(d.projects.len(), 2);
    assert_eq!(d.projects[1].name, "web");
    assert_eq!(d.projects[1].order, 1);
    assert_ne!(d.projects[0].color, d.projects[1].color);

    let v2 = serde_json::json!({ "schema_version": 2, "projects": [{ "id": 4, "path": "/r", "name": "r", "color": [1,2,3] }] });
    let (v, from) = migrate(v2).unwrap();
    assert_eq!(from, 2);
    let d: StoreData = serde_json::from_value(v).unwrap();
    assert_eq!(d.projects[0].id, 4);
    assert!(d.groups.is_empty());
    assert_eq!(d.settings, Settings::default());

    assert!(matches!(
        migrate(serde_json::json!({ "schema_version": 99 })),
        Err(StoreError::TooNew(99))
    ));
}

#[test]
fn migrated_file_is_rewritten_and_corruption_recovers_from_backup() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("workspace.json");
    std::fs::write(&file, r#"{"version":1,"repos":["/a/one"]}"#).unwrap();
    let (mut s, outcome) = Store::open(&file).unwrap();
    assert_eq!(outcome, LoadOutcome::Migrated { from: 1 });
    s.data.settings.language = "es".into();
    s.save().unwrap();
    s.save().unwrap(); // creates the backup of a good file
    std::fs::write(&file, "{ broken").unwrap();
    let (s, outcome) = Store::open(&file).unwrap();
    assert!(
        matches!(
            outcome,
            LoadOutcome::Recovered {
                from_backup: true,
                ..
            }
        ),
        "{outcome:?}"
    );
    assert_eq!(s.data.settings.language, "es");
    assert_eq!(s.data.projects.len(), 1);
}

#[test]
fn missing_detection_and_relocation() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Store::in_memory();
    let p = repo_dir(dir.path(), "moving");
    let id = s.add_project(&p).unwrap();
    assert!(s.missing().is_empty());
    let new = dir.path().join("moved");
    std::fs::rename(&p, &new).unwrap();
    assert_eq!(s.missing(), vec![id]);
    s.relocate(id, &new).unwrap();
    assert!(s.missing().is_empty());
}

#[test]
fn twenty_projects_and_protected_branches() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Store::in_memory();
    for i in 0..20 {
        s.add_project(&repo_dir(dir.path(), &format!("r{i}"))).unwrap();
    }
    assert_eq!(s.data.projects.len(), 20);
    // colors are spread over the palette
    let distinct: std::collections::HashSet<_> = s.data.projects.iter().map(|p| p.color).collect();
    assert_eq!(distinct.len(), PROJECT_PALETTE.len());
    let st = Settings::default();
    assert!(st.is_protected("main") && st.is_protected("release/1.0") && !st.is_protected("feature/x"));
}

#[test]
fn kinds() {
    let dir = tempfile::tempdir().unwrap();
    let bare = dir.path().join("b.git");
    std::fs::create_dir_all(bare.join("objects")).unwrap();
    std::fs::create_dir_all(bare.join("refs")).unwrap();
    std::fs::write(bare.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    assert_eq!(detect_kind(&bare), Some(ProjectKind::Bare));
    let wt = dir.path().join("wt");
    std::fs::create_dir_all(&wt).unwrap();
    std::fs::write(wt.join(".git"), "gitdir: /r/.git/worktrees/wt\n").unwrap();
    assert_eq!(detect_kind(&wt), Some(ProjectKind::Worktree));
}

#[test]
fn analytics_cache() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite");
    let c = AnalyticsCache::open(&path).unwrap();
    c.put(1, "disk", "abc", "{\"x\":1}").unwrap();
    assert_eq!(
        c.get_fresh(1, "disk", "abc").unwrap().as_deref(),
        Some("{\"x\":1}")
    );
    assert_eq!(c.get_fresh(1, "disk", "def").unwrap(), None);
    assert!(
        c.get(1, "disk").unwrap().is_some(),
        "stale value still shown while recomputing"
    );
    c.put(1, "disk", "def", "2").unwrap();
    assert_eq!(c.get_fresh(1, "disk", "def").unwrap().as_deref(), Some("2"));
    c.forget_repo(1).unwrap();
    assert!(c.get(1, "disk").unwrap().is_none());
    drop(c);
    std::fs::write(&path, b"garbage, not sqlite").unwrap();
    let c = AnalyticsCache::open(&path).unwrap();
    assert!(c.get(1, "disk").unwrap().is_none(), "corrupted cache is rebuilt");
}
