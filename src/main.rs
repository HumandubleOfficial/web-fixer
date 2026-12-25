#![windows_subsystem = "windows"] // no console window

mod blocklist;
mod descriptor;
mod firefox;
mod hid;
mod host;
mod install;
mod known;
mod state;
mod tweaks;
mod ui;

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--install") => install::install().map(|p| println!("{}", p.display())),
        Some("--uninstall") => install::uninstall(),
        // Firefox passes the manifest path and the add-on's ID.
        Some(_) if args.get(1).is_some_and(|id| id == install::HELPER_ID) => host::run(),
        _ => {
            // Opening the app also sets it up, so there is no separate installer.
            let problem = install::install().err().map(|e| format!("Setup failed, so site fixes won't work: {e}"));
            ui::run(problem)
        }
    }
}
