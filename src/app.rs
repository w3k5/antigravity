use crate::discovery::Target;
use crate::patch::{patch_file, FileReport, PatchOutcome, PatchState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Summary {
    NotFound,
    AllPatched,
    Ready,
    Unsupported,
}

pub fn summarize(reports: &[Result<FileReport, String>]) -> Summary {
    if reports.is_empty() {
        return Summary::NotFound;
    }
    if reports.iter().any(|report| {
        matches!(
            report,
            Ok(FileReport {
                state: PatchState::Unpatched,
                ..
            })
        )
    }) {
        return Summary::Ready;
    }
    if reports.iter().all(|report| {
        matches!(
            report,
            Ok(FileReport {
                state: PatchState::Patched,
                ..
            })
        )
    }) {
        return Summary::AllPatched;
    }
    Summary::Unsupported
}

pub fn apply_all(targets: &[Target]) -> Vec<(Target, Result<PatchOutcome, String>)> {
    targets
        .iter()
        .map(|target| (target.clone(), patch_file(&target.path)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::{inspect_file, BackupStatus};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let sequence = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "ag_patch_app_{}_{}",
                std::process::id(),
                sequence
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn target(&self, name: &str, content: &[u8]) -> Target {
            let path = self.0.join(name);
            fs::write(&path, content).unwrap();
            Target {
                label: name.into(),
                path,
            }
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn report(state: PatchState) -> Result<FileReport, String> {
        Ok(FileReport {
            state,
            len: 10,
            sha256: "0".repeat(64),
            backup: BackupStatus::Absent,
        })
    }

    #[test]
    fn empty_inventory_is_not_found() {
        assert_eq!(summarize(&[]), Summary::NotFound);
    }

    #[test]
    fn all_patched_disables_action() {
        let reports = vec![report(PatchState::Patched), report(PatchState::Patched)];
        assert_eq!(summarize(&reports), Summary::AllPatched);
    }

    #[test]
    fn only_unsupported_disables_action() {
        let reports = vec![
            report(PatchState::Mixed),
            report(PatchState::Unknown),
            Err("read failed".into()),
        ];
        assert_eq!(summarize(&reports), Summary::Unsupported);
    }

    #[test]
    fn mixed_inventory_is_ready_but_patches_only_unpatched() {
        let dir = TestDir::new();
        let targets = vec![
            dir.target("patched.exe", b"inexigible"),
            dir.target("unpatched.exe", b"ineligible"),
            dir.target("mixed.exe", b"ineligible inexigible"),
            dir.target("unknown.exe", b"unrelated"),
        ];
        let reports: Vec<_> = targets
            .iter()
            .map(|target| inspect_file(&target.path))
            .collect();
        assert_eq!(summarize(&reports), Summary::Ready);

        let outcomes = apply_all(&targets);
        assert_eq!(outcomes.len(), 4);
        assert_eq!(outcomes[0].1, Ok(PatchOutcome::AlreadyPatched));
        assert_eq!(outcomes[1].1, Ok(PatchOutcome::Patched));
        assert!(outcomes[2].1.is_err());
        assert!(outcomes[3].1.is_err());
        assert_eq!(
            fs::read(&targets[2].path).unwrap(),
            b"ineligible inexigible"
        );
        assert_eq!(fs::read(&targets[3].path).unwrap(), b"unrelated");
    }

    #[test]
    fn apply_all_continues_after_failure() {
        let dir = TestDir::new();
        let targets = vec![
            dir.target("first.exe", b"ineligible"),
            dir.target("unknown.exe", b"unrelated"),
            dir.target("third.exe", b"ineligible"),
        ];

        let outcomes = apply_all(&targets);
        assert_eq!(outcomes.len(), 3);
        assert_eq!(outcomes[0].1, Ok(PatchOutcome::Patched));
        assert!(outcomes[1].1.is_err());
        assert_eq!(outcomes[2].1, Ok(PatchOutcome::Patched));
        assert_eq!(
            inspect_file(&targets[0].path).unwrap().state,
            PatchState::Patched
        );
        assert_eq!(
            inspect_file(&targets[2].path).unwrap().state,
            PatchState::Patched
        );
    }
}
