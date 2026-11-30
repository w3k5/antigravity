use crate::app::Summary;
use crate::discovery::Target;
use crate::patch::{BackupStatus, FileReport, PatchState};

const RECOVERY_HINT: &str =
    "Закройте Antigravity или запустите EXE от имени администратора и повторите попытку.";

pub fn summary_text(summary: Summary) -> &'static str {
    match summary {
        Summary::NotFound => "Antigravity не найден — кнопка отключена: нет файлов для проверки",
        Summary::AllPatched => "Всё пропатчено — кнопка отключена: изменения не требуются",
        Summary::Ready => "Готов к применению патча",
        Summary::Unsupported => "Нет поддерживаемых файлов для патча — кнопка отключена",
    }
}

pub fn format_row(target: &Target, report: &Result<FileReport, String>) -> String {
    match report {
        Ok(report) => {
            let state = match report.state {
                PatchState::Unpatched => "не пропатчен",
                PatchState::Patched => "пропатчен",
                PatchState::Mixed => "смешанные сигнатуры",
                PatchState::Unknown => "неподдерживаемая версия",
            };
            let backup = match report.backup {
                BackupStatus::Invalid => "; бэкап повреждён",
                BackupStatus::Absent if report.state == PatchState::Patched => {
                    "; бэкап отсутствует — откат этой программой недоступен"
                }
                _ => "",
            };
            format!(
                "{} — {state}{backup}\n{}",
                target.label,
                target.path.display()
            )
        }
        Err(error) => format!(
            "{} — ошибка\n{}\n{}\n{RECOVERY_HINT}",
            target.label,
            target.path.display(),
            error
        ),
    }
}

#[cfg(windows)]
use crate::app::{apply_all, summarize};
#[cfg(windows)]
use crate::discovery::discover;
#[cfg(windows)]
use crate::logging::{log_path, Logger};
#[cfg(windows)]
use crate::patch::{inspect_file, PatchOutcome};
#[cfg(windows)]
use native_windows_gui as nwg;
#[cfg(windows)]
use std::rc::Rc;

#[cfg(windows)]
fn text_box_flags() -> nwg::TextBoxFlags {
    nwg::TextBoxFlags::VISIBLE
        | nwg::TextBoxFlags::VSCROLL
        | nwg::TextBoxFlags::AUTOVSCROLL
        | nwg::TextBoxFlags::TAB_STOP
}

#[cfg(windows)]
fn window_flags() -> nwg::WindowFlags {
    nwg::WindowFlags::WINDOW | nwg::WindowFlags::VISIBLE
}

fn backup_warning(reports: &[Result<FileReport, String>]) -> Option<&'static str> {
    if reports.iter().any(|report| {
        matches!(
            report,
            Ok(FileReport {
                backup: BackupStatus::Invalid,
                ..
            })
        )
    }) {
        return Some("Внимание: бэкап повреждён; откат может быть недоступен.");
    }
    if reports.iter().any(|report| {
        matches!(
            report,
            Ok(FileReport {
                state: PatchState::Patched,
                backup: BackupStatus::Absent,
                ..
            })
        )
    }) {
        return Some(
            "Внимание: бэкап отсутствует; откат этой программой недоступен для части файлов.",
        );
    }
    None
}

#[cfg(windows)]
fn refresh(
    output: &nwg::TextBox,
    button: &nwg::Button,
    logger: &Logger,
    errors: &[(Target, String)],
) {
    output.set_text_unix2dos("Проверка файлов Antigravity…");
    button.set_enabled(false);
    let _ = logger.append("Начата проверка файлов Antigravity");
    let targets = discover();
    let _ = logger.append(&format!("Найдено файлов: {}", targets.len()));
    let reports: Vec<_> = targets
        .iter()
        .map(|target| inspect_file(&target.path))
        .collect();
    let summary = summarize(&reports);
    for (target, report) in targets.iter().zip(&reports) {
        let _ = logger.append(&format!("Проверка: {}", format_row(target, report)));
    }
    let log_error = logger
        .append(&format!("Итог проверки: {}", summary_text(summary)))
        .err();

    let mut text = summary_text(summary).to_string();
    if let Some(warning) = backup_warning(&reports) {
        text.push_str("\n\n");
        text.push_str(warning);
    }
    for (target, report) in targets.iter().zip(&reports) {
        text.push_str("\n\n");
        text.push_str(&format_row(target, report));
    }
    if !errors.is_empty() {
        text.push_str("\n\nОшибки последней операции:");
        for (target, error) in errors {
            text.push_str("\n\n");
            text.push_str(&format_row(target, &Err(error.clone())));
        }
    }
    text.push_str(&format!("\n\nЖурнал: {}", logger.path().display()));
    if let Some(error) = log_error {
        text.push_str(&format!("\nПредупреждение: {error}"));
    }
    output.set_text_unix2dos(&text);
    let _ = logger.append(&format!("Текст окна обновлён: {}", output.text()));
    button.set_enabled(summary == Summary::Ready);
}

#[cfg(windows)]
pub fn run() -> Result<(), String> {
    nwg::init().map_err(|error| error.to_string())?;
    nwg::Font::set_global_family("Segoe UI").map_err(|error| error.to_string())?;

    let mut window = nwg::Window::default();
    let mut output = nwg::TextBox::default();
    let mut button = nwg::Button::default();

    nwg::Window::builder()
        .size((720, 450))
        .position((300, 200))
        .title("Antigravity Patch")
        .flags(window_flags())
        .build(&mut window)
        .map_err(|error| error.to_string())?;
    nwg::TextBox::builder()
        .position((12, 12))
        .size((680, 360))
        .readonly(true)
        .flags(text_box_flags())
        .text("Проверка файлов Antigravity…")
        .parent(&window)
        .build(&mut output)
        .map_err(|error| error.to_string())?;
    nwg::Button::builder()
        .position((12, 386))
        .size((200, 36))
        .text("Применить патч")
        .parent(&window)
        .build(&mut button)
        .map_err(|error| error.to_string())?;

    let window = Rc::new(window);
    let output = Rc::new(output);
    let button = Rc::new(button);
    let logger = Rc::new(Logger::new(log_path()));
    let _ = logger.append("Приложение запущено");
    refresh(&output, &button, &logger, &[]);

    let event_window = Rc::clone(&window);
    let event_output = Rc::clone(&output);
    let event_button = Rc::clone(&button);
    let event_logger = Rc::clone(&logger);
    let handler = nwg::full_bind_event_handler(
        &window.handle,
        move |event, _event_data, handle| match event {
            nwg::Event::OnWindowClose if handle == *event_window => {
                nwg::stop_thread_dispatch();
            }
            nwg::Event::OnButtonClick if handle == *event_button => {
                event_button.set_enabled(false);
                event_output.set_text_unix2dos("Применение патча…");
                let _ = event_logger.append("Начато применение патча");
                let outcomes = apply_all(&discover());
                for (target, result) in &outcomes {
                    let message = match result {
                        Ok(PatchOutcome::Patched) => "патч применён".to_string(),
                        Ok(PatchOutcome::AlreadyPatched) => "уже пропатчен".to_string(),
                        Err(error) => format!("ошибка: {error}"),
                    };
                    let _ = event_logger.append(&format!("{}: {}", target.path.display(), message));
                }
                let errors: Vec<_> = outcomes
                    .into_iter()
                    .filter_map(|(target, result)| result.err().map(|error| (target, error)))
                    .collect();
                refresh(&event_output, &event_button, &event_logger, &errors);
            }
            _ => {}
        },
    );

    nwg::dispatch_thread_events();
    nwg::unbind_event_handler(&handler);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discovery::Target;
    use crate::patch::{BackupStatus, FileReport, PatchState};
    use std::path::PathBuf;

    #[test]
    fn summary_messages_cover_all_states() {
        assert_eq!(
            summary_text(Summary::NotFound),
            "Antigravity не найден — кнопка отключена: нет файлов для проверки"
        );
        assert_eq!(
            summary_text(Summary::AllPatched),
            "Всё пропатчено — кнопка отключена: изменения не требуются"
        );
        assert_eq!(summary_text(Summary::Ready), "Готов к применению патча");
        assert_eq!(
            summary_text(Summary::Unsupported),
            "Нет поддерживаемых файлов для патча — кнопка отключена"
        );
    }

    #[test]
    fn text_box_is_visible_by_design() {
        let flags = text_box_flags();
        assert!(flags.contains(nwg::TextBoxFlags::VISIBLE));
        assert!(flags.contains(nwg::TextBoxFlags::VSCROLL));
        assert!(flags.contains(nwg::TextBoxFlags::AUTOVSCROLL));
    }

    #[test]
    fn window_is_fixed_and_visible() {
        let flags = window_flags();
        assert!(flags.contains(nwg::WindowFlags::WINDOW));
        assert!(flags.contains(nwg::WindowFlags::VISIBLE));
        assert!(!flags.contains(nwg::WindowFlags::RESIZABLE));
        assert!(!flags.contains(nwg::WindowFlags::MAXIMIZE_BOX));
    }

    #[test]
    fn format_row_shows_state_and_path() {
        let target = Target {
            label: "Antigravity Desktop".into(),
            path: PathBuf::from(r"C:\Apps\Antigravity\language_server.exe"),
        };
        let report = Ok(FileReport {
            state: PatchState::Unpatched,
            len: 10,
            sha256: "0".repeat(64),
            backup: BackupStatus::Absent,
        });

        let row = format_row(&target, &report);
        assert!(row.contains("Antigravity Desktop"));
        assert!(row.contains("не пропатчен"));
        assert!(row.contains(r"C:\Apps\Antigravity\language_server.exe"));
    }

    #[test]
    fn format_row_shows_error_and_recovery_hint() {
        let target = Target {
            label: "agy CLI".into(),
            path: PathBuf::from(r"C:\Tools\agy.exe"),
        };
        let report = Err("Не удалось заменить файл: отказано в доступе".into());

        let row = format_row(&target, &report);
        assert!(row.contains("отказано в доступе"));
        assert!(row.contains("Закройте Antigravity"));
        assert!(row.contains("от имени администратора"));
    }

    fn patched_report(backup: BackupStatus) -> Result<FileReport, String> {
        Ok(FileReport {
            state: PatchState::Patched,
            len: 10,
            sha256: "0".repeat(64),
            backup,
        })
    }

    #[test]
    fn patched_rows_expose_missing_and_invalid_backups() {
        let target = Target {
            label: "Antigravity Desktop".into(),
            path: PathBuf::from("language_server.exe"),
        };

        let absent = format_row(&target, &patched_report(BackupStatus::Absent));
        assert!(absent.contains("бэкап отсутствует"));
        assert!(absent.contains("откат"));
        let invalid = format_row(&target, &patched_report(BackupStatus::Invalid));
        assert!(invalid.contains("бэкап повреждён"));
    }

    #[test]
    fn backup_warning_prioritises_invalid_backup() {
        let reports = vec![
            patched_report(BackupStatus::Absent),
            patched_report(BackupStatus::Invalid),
        ];
        assert!(backup_warning(&reports).unwrap().contains("повреждён"));
        assert!(backup_warning(&reports[..1])
            .unwrap()
            .contains("отсутствует"));
        assert!(backup_warning(&reports[1..]).is_some());
    }
}
