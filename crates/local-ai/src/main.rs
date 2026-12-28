//! Local AI: one window to talk to the models on this computer, and a small
//! one (`--words`) that helps with words highlighted in any app.
//!
//! It is a COSMIC app of its own, built with libcosmic, as Ground Control is
//! (before, both were windows of the installer's). It uses COSMIC's own
//! parts and has no look of its own, so it follows the desktop's colours,
//! font and corners. All the work is in discovery_core::localai.

mod app;
#[cfg(test)]
mod looks;
mod rich;
mod ui;
mod words;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = if args.first().is_some_and(|a| a == "--words") { words::run() } else { app::run(&args) };
    if let Err(e) = done {
        eprintln!("local-ai: {e}");
        std::process::exit(1);
    }
}
