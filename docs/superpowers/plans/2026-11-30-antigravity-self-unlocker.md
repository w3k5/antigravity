# Antigravity Self Unlocker Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Собрать автономный Windows EXE на Rust, который находит стандартные установки Antigravity, показывает состояние файлов и одной кнопкой безопасно применяет обратимый патч `ineligible → inexigible`.

**Architecture:** Бинарная логика, поиск файлов и оркестрация разделены на небольшие модули библиотеки и тестируются без реальной установки Antigravity. Нативное окно только отображает результаты этих модулей и вызывает patch/rescan; сеть обеспечивается существующими правилами VPN на роутере, а не кодом приложения.

**Tech Stack:** Rust 1.100.1, `sha2 0.10`, `native-windows-gui 1`, `cargo test`, Windows x86-64.

**Spec:** `docs/superpowers/specs/2026-11-30-antigravity-self-unlocker-design.md`

## Global Constraints

- Изменяются только явно найденные `agy.exe`, `language_server.exe` и `language_server_windows_x64.exe` в стандартных расположениях из спецификации.
- Разрешена только замена всех байтовых последовательностей `b"ineligible"` на `b"inexigible"`; размер файла обязан остаться неизменным.
- Перед изменением создаются `<имя>.ag-original` и `<имя>.ag-backup.txt`; существующий бэкап не перезаписывается.
- Никаких сетевых запросов, DNS/NRPT, прокси, переменных среды, реестра, watchdog, автозапуска, PowerShell, завершения процессов и автоматического повышения прав.
- UI содержит список статусов и одну кнопку «Применить патч»; «Всё пропатчено» показывается только когда все найденные файлы имеют состояние `patched`.
- Реальные бинарники Antigravity во время разработки и тестов не изменяются.
- Git remote: `https://github.com/w3k5/antigravity`; локальные `user.name = Марченко Владислав Валерьевич`, `user.email = w3k5@yandex.ru`; работа ведётся напрямую в `main`.
- `target`, временные файлы и бэкапы бинарников не коммитятся. Перед push обязательны тесты и release-сборка.

## Review Focus

- Частичный успех нескольких файлов: успешные файлы остаются пропатченными, ошибки остальных видны отдельно; закрепить `apply_all_continues_after_failure` в Task 4.
- Обновлённый либо повреждённый бинарник: старый бэкап не должен перезаписать его; закрепить `restore_refuses_updated_binary` и `restore_refuses_corrupt_backup` в Task 2.
- Unicode-пути Windows: чтение, бэкап и атомарная замена не должны зависеть от ASCII; закрепить `patch_supports_unicode_paths` в Task 2.
- Дубли одного файла через разные пути: патч применяется один раз; закрепить `discovery_deduplicates_targets` в Task 3.
- Смешанное состояние `patched + unpatched + unsupported`: кнопка активна, но обрабатываются только `unpatched`; закрепить `mixed_inventory_is_ready_but_patches_only_unpatched` в Task 4.

---

### Task 1: Репозиторий и байтовая логика сигнатур

**Files:**
- Create: `.gitignore`
- Create: `Cargo.toml`
- Create: `src/lib.rs`
- Create: `src/patch.rs`
- Existing: `docs/superpowers/specs/2026-11-30-antigravity-self-unlocker-design.md`
- Existing: `docs/superpowers/plans/2026-11-30-antigravity-self-unlocker.md`

**Interfaces:**
- Produces: `PatchState::{Unpatched, Patched, Mixed, Unknown}`.
- Produces: `pub fn inspect_bytes(data: &[u8]) -> PatchState`.
- Produces: `pub fn make_patched(data: &[u8]) -> Result<Vec<u8>, String>`.

- [ ] **Step 1: Создать scaffold и failing unit tests**

Создать пакет `ag_patch`, библиотеку и `.gitignore` с `/target/`, `*.agtmp`, `*.ag-original`, `*.ag-backup.txt`. В `patch.rs` написать тесты `classifies_all_four_states`, `replaces_every_occurrence_and_preserves_length`, `covers_ineligible_tiers`, `rejects_mixed_and_unknown_without_output`.

- [ ] **Step 2: Запустить тесты и убедиться в FAIL**

Run: `cargo test classifies_all_four_states`
Expected: compilation FAIL из-за отсутствующих `PatchState` и `inspect_bytes`.

- [ ] **Step 3: Реализовать минимальную байтовую логику**

`inspect_bytes` проверяет наличие двух сигнатур. `make_patched` принимает только `Unpatched`, заменяет все вхождения одним проходом, проверяет равенство длины и состояние `Patched` результата; для остальных состояний возвращает понятную `Err(String)`.

- [ ] **Step 4: Запустить все тесты**

Run: `cargo test`
Expected: все тесты PASS.

- [ ] **Step 5: Инициализировать репозиторий и зафиксировать этап**

Выполнить после подтверждения git-мутации: `git init -b main`, добавить `origin`, задать локальные name/email из Global Constraints, закоммитить spec, plan и scaffold сообщением `docs: add unlocker design and patch core`.

### Task 2: Файловый патч, бэкапы и безопасный откат

**Files:**
- Modify: `src/patch.rs`
- Uses: `Cargo.toml` с `sha2 = "0.10"`

**Interfaces:**
- Consumes: интерфейсы Task 1.
- Produces: `BackupStatus::{Absent, Valid, Invalid}`.
- Produces: `FileReport { state: PatchState, len: u64, sha256: String, backup: BackupStatus }`.
- Produces: `PatchOutcome::{Patched, AlreadyPatched}`.
- Produces: `pub fn inspect_file(path: &Path) -> Result<FileReport, String>`.
- Produces: `pub fn patch_file(path: &Path) -> Result<PatchOutcome, String>`.
- Produces: `pub fn restore_file(path: &Path) -> Result<(), String>`.

- [ ] **Step 1: Написать failing tests для жизненного цикла**

Добавить тесты `patch_creates_backup_and_restores_exactly`, `second_patch_is_idempotent`, `patch_supports_unicode_paths`, `mixed_and_unknown_leave_file_untouched`.

Проверить байты, размер, SHA-256, наличие бэкапа и `AlreadyPatched` при повторном вызове.

- [ ] **Step 2: Добавить failing tests для отказов**

Добавить `restore_refuses_corrupt_backup`, `restore_refuses_updated_binary`, `invalid_existing_backup_blocks_patch`.

- [ ] **Step 3: Запустить новые тесты и убедиться в FAIL**

Run: `cargo test patch_` и `cargo test restore_`
Expected: FAIL из-за отсутствующих файловых API.

- [ ] **Step 4: Реализовать хеши, метаданные и атомарную запись**

Добавить SHA-256 в hex, строгий разбор строк `original_sha256`, `patched_sha256`, `original_len`, временный sibling `<имя>.<pid>.agtmp`, `sync_all` и `fs::rename`. Создать бэкап и метаданные до замены цели; любые несоответствия проверять до записи.

`patch_file` повторно читает цель, использует `make_patched`, а для `Patched` возвращается без записи. `restore_file` разрешается только при совпадении обоих хешей, после успеха удаляет пару бэкап/метаданные.

- [ ] **Step 5: Прогнать тесты**

Run: `cargo test`
Expected: все тесты PASS, включая отказы без изменения файла.

- [ ] **Step 6: Зафиксировать этап**

После подтверждения git-мутации закоммитить `src/patch.rs` сообщением `feat: add reversible binary patching`.

### Task 3: Поиск стандартных установок

**Files:**
- Create: `src/discovery.rs`
- Modify: `src/lib.rs`

**Interfaces:**
- Produces: `Target { label: String, path: PathBuf }`.
- Produces: `pub fn targets_for_root(root: &Path) -> Vec<Target>`.
- Produces: `pub fn discover_in_roots(roots: &[PathBuf]) -> Vec<Target>`.
- Produces Windows-only: `pub fn standard_roots() -> Vec<PathBuf>`.
- Produces Windows-only: `pub fn discover() -> Vec<Target>`.

- [ ] **Step 1: Написать failing discovery tests**

Добавить `finds_only_explicit_windows_targets`, `ignores_backups_and_unrelated_files`, `discovery_deduplicates_targets`.

Во временном root создать четыре поддерживаемых относительных пути из спецификации, похожие backup-файлы и посторонний `other.exe`; ожидаются только поддерживаемые существующие файлы.

- [ ] **Step 2: Запустить тесты и убедиться в FAIL**

Run: `cargo test discovery`
Expected: FAIL из-за отсутствующего модуля и функций.

- [ ] **Step 3: Реализовать поиск без рекурсии**

Проверять только четыре явных относительных пути и назначать подписи `Antigravity Desktop`, `Antigravity IDE`, `agy CLI`, `Antigravity backend` по расположению. Канонизировать найденные пути и дедуплицировать с сохранением порядка.

`standard_roots` только читает переменные среды и формирует список из спецификации; `discover` вызывает `discover_in_roots`.

- [ ] **Step 4: Прогнать тесты**

Run: `cargo test`
Expected: все тесты PASS.

- [ ] **Step 5: Зафиксировать этап**

После подтверждения git-мутации закоммитить поиск сообщением `feat: discover standard Antigravity installations`.

### Task 4: Оркестрация состояния и частичный успех

**Files:**
- Create: `src/app.rs`
- Modify: `src/lib.rs`

**Interfaces:**
- Consumes: `Target`, `FileReport`, `PatchState`, `PatchOutcome`, `inspect_file`, `patch_file`.
- Produces: `Summary::{NotFound, AllPatched, Ready, Unsupported}`.
- Produces: `pub fn summarize(reports: &[Result<FileReport, String>]) -> Summary`.
- Produces: `pub fn apply_all(targets: &[Target]) -> Vec<(Target, Result<PatchOutcome, String>)>`.

- [ ] **Step 1: Написать failing tests для summary**

Добавить `empty_inventory_is_not_found`, `all_patched_disables_action`, `only_unsupported_disables_action`, `mixed_inventory_is_ready_but_patches_only_unpatched`.

Последний тест также проверяет, что `summarize` возвращает `Ready`, а `apply_all` на соответствующих временных файлах изменяет только `Unpatched` и возвращает ошибки для `Mixed`/`Unknown`.

- [ ] **Step 2: Добавить failing test частичного успеха**

`apply_all_continues_after_failure`: первый файл поддерживаемый, второй `Unknown`, третий поддерживаемый; первый и третий должны быть пропатчены, результат содержит три записи.

- [ ] **Step 3: Запустить тесты и убедиться в FAIL**

Run: `cargo test app`
Expected: FAIL из-за отсутствующих `Summary`, `summarize`, `apply_all`.

- [ ] **Step 4: Реализовать чистую оркестрацию**

`summarize`: пустой список → `NotFound`; все `Ok(Patched)` → `AllPatched`; хотя бы один `Ok(Unpatched)` → `Ready`; остальное → `Unsupported`. `apply_all` вызывает `patch_file` для каждой цели подряд и никогда не прерывает список раньше времени.

- [ ] **Step 5: Прогнать тесты**

Run: `cargo test`
Expected: все тесты PASS.

- [ ] **Step 6: Зафиксировать этап**

После подтверждения git-мутации закоммитить оркестрацию сообщением `feat: coordinate patch status and partial failures`.

### Task 5: Нативный UI, README и release

**Files:**
- Create: `src/main.rs`
- Create: `src/ui.rs`
- Modify: `src/lib.rs`
- Modify: `Cargo.toml`
- Create: `README.md`

**Interfaces:**
- Consumes: `discover`, `inspect_file`, `summarize`, `Summary`, `apply_all`.
- Produces Windows-only: `pub fn run() -> Result<(), String>`; `main` завершает процесс с ненулевым кодом при фатальной ошибке инициализации UI.

- [ ] **Step 1: Добавить Windows UI и тестируемое форматирование**

В `ui.rs` сделать чистые функции `format_row(target, report) -> String` и `summary_text(summary) -> &'static str`; добавить unit tests для четырёх итоговых сообщений и строки с ошибкой файла. Ожидаемые тексты: `Antigravity не найден`, `Всё пропатчено`, `Готов к применению патча`, `Нет поддерживаемых файлов для патча`.

Run перед реализацией: `cargo test ui`; ожидается FAIL.

- [ ] **Step 2: Реализовать одно нативное окно**

Добавить `native-windows-gui = "1"` только для Windows. В `main.rs` установить `windows_subsystem = "windows"` и вызвать `ui::run`.

Окно фиксированного размера содержит read-only multiline text control и кнопку `Применить патч`. При открытии вызывается refresh; кнопка активна только для `Summary::Ready`. Click отключает кнопку, вызывает `apply_all` по свежему `discover`, затем повторяет refresh. Ошибки доступа отображаются в строке соответствующего файла с подсказкой закрыть Antigravity или запустить от имени администратора. Внешние процессы не запускаются.

- [ ] **Step 3: Написать README**

На русском описать назначение, два механизма, обязательные VPN-правила для `cloudcode-pa.googleapis.com`, `daily-cloudcode-pa.googleapis.com` и опционального `aicode.googleapis.com`, запуск EXE, повторный запуск после обновления, бэкапы, ручной откат, отсутствие watchdog и команды сборки/тестов. Явно указать, что ошибка 400 исчезает только при выходе CloudCode через разрешённый IP.

- [ ] **Step 4: Отформатировать и провести полную проверку**

Run:
```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

Expected: форматирование без diff, clippy без warnings, все тесты PASS, существует `target/release/ag_patch.exe`. Затем `Get-Item target/release/ag_patch.exe` должен показать PE-файл с ненулевым размером. Реальные установки не патчить.

- [ ] **Step 5: Проверить состав репозитория и закоммитить релизный исходник**

Run: `git status --short` и убедиться, что `target`, `.agtmp`, `.ag-original`, `.ag-backup.txt` отсутствуют. После подтверждения git-мутации закоммитить UI, README и lockfile сообщением `feat: add native Windows patcher UI`.

- [ ] **Step 6: Отправить основную ветку**

После отдельного подтверждения push выполнить `git push -u origin main`. Затем `git status --short` и `git log -1 --format='%an <%ae> %s'` должны подтвердить чистое дерево и заданную Git-идентичность.
