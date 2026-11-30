use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct Logger {
    path: PathBuf,
}

impl Logger {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn append(&self, message: &str) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                format!(
                    "Не удалось создать каталог журнала {}: {error}",
                    parent.display()
                )
            })?;
        }
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|error| {
                format!("Не удалось открыть журнал {}: {error}", self.path.display())
            })?;
        writeln!(file, "[{timestamp}] {message}")
            .map_err(|error| format!("Не удалось записать журнал: {error}"))
    }
}

pub fn log_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("ag_patch").join("ag_patch.log")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

    #[test]
    fn append_creates_parent_and_appends_events() {
        let sequence = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("ag_patch_log_{}_{}", std::process::id(), sequence));
        let path = root.join("nested").join("ag_patch.log");
        let logger = Logger::new(path.clone());

        logger.append("первое событие").unwrap();
        logger.append("второе событие").unwrap();

        let contents = fs::read_to_string(&path).unwrap();
        assert!(contents.contains("первое событие"));
        assert!(contents.contains("второе событие"));
        assert_eq!(contents.lines().count(), 2);

        let _ = fs::remove_dir_all(root);
    }
}
