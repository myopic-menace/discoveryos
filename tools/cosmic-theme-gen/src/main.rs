//! Usage (see tools/make-frostline-theme.sh):
//!   XDG_CONFIG_HOME=DIR cosmic-theme-gen [EXPORT.ron]
//! Reads DIR/cosmic/com.system76.CosmicTheme.Dark.Builder, writes the built
//! theme to DIR/cosmic/com.system76.CosmicTheme.Dark, and with EXPORT.ron
//! also writes the builder as one file COSMIC Settings can import.
use cosmic_config::CosmicConfigEntry;
use cosmic_theme::{Theme, ThemeBuilder};

fn main() {
    let bc = ThemeBuilder::dark_config().expect("builder config");
    let b = match ThemeBuilder::get_entry(&bc) {
        Ok(b) => b,
        Err((errs, b)) => {
            for e in errs {
                eprintln!("builder: {e:?}");
            }
            b
        }
    };
    if let Some(out) = std::env::args().nth(1) {
        let text = ron::ser::to_string_pretty(&b, ron::ser::PrettyConfig::new()).expect("ron");
        std::fs::write(out, text).expect("write export");
    }
    let t = b.build();
    t.write_entry(&Theme::dark_config().expect("theme config")).expect("write theme");
}
