#![windows_subsystem = "windows"]

fn main() {
    if let Err(error) = ag_patch::ui::run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
