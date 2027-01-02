//! Ground Control: the place to look after an installed computer without a
//! terminal, for as long as it is used. It opens once after the first
//! sign-in, starting with a short illustrated tour, and stays in the apps
//! afterwards. (Called "Welcome to DiscoveryOS" before build 5; the app id
//! is unchanged so panel pins and autostart entries keep working.)
//!
//! Since 5.154 it is a COSMIC app of its own, built with libcosmic: before,
//! it was a window of the installer's. It uses COSMIC's own parts and has no
//! look of its own, so it follows the desktop's colours, font and corners.
//!
//! Everything it changes goes through the same `discovery` commands as the
//! terminal (asking for the password with pkexec), so the two never disagree.

mod app;
mod front;
mod svgpath;
mod tour_art;
mod ui;
/// Local AI's check of a whole window: reading it, and reaching what is in it.
#[cfg(test)]
#[allow(dead_code)]
#[path = "../../local-ai/src/looks.rs"]
mod window_looks;

use std::path::Path;

fn main() {
    discovery_core::util::end_at_a_fault(false);
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Nothing to look after yet on the live USB: the installer runs there.
    if Path::new("/run/archiso").is_dir() {
        return;
    }
    let page = args.iter().position(|a| a == "--page").and_then(|i| args.get(i + 1)).cloned();
    let first = args.iter().any(|a| a == "--first");
    if let Err(e) = app::run(app::Flags { first, page }) {
        eprintln!("ground-control: {e}");
        std::process::exit(1);
    }
}
