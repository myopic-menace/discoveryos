//! Local AI: one window to talk to the models on this computer, and a small
//! one (`--words`) that helps with words highlighted in any app. `--panel` is
//! its icon in COSMIC's panel, which the panel itself starts.
//!
//! It is a COSMIC app of its own, built with libcosmic, as Ground Control is
//! (before, both were windows of the installer's). It uses COSMIC's own
//! parts and has no look of its own, so it follows the desktop's colours,
//! font and corners. All the work is in discovery_core::localai.

mod app;
#[cfg(test)]
mod looks;
mod names;
mod near;
mod bar;
mod panel;
mod rich;
mod run_app;
mod sight;
mod ui;
mod window;
mod words;

fn main() {
    discovery_core::util::end_at_a_fault(true);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        Some(discovery_core::localai_engine::FLAG) => {
            discovery_core::localai_engine::run(args.get(1).map(String::as_str).unwrap_or(""));
            Ok(())
        }
        Some("--words") => words::run(),
        Some("--panel") => panel::run(),
        Some("--bar") => bar::run(),
        Some("--open-page") => {
            run_app::page(args.get(1).map(String::as_str).unwrap_or(""));
            Ok(())
        }
        Some("--run-app") => run_app::run(args.get(1).map(String::as_str).unwrap_or("")),
        _ => app::run(&args),
    };
    if let Err(e) = done {
        eprintln!("local-ai: {e}");
        std::process::exit(1);
    }
}
