//! Property tests: parsers never panic and round-trip arbitrary paths.
use git_core::status::parse_porcelain_v2;
use proptest::prelude::*;

proptest! {
    #[test]
    fn porcelain_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
        let _ = parse_porcelain_v2(&bytes);
    }

    #[test]
    fn porcelain_roundtrips_paths(path in "[^\0]{1,40}", orig in "[^\0]{1,40}") {
        let raw = format!(
            "# branch.oid abc\0# branch.head main\0\
1 .M N... 100644 100644 100644 a b {path}\0\
2 R. N... 100644 100644 100644 a b R100 {path}\0{orig}\0? {path}\0"
        );
        let s = parse_porcelain_v2(raw.as_bytes()).unwrap();
        prop_assert_eq!(s.entries.len(), 3);
        prop_assert_eq!(&s.entries[0].path, &path);
        prop_assert_eq!(s.entries[1].orig_path.as_deref(), Some(orig.as_str()));
        prop_assert_eq!(&s.entries[2].path, &path);
    }

    #[test]
    fn diff_and_log_parsers_never_panic(text in ".{0,400}") {
        let _ = git_core::diff::parse_diff(&text);
        let _ = git_core::log::parse_log(text.as_bytes());
        let _ = git_core::blame::parse_blame_porcelain(&text);
        let _ = git_core::worktree::parse_submodules(&text);
        let _ = git_core::worktree::parse_branches(&text);
    }

    #[test]
    fn ref_validation_never_panics(name in ".{0,40}") {
        let _ = git_core::validate_branch_name(&name);
    }
}
