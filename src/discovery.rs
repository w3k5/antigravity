use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub label: String,
    pub path: PathBuf,
}

fn target_label(root: &Path, relative: &str) -> &'static str {
    if relative == "agy.exe" {
        if root.ends_with(Path::new(".gemini/bin")) {
            "Antigravity backend"
        } else {
            "agy CLI"
        }
    } else if relative == "resources/bin/language_server.exe" {
        "Antigravity Desktop"
    } else {
        "Antigravity IDE"
    }
}

pub fn targets_for_root(root: &Path) -> Vec<Target> {
    const CANDIDATES: [&str; 4] = [
        "agy.exe",
        "resources/bin/language_server.exe",
        "resources/app/extensions/antigravity/bin/language_server.exe",
        "resources/app/extensions/antigravity/bin/language_server_windows_x64.exe",
    ];

    let canonical_root = match fs::canonicalize(root) {
        Ok(path) => path,
        Err(_) => return Vec::new(),
    };
    CANDIDATES
        .into_iter()
        .filter_map(|relative| {
            let path = root.join(relative);
            if !path.is_file() {
                return None;
            }
            let canonical_path = fs::canonicalize(path).ok()?;
            if !canonical_path.starts_with(&canonical_root) {
                return None;
            }
            Some(Target {
                label: target_label(&canonical_root, relative).into(),
                path: canonical_path,
            })
        })
        .collect()
}

pub fn discover_in_roots(roots: &[PathBuf]) -> Vec<Target> {
    let mut seen = HashSet::new();
    roots
        .iter()
        .flat_map(|root| targets_for_root(root))
        .filter(|target| seen.insert(target.path.clone()))
        .collect()
}

#[cfg(windows)]
pub fn standard_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut add = |variable: &str, suffixes: &[&str]| {
        if let Some(base) = std::env::var_os(variable).filter(|value| !value.is_empty()) {
            for suffix in suffixes {
                roots.push(PathBuf::from(&base).join(suffix));
            }
        }
    };

    add(
        "LOCALAPPDATA",
        &[
            "Programs/Antigravity",
            "Programs/Antigravity IDE",
            "Antigravity",
            "Antigravity IDE",
            "agy/bin",
            "agy",
        ],
    );
    add("PROGRAMFILES", &["Antigravity", "Antigravity IDE"]);
    add("PROGRAMFILES(X86)", &["Antigravity", "Antigravity IDE"]);
    add("USERPROFILE", &[".gemini/bin"]);
    roots
}

#[cfg(windows)]
pub fn discover() -> Vec<Target> {
    discover_in_roots(&standard_roots())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let sequence = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "ag_patch_discovery_{}_{}",
                std::process::id(),
                sequence
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn create(root: &Path, relative: &str) -> PathBuf {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"ineligible").unwrap();
        path
    }

    #[test]
    fn finds_only_explicit_windows_targets() {
        let dir = TestDir::new();
        let expected = [
            "agy.exe",
            "resources/bin/language_server.exe",
            "resources/app/extensions/antigravity/bin/language_server.exe",
            "resources/app/extensions/antigravity/bin/language_server_windows_x64.exe",
        ];
        for relative in expected {
            create(&dir.0, relative);
        }
        create(&dir.0, "other.exe");

        let targets = targets_for_root(&dir.0);
        assert_eq!(targets.len(), 4);
        for relative in expected {
            let expected_path = fs::canonicalize(dir.0.join(relative)).unwrap();
            assert!(targets.iter().any(|target| target.path == expected_path));
        }
    }

    #[test]
    fn ignores_backups_and_unrelated_files() {
        let dir = TestDir::new();
        create(&dir.0, "agy.exe.ag-original");
        create(&dir.0, "agy.exe.ag-backup.txt");
        create(&dir.0, "resources/bin/language_server.exe.ag-original");
        create(&dir.0, "resources/bin/other.exe");

        assert!(targets_for_root(&dir.0).is_empty());
    }

    #[test]
    fn discovery_deduplicates_targets() {
        let dir = TestDir::new();
        create(&dir.0, "agy.exe");

        let targets = discover_in_roots(&[dir.0.clone(), dir.0.join(".")]);
        assert_eq!(targets.len(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn discovery_rejects_junction_escaping_install_root() {
        let root = TestDir::new();
        let outside = TestDir::new();
        create(&outside.0, "language_server.exe");
        let resources = root.0.join("resources");
        fs::create_dir_all(&resources).unwrap();
        let junction = resources.join("bin");
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&outside.0)
            .status()
            .unwrap();
        assert!(status.success(), "failed to create test junction");

        assert!(targets_for_root(&root.0).is_empty());
    }
}
