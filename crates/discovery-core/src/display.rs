//! Adaptive refresh for the laptop's own screen (build 5.20). COSMIC's
//! default ("automatic") only varies the refresh rate for full-screen games
//! and video. "Always" lets the panel slow down whenever nothing on the
//! desktop moves, and return to its full rate as soon as something does.
//! Off by default: whether it saves power depends on the panel, so it is
//! there to try (`discovery power` shows the draw before and after).

use crate::util::{self, Result};

/// The built-in screen as `cosmic-randr list --kdl` describes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// Millihertz, as cosmic-randr lists it (120000 = 120 Hz).
    pub refresh: u32,
    /// The panel can vary its refresh rate.
    pub supported: bool,
    /// Adaptive refresh is set to Always (not automatic or off).
    pub always: bool,
}

fn unquote(s: &str) -> &str {
    s.trim().trim_start_matches('#').trim_matches('"')
}

/// Finds the built-in screen (eDP) in `cosmic-randr list --kdl` output.
/// Tolerates both `#true` (KDL 2) and `true` spellings.
pub fn parse_panel(kdl: &str) -> Option<Panel> {
    let mut cur: Option<Panel> = None;
    for line in kdl.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("output ") {
            if cur.as_ref().map(|p| p.refresh > 0).unwrap_or(false) {
                break;
            }
            let name = rest.split_whitespace().next().map(unquote).unwrap_or("").to_string();
            cur = name.starts_with("eDP").then(|| Panel { name, width: 0, height: 0, refresh: 0, supported: false, always: false });
            continue;
        }
        let Some(p) = cur.as_mut() else { continue };
        if let Some(v) = l.strip_prefix("adaptive_sync_support ") {
            p.supported = matches!(unquote(v), "true" | "requires_modeset");
        } else if let Some(v) = l.strip_prefix("adaptive_sync ") {
            p.always = unquote(v) == "true";
        } else if let Some(v) = l.strip_prefix("mode ") {
            if l.contains("current=") && !l.contains("current=#false") && !l.contains("current=false") {
                let n: Vec<u32> = v.split_whitespace().take(3).filter_map(|x| x.parse().ok()).collect();
                if let [w, h, r] = n[..] {
                    (p.width, p.height, p.refresh) = (w, h, r);
                }
            }
        }
    }
    cur.filter(|p| p.refresh > 0)
}

/// The built-in screen right now, if COSMIC can be asked (needs a desktop session).
pub fn panel() -> Option<Panel> {
    let o = util::run(&["cosmic-randr", "list", "--kdl"]).ok().filter(|o| o.code == 0)?;
    parse_panel(&o.out)
}

/// Always on, or back to COSMIC's automatic (games and video only).
/// COSMIC remembers the choice for this screen.
pub fn set_adaptive(on: bool) -> Result<()> {
    let Some(p) = panel() else { crate::bail!("the built-in screen was not found (this works inside the desktop session)") };
    if !p.supported {
        crate::bail!("this screen cannot vary its refresh rate");
    }
    let refresh = format!("{:.3}", p.refresh as f64 / 1000.0);
    let (w, h) = (p.width.to_string(), p.height.to_string());
    let mode = if on { "true" } else { "automatic" };
    util::run_ok(&["cosmic-randr", "mode", &p.name, &w, &h, "--refresh", &refresh, "--adaptive-sync", mode]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"output "DP-3" enabled=#true {
  description make="Dell" model="U2723QE"
  adaptive_sync #false
  modes {
    mode 3840 2160 60000 current=#true preferred=#true
  }
}
output "eDP-1" enabled=#true {
  description make="BOE" model="NE135A1M-NY1"
  physical 285 190
  scale 2.00
  adaptive_sync_support #true
  adaptive_sync "automatic"
  modes {
    mode 2880 1920 120000 current=#true preferred=#true
    mode 2880 1920 60000
  }
}
"#;

    #[test]
    fn finds_the_built_in_screen() {
        let p = parse_panel(LIST).unwrap();
        assert_eq!(p, Panel { name: "eDP-1".into(), width: 2880, height: 1920, refresh: 120000, supported: true, always: false });
    }

    #[test]
    fn reads_always_and_older_spellings() {
        let t = LIST.replace("adaptive_sync \"automatic\"", "adaptive_sync true").replace("#true", "true");
        let p = parse_panel(&t).unwrap();
        assert!(p.always && p.supported);
        assert!(parse_panel("output \"DP-1\" enabled=#true {\n  modes {\n    mode 1920 1080 60000 current=#true\n  }\n}\n").is_none());
    }
}
