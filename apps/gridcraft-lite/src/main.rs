//! GridCraft for the Raspberry Pi 1: the desktop spreadsheet engine in a classic window.
//!
//! Everything is painted by the CPU into one window-sized canvas. A key repaints only the
//! rectangles it changed, and nothing runs between events.
mod app;
mod appicon;
mod audit;
mod canvas;
mod cells;
mod chrome;
mod colors;
mod dialogs;
mod edit;
mod files;
mod fonts;
mod form;
mod grid;
mod icons;
mod lang;
mod menu;
mod objects;
mod paint;
mod preview;
mod suggest;
mod system;
mod xwin;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const TITLE: &str = "Ruztpi GridCraft";

fn main() -> Result<()> {
    let args: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    match args.first().and_then(|a| a.to_str()) {
        Some("--version") => println!("{TITLE} {}", env!("CARGO_PKG_VERSION")),
        Some("--check-runtime") => {
            let libc = if cfg!(target_env = "musl") { "musl" } else { "gnu" };
            println!("{TITLE}: {} / {libc} (executable loaded, X11 not tested)", std::env::consts::ARCH);
        }
        _ => return app::run(&args),
    }
    Ok(())
}
