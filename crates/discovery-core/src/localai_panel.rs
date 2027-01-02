//! Local AI's icon in COSMIC's panel (5.158, `local-ai --panel`): what it and
//! the window tell each other, and putting the icon in the panel.
//!
//! The icon is a small program of its own that the panel starts. It gives a
//! job, sees what is going on, stops it and answers its OK cards, whether
//! the window is open, minimized or closed. Both talk through two small files
//! in the person's own runtime folder, which no other account can read:
//! `.now` (Local AI writes, the icon reads) and `.order` (the other way).
//! Nothing else may give an order: not a page, a mail, a file or the phone.

use crate::util::{self, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// What Local AI is doing, for the icon.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Now {
    /// The Local AI that wrote this. Gone: nothing is going any more.
    pub pid: u32,
    /// The chat it is about, and what was asked.
    pub chat: String,
    pub asked: String,
    pub working: bool,
    /// It is using the mouse and the keyboard.
    pub screen: bool,
    pub doing: String,
    pub card: Option<Card>,
    /// The answer to what was asked from the panel.
    pub answer: String,
    /// Something that only the window can show or do.
    pub note: String,
}

/// A computer job waiting for the person.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    /// What it wants to do next, in words.
    pub words: String,
    /// It stopped because the person took the mouse; nothing is asked.
    pub paused: bool,
    /// The words say what the person has to do themselves first.
    pub needs: bool,
}

/// What the person did at the icon.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Order {
    /// A question or a job; `chat` empty for a new chat.
    Ask { chat: String, text: String },
    /// Go ahead (or not) with the card of this chat.
    Go { chat: String, yes: bool },
    Stop,
    /// Show the window, with this chat when one is named.
    Open { chat: String },
}

/// Where Local AI says how things stand: changes here are waited for (watch.rs).
pub fn now_file() -> PathBuf {
    util::runtime_dir().join("discovery-local-ai.now")
}

pub fn order_file() -> PathBuf {
    util::runtime_dir().join("discovery-local-ai.order")
}

/// Say how things stand, if that changed since `last`.
pub fn tell(last: &mut Option<Now>, now: Now) {
    if last.as_ref() != Some(&now) {
        let _ = util::write_atomic(&now_file(), &serde_json::to_vec(&now).unwrap_or_default(), 0o600);
        *last = Some(now);
    }
}

/// How things stand. A Local AI that is gone isn't working on anything.
pub fn now() -> Now {
    let mut n: Now = fs::read(now_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if !Path::new(&format!("/proc/{}", n.pid)).exists() {
        (n.working, n.screen) = (false, false);
        n.doing.clear();
    }
    n
}

/// An answer in plain words, line by line: the popup is small and shows no
/// Markdown.
pub fn plainly(md: &str) -> String {
    let md = &crate::localai_math::plain(md);
    let lines = md.lines().map(str::trim).filter(|l| !l.starts_with("```") && !(l.starts_with('|') && l.chars().all(|c| "|-: ".contains(c)))).map(|l| {
        if let Some(row) = l.strip_prefix('|') {
            // No room for a table: each row is a line.
            return row.split('|').map(|c| c.replace("**", "").trim().to_string()).filter(|c| !c.is_empty()).collect::<Vec<_>>().join(" \u{b7} ");
        }
        let l = if l.contains("](") { crate::localai_voice::speakable(l).trim().to_string() } else { l.trim_start_matches('#').replace("**", "").replace('`', "").trim().to_string() };
        match l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")) {
            Some(x) if x.starts_with('\u{2713}') => x.to_string(),
            Some(x) => format!("\u{2022} {x}"),
            None => l,
        }
    });
    lines.collect::<Vec<_>>().join("\n").trim().to_string()
}

/// Leave an order for Local AI. An earlier one it hasn't seen yet goes.
pub fn order(o: &Order) -> Result<()> {
    util::write_atomic(&order_file(), &serde_json::to_vec(&(util::now_unix(), o))?, 0o600)
}

/// The order that was left, once. One left long ago is no longer meant.
pub fn take_order() -> Option<Order> {
    let b = fs::read(order_file()).ok()?;
    let _ = fs::remove_file(order_file());
    let (at, o): (i64, Order) = serde_json::from_slice(&b).ok()?;
    ((util::now_unix() - at).abs() < 60).then_some(o)
}

// ------------------------------------------------------- the icon in the panel

/// The icon's entry in /usr/share/applications, which is how COSMIC knows it.
pub const ID: &str = "org.discoveryos.LocalAIPanel";
const WINGS: &str = "plugins_wings";
const CENTER: &str = "plugins_center";
/// It goes beside one of these: the first that is there.
const BESIDE: [&str; 5] = ["com.system76.CosmicAppletStatusArea", "com.system76.CosmicAppletAudio", "com.system76.CosmicAppletNetwork", "com.system76.CosmicAppletNotifications", "com.system76.CosmicAppletTime"];

fn bars(home: &Path) -> [(PathBuf, PathBuf); 2] {
    ["Panel", "Dock"].map(|n| {
        let d = format!("com.system76.CosmicPanel.{n}/v1");
        (home.join(".config/cosmic").join(&d), Path::new("/usr/share/cosmic").join(&d))
    })
}

/// Is the icon in the panel (or the dock)?
pub fn icon_is_in(home: &Path) -> bool {
    bars(home).iter().any(|(own, _)| [WINGS, CENTER].iter().any(|f| fs::read_to_string(own.join(f)).is_ok_and(|t| t.contains(ID))))
}

/// The list with the icon in it, left of the first neighbour that is there.
/// COSMIC writes these as `Some((["left", ...], ["right", ...]))`.
fn with_icon(list: &str) -> Option<String> {
    let at = BESIDE.iter().find_map(|b| list.find(&format!("\"{b}\"")))?;
    // Where one stands on a line of its own, so does this.
    let gap: &str = match list[..at].rfind(|c: char| !c.is_whitespace()) {
        Some(i) if i + 1 < at => &list[i + 1..at],
        _ => " ",
    };
    Some(format!("{}\"{ID}\",{gap}{}", &list[..at], &list[at..]))
}

fn without_icon(list: &str) -> String {
    let word = format!("\"{ID}\"");
    let Some(at) = list.find(&word) else { return list.to_string() };
    let (before, after) = (&list[..at], &list[at + word.len()..]);
    match after.trim_start().strip_prefix(',') {
        Some(rest) => format!("{before}{}", rest.trim_start()),
        // Last in its list: the comma before it goes.
        None => format!("{}{after}", before.trim_end().trim_end_matches(',')),
    }
}

/// Put the icon in the panel, or take it out. COSMIC shows it right away.
/// Everything else in the panel stays as the person has it.
pub fn icon(home: &Path, on: bool) -> Result<()> {
    if on {
        if icon_is_in(home) {
            return Ok(());
        }
        for (own, shipped) in bars(home) {
            let Some(list) = fs::read_to_string(own.join(WINGS)).or_else(|_| fs::read_to_string(shipped.join(WINGS))).ok().and_then(|l| with_icon(&l)) else { continue };
            fs::create_dir_all(&own)?;
            return util::write_atomic(&own.join(WINGS), list.as_bytes(), 0o644);
        }
        crate::bail!("There was no place for it in the panel. Add it in Settings \u{203a} Desktop \u{203a} Panel \u{203a} Configure panel applets.");
    }
    for (own, _) in bars(home) {
        for f in [WINGS, CENTER] {
            // Moved there by hand, or added in COSMIC's own Settings.
            if let Some(l) = fs::read_to_string(own.join(f)).ok().filter(|l| l.contains(ID)) {
                util::write_atomic(&own.join(f), without_icon(&l).as_bytes(), 0o644)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_plain_in_the_popup() {
        assert_eq!(plainly("## Done\n\n**Dark mode** is `on`.\n- \u{2713} Open Settings\n- one"), "Done\n\nDark mode is on.\n\u{2713} Open Settings\n\u{2022} one");
        assert_eq!(plainly("| Fruit | Price |\n|---|--:|\n| **Plum** | $2 |\n\n$2^2$"), "Fruit \u{b7} Price\nPlum \u{b7} $2\n\n2\u{b2}");
        assert!(plainly("See [the guide](https://example.com).").starts_with("See the guide"));
    }

    #[test]
    fn the_icon_goes_in_and_out_of_the_panel() {
        // The image build tests a copy of the source without the image's files.
        let Ok(ours) = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../iso/airootfs/etc/skel/.config/cosmic/com.system76.CosmicPanel.Panel/v1/plugins_wings")) else { return };
        let ours = ours.as_str();
        let cosmics = r#"Some((["com.system76.CosmicPanelWorkspacesButton"],["com.system76.CosmicAppletInputSources","com.system76.CosmicAppletStatusArea", "com.system76.CosmicAppletPower"]))"#;
        for l in [ours, cosmics] {
            let with = with_icon(l).unwrap();
            assert!(with.find(ID).unwrap() < with.find("StatusArea").unwrap() && with.matches(ID).count() == 1, "{with}");
            assert_eq!(without_icon(&with), l);
        }
        assert!(with_icon(ours).unwrap().contains("[\n    \"org.discoveryos.LocalAIPanel\",\n    \"com.system76.CosmicAppletStatusArea\","));
        assert_eq!(without_icon(&format!("Some([\"a\", \"{ID}\"])")), "Some([\"a\"])");
        assert!(with_icon("None").is_none());

        let home = std::env::temp_dir().join(format!("discovery-panel-{}", std::process::id()));
        let own = home.join(".config/cosmic/com.system76.CosmicPanel.Panel/v1");
        fs::create_dir_all(&own).unwrap();
        fs::write(own.join(WINGS), ours).unwrap();
        icon(&home, true).unwrap();
        icon(&home, true).unwrap();
        assert!(icon_is_in(&home));
        icon(&home, false).unwrap();
        assert!(!icon_is_in(&home) && fs::read_to_string(own.join(WINGS)).unwrap() == ours);
        let _ = fs::remove_dir_all(&home);
    }
}
