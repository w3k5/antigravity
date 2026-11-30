const ORIGINAL: &[u8] = b"ineligible";
const PATCHED: &[u8] = b"inexigible";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchState {
    Unpatched,
    Patched,
    Mixed,
    Unknown,
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

pub fn inspect_bytes(data: &[u8]) -> PatchState {
    match (
        find(data, ORIGINAL).is_some(),
        find(data, PATCHED).is_some(),
    ) {
        (true, false) => PatchState::Unpatched,
        (false, true) => PatchState::Patched,
        (true, true) => PatchState::Mixed,
        (false, false) => PatchState::Unknown,
    }
}

pub fn make_patched(data: &[u8]) -> Result<Vec<u8>, String> {
    if inspect_bytes(data) != PatchState::Unpatched {
        return Err("файл не находится в поддерживаемом непропатченном состоянии".into());
    }

    let mut output = Vec::with_capacity(data.len());
    let mut remaining = data;
    while let Some(position) = find(remaining, ORIGINAL) {
        output.extend_from_slice(&remaining[..position]);
        output.extend_from_slice(PATCHED);
        remaining = &remaining[position + ORIGINAL.len()..];
    }
    output.extend_from_slice(remaining);

    if output.len() != data.len() || inspect_bytes(&output) != PatchState::Patched {
        return Err("проверка патченного содержимого не прошла".into());
    }
    Ok(output)
}

use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupStatus {
    Absent,
    Valid,
    Invalid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileReport {
    pub state: PatchState,
    pub len: u64,
    pub sha256: String,
    pub backup: BackupStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchOutcome {
    Patched,
    AlreadyPatched,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BackupMetadata {
    original_sha256: String,
    patched_sha256: String,
    original_len: u64,
}

fn sha256(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

fn backup_path(path: &Path) -> PathBuf {
    sibling(path, ".ag-original")
}

fn metadata_path(path: &Path) -> PathBuf {
    sibling(path, ".ag-backup.txt")
}

fn io_error(action: &str, path: &Path, error: std::io::Error) -> String {
    format!("{action} {}: {error}", path.display())
}

fn atomic_write(path: &Path, data: &[u8]) -> Result<(), String> {
    let file_name = path
        .file_name()
        .ok_or_else(|| format!("Некорректный путь: {}", path.display()))?;
    let temp = path.with_file_name(format!(
        "{}.{}.agtmp",
        file_name.to_string_lossy(),
        std::process::id()
    ));
    let _ = fs::remove_file(&temp);

    let result = (|| -> Result<(), String> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|e| io_error("Не удалось создать временный файл", &temp, e))?;
        file.write_all(data)
            .and_then(|()| file.sync_all())
            .map_err(|e| io_error("Не удалось записать временный файл", &temp, e))?;
        drop(file);
        fs::rename(&temp, path).map_err(|e| io_error("Не удалось заменить файл", path, e))
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn valid_hash(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn parse_metadata(text: &str) -> Result<BackupMetadata, String> {
    let mut original_sha256 = None;
    let mut patched_sha256 = None;
    let mut original_len = None;

    for line in text.lines() {
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| "Повреждены метаданные бэкапа".to_string())?;
        let slot = match key {
            "original_sha256" => &mut original_sha256,
            "patched_sha256" => &mut patched_sha256,
            "original_len" => &mut original_len,
            _ => return Err("Неизвестное поле в метаданных бэкапа".into()),
        };
        if slot.replace(value.to_string()).is_some() {
            return Err("Повторное поле в метаданных бэкапа".into());
        }
    }

    let metadata = BackupMetadata {
        original_sha256: original_sha256
            .ok_or_else(|| "В метаданных нет original_sha256".to_string())?,
        patched_sha256: patched_sha256
            .ok_or_else(|| "В метаданных нет patched_sha256".to_string())?,
        original_len: original_len
            .ok_or_else(|| "В метаданных нет original_len".to_string())?
            .parse()
            .map_err(|_| "Некорректный original_len в метаданных".to_string())?,
    };
    if !valid_hash(&metadata.original_sha256) || !valid_hash(&metadata.patched_sha256) {
        return Err("Некорректный SHA-256 в метаданных бэкапа".into());
    }
    Ok(metadata)
}

fn serialize_metadata(metadata: &BackupMetadata) -> String {
    format!(
        "original_sha256={}\npatched_sha256={}\noriginal_len={}\n",
        metadata.original_sha256, metadata.patched_sha256, metadata.original_len
    )
}

fn read_backup(path: &Path) -> Result<Option<(BackupMetadata, Vec<u8>)>, String> {
    let backup = backup_path(path);
    let metadata_file = metadata_path(path);
    if !backup.exists() && !metadata_file.exists() {
        return Ok(None);
    }
    if !backup.is_file() || !metadata_file.is_file() {
        return Err("Бэкап или его метаданные отсутствуют".into());
    }

    let original =
        fs::read(&backup).map_err(|e| io_error("Не удалось прочитать бэкап", &backup, e))?;
    let text = fs::read_to_string(&metadata_file)
        .map_err(|e| io_error("Не удалось прочитать метаданные", &metadata_file, e))?;
    let metadata = parse_metadata(&text)?;
    if metadata.original_len != original.len() as u64
        || metadata.original_sha256 != sha256(&original)
        || metadata.patched_sha256 != sha256(&make_patched(&original)?)
    {
        return Err("Бэкап не соответствует метаданным".into());
    }
    Ok(Some((metadata, original)))
}

fn create_backup(
    path: &Path,
    original: &[u8],
    metadata: &BackupMetadata,
    reuse_existing: bool,
) -> Result<(), String> {
    let backup = backup_path(path);
    if !reuse_existing {
        atomic_write(&backup, original)?;
    }
    if let Err(error) = atomic_write(
        &metadata_path(path),
        serialize_metadata(metadata).as_bytes(),
    ) {
        if !reuse_existing {
            let _ = fs::remove_file(&backup);
        }
        return Err(error);
    }
    Ok(())
}

pub fn inspect_file(path: &Path) -> Result<FileReport, String> {
    let data = fs::read(path).map_err(|e| io_error("Не удалось прочитать файл", path, e))?;
    let backup = match read_backup(path) {
        Ok(Some(_)) => BackupStatus::Valid,
        Ok(None) => BackupStatus::Absent,
        Err(_) => BackupStatus::Invalid,
    };
    Ok(FileReport {
        state: inspect_bytes(&data),
        len: data.len() as u64,
        sha256: sha256(&data),
        backup,
    })
}

pub fn patch_file(path: &Path) -> Result<PatchOutcome, String> {
    if !fs::metadata(path)
        .map_err(|e| io_error("Не удалось получить свойства файла", path, e))?
        .is_file()
    {
        return Err(format!("Это не обычный файл: {}", path.display()));
    }

    let original = fs::read(path).map_err(|e| io_error("Не удалось прочитать файл", path, e))?;
    match inspect_bytes(&original) {
        PatchState::Patched => return Ok(PatchOutcome::AlreadyPatched),
        PatchState::Unpatched => {}
        PatchState::Mixed => return Err(format!("Смешанные сигнатуры: {}", path.display())),
        PatchState::Unknown => return Err(format!("Сигнатуры не найдены: {}", path.display())),
    }

    let patched = make_patched(&original)?;
    let expected = BackupMetadata {
        original_sha256: sha256(&original),
        patched_sha256: sha256(&patched),
        original_len: original.len() as u64,
    };

    let metadata_file = metadata_path(path);
    let orphan_backup = backup_path(path).is_file()
        && !metadata_file.exists()
        && fs::read(backup_path(path)).is_ok_and(|backup| backup == original);
    let existing = if orphan_backup {
        None
    } else {
        read_backup(path)?
    };
    match existing {
        Some((metadata, _)) if metadata == expected => {}
        Some(_) => return Err("Существующий бэкап относится к другой версии файла".into()),
        None => create_backup(path, &original, &expected, orphan_backup)?,
    }

    atomic_write(path, &patched)?;
    let actual = fs::read(path).map_err(|e| io_error("Не удалось проверить файл", path, e))?;
    if sha256(&actual) != expected.patched_sha256 {
        return Err("SHA-256 после записи не совпал с ожидаемым".into());
    }
    Ok(PatchOutcome::Patched)
}

pub fn restore_file(path: &Path) -> Result<(), String> {
    let current = fs::read(path).map_err(|e| io_error("Не удалось прочитать файл", path, e))?;
    if inspect_bytes(&current) != PatchState::Patched {
        return Err("Восстановление разрешено только для пропатченного файла".into());
    }
    let Some((metadata, original)) = read_backup(path)? else {
        return Err("Бэкап не найден".into());
    };
    if sha256(&current) != metadata.patched_sha256 {
        return Err("Текущий файл изменился; старый бэкап не будет восстановлен".into());
    }

    atomic_write(path, &original)?;
    let restored = fs::read(path).map_err(|e| io_error("Не удалось проверить файл", path, e))?;
    if sha256(&restored) != metadata.original_sha256 {
        return Err("SHA-256 после восстановления не совпал с оригиналом".into());
    }
    fs::remove_file(metadata_path(path)).map_err(|e| {
        io_error(
            "Файл восстановлен, но не удалось удалить метаданные",
            &metadata_path(path),
            e,
        )
    })?;
    if let Err(error) = fs::remove_file(backup_path(path)) {
        atomic_write(
            &metadata_path(path),
            serialize_metadata(&metadata).as_bytes(),
        )?;
        return Err(io_error(
            "Файл восстановлен, но не удалось удалить бэкап",
            &backup_path(path),
            error,
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(name: &str) -> Self {
            let sequence = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "ag_patch_{name}_{}_{}",
                std::process::id(),
                sequence
            ));
            fs::create_dir_all(&path).expect("create test directory");
            Self(path)
        }

        fn join(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sibling(path: &Path, suffix: &str) -> PathBuf {
        let mut value = path.as_os_str().to_os_string();
        value.push(suffix);
        PathBuf::from(value)
    }

    #[test]
    fn classifies_all_four_states() {
        assert_eq!(
            inspect_bytes(b"prefix ineligible suffix"),
            PatchState::Unpatched
        );
        assert_eq!(
            inspect_bytes(b"prefix inexigible suffix"),
            PatchState::Patched
        );
        assert_eq!(
            inspect_bytes(b"ineligible and inexigible"),
            PatchState::Mixed
        );
        assert_eq!(inspect_bytes(b"unrelated bytes"), PatchState::Unknown);
    }

    #[test]
    fn replaces_every_occurrence_and_preserves_length() {
        let original = b"ineligible\0ineligible\0tail";
        let patched = make_patched(original).expect("supported input must patch");

        assert_eq!(patched, b"inexigible\0inexigible\0tail");
        assert_eq!(patched.len(), original.len());
    }

    #[test]
    fn covers_ineligible_tiers() {
        let patched = make_patched(b"ineligible_tiers").expect("supported input must patch");
        assert_eq!(patched, b"inexigible_tiers");
    }

    #[test]
    fn rejects_mixed_and_unknown_without_output() {
        assert!(make_patched(b"ineligible inexigible").is_err());
        assert!(make_patched(b"unrelated bytes").is_err());
    }

    #[test]
    fn patch_creates_backup_and_restores_exactly() {
        let dir = TestDir::new("roundtrip");
        let target = dir.join("language_server.exe");
        let original = b"MZ\0ineligible\0ineligible_tiers\0";
        fs::write(&target, original).unwrap();

        assert_eq!(patch_file(&target), Ok(PatchOutcome::Patched));
        let patched = fs::read(&target).unwrap();
        assert_eq!(patched, b"MZ\0inexigible\0inexigible_tiers\0");
        assert_eq!(patched.len(), original.len());
        assert_eq!(
            fs::read(sibling(&target, ".ag-original")).unwrap(),
            original
        );

        let report = inspect_file(&target).unwrap();
        assert_eq!(report.state, PatchState::Patched);
        assert_eq!(report.len, original.len() as u64);
        assert_eq!(report.sha256.len(), 64);
        assert_eq!(report.backup, BackupStatus::Valid);

        restore_file(&target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), original);
        assert!(!sibling(&target, ".ag-original").exists());
        assert!(!sibling(&target, ".ag-backup.txt").exists());
    }

    #[test]
    fn second_patch_is_idempotent() {
        let dir = TestDir::new("idempotent");
        let target = dir.join("agy.exe");
        fs::write(&target, b"ineligible").unwrap();

        assert_eq!(patch_file(&target), Ok(PatchOutcome::Patched));
        let before = fs::read(sibling(&target, ".ag-backup.txt")).unwrap();
        assert_eq!(patch_file(&target), Ok(PatchOutcome::AlreadyPatched));
        assert_eq!(
            fs::read(sibling(&target, ".ag-backup.txt")).unwrap(),
            before
        );
    }

    #[test]
    fn patch_supports_unicode_paths() {
        let dir = TestDir::new("unicode_тест_🔐");
        let target = dir.join("language_server_тест.exe");
        let original = b"MZ ineligible tail";
        fs::write(&target, original).unwrap();

        assert_eq!(patch_file(&target), Ok(PatchOutcome::Patched));
        restore_file(&target).unwrap();
        assert_eq!(fs::read(target).unwrap(), original);
    }

    #[test]
    fn mixed_and_unknown_leave_file_untouched() {
        let dir = TestDir::new("unsupported");
        for (name, content) in [
            ("mixed.exe", &b"ineligible inexigible"[..]),
            ("unknown.exe", &b"unrelated"[..]),
        ] {
            let target = dir.join(name);
            fs::write(&target, content).unwrap();
            assert!(patch_file(&target).is_err());
            assert_eq!(fs::read(target).unwrap(), content);
        }
    }

    #[test]
    fn restore_refuses_corrupt_backup() {
        let dir = TestDir::new("corrupt_backup");
        let target = dir.join("language_server.exe");
        fs::write(&target, b"ineligible").unwrap();
        patch_file(&target).unwrap();
        let patched = fs::read(&target).unwrap();
        fs::write(sibling(&target, ".ag-original"), b"corrupt").unwrap();

        assert!(restore_file(&target).is_err());
        assert_eq!(fs::read(target).unwrap(), patched);
    }

    #[test]
    fn restore_refuses_updated_binary() {
        let dir = TestDir::new("updated");
        let target = dir.join("language_server.exe");
        fs::write(&target, b"old ineligible").unwrap();
        patch_file(&target).unwrap();
        let updated = b"new build inexigible";
        fs::write(&target, updated).unwrap();

        assert!(restore_file(&target).is_err());
        assert_eq!(fs::read(target).unwrap(), updated);
    }

    #[test]
    fn invalid_existing_backup_blocks_patch() {
        let dir = TestDir::new("invalid_backup");
        let target = dir.join("agy.exe");
        let original = b"ineligible";
        fs::write(&target, original).unwrap();
        fs::write(sibling(&target, ".ag-original"), b"someone else's backup").unwrap();

        assert!(patch_file(&target).is_err());
        assert_eq!(fs::read(target).unwrap(), original);
    }

    #[test]
    fn patch_recovers_orphan_backup_matching_current_file() {
        let dir = TestDir::new("orphan_backup");
        let target = dir.join("language_server.exe");
        let original = b"ineligible";
        fs::write(&target, original).unwrap();
        fs::write(sibling(&target, ".ag-original"), original).unwrap();

        assert_eq!(patch_file(&target), Ok(PatchOutcome::Patched));
        assert_eq!(inspect_file(&target).unwrap().backup, BackupStatus::Valid);
    }

    #[test]
    fn failed_metadata_write_removes_new_backup() {
        let dir = TestDir::new("metadata_failure");
        let target = dir.join("language_server.exe");
        let original = b"ineligible";
        let patched = make_patched(original).unwrap();
        let metadata = BackupMetadata {
            original_sha256: sha256(original),
            patched_sha256: sha256(&patched),
            original_len: original.len() as u64,
        };
        fs::write(&target, original).unwrap();
        fs::create_dir(metadata_path(&target)).unwrap();

        assert!(create_backup(&target, original, &metadata, false).is_err());
        assert!(!backup_path(&target).exists());
        assert_eq!(fs::read(target).unwrap(), original);
    }

    #[cfg(windows)]
    #[test]
    fn restore_cleanup_failure_preserves_valid_backup_pair() {
        let dir = TestDir::new("restore_cleanup");
        let target = dir.join("language_server.exe");
        let original = b"ineligible";
        fs::write(&target, original).unwrap();
        patch_file(&target).unwrap();

        use std::os::windows::fs::OpenOptionsExt;

        let backup = backup_path(&target);
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&backup)
            .unwrap();

        assert!(restore_file(&target).is_err());
        assert_eq!(fs::read(&target).unwrap(), original);
        assert!(read_backup(&target).unwrap().is_some());

        drop(lock);
        assert_eq!(patch_file(&target), Ok(PatchOutcome::Patched));
    }

    #[test]
    fn corrupted_metadata_is_reported_and_blocks_restore() {
        let dir = TestDir::new("corrupt_metadata");
        let target = dir.join("language_server.exe");
        fs::write(&target, b"ineligible").unwrap();
        patch_file(&target).unwrap();
        fs::write(
            metadata_path(&target),
            format!(
                "original_sha256={}\npatched_sha256={}\noriginal_len=10\n",
                "0".repeat(64),
                "1".repeat(64)
            ),
        )
        .unwrap();

        assert_eq!(inspect_file(&target).unwrap().backup, BackupStatus::Invalid);
        assert!(restore_file(&target).is_err());
    }
}
