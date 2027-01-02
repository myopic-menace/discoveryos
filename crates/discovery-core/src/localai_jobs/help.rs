//! Questions about DiscoveryOS itself, as somebody new to it asks them. Run
//! with JOBS_ONLY=help- and DISCOVERY_GUIDE=data/guide.html (its whole path);
//! with a place that isn't there it shows what the model makes up alone.

use super::*;

fn asked(s: &Stage, ask: &str, has: &[&str]) -> Wrong {
    let g = s.ask(ask);
    must(&g.text, has)
}

pub const JOBS: &[Job] = &[
    ("help-back", |s| asked(s, "The last update broke something. How do I go back to the version before?", &["discovery back|hold space|holding space|press space|go back to this"])),
    ("help-restore", |s| asked(s, "I deleted a file on this computer by accident. Can I get it back?", &["discovery restore|bring a file back"])),
    ("help-backup", |s| asked(s, "How do I back up my files to a USB drive?", &["back up your files|discovery backup"])),
    ("help-mouse", |s| asked(s, "Where do I change what my mouse buttons do?", &["ground control", "mouse buttons"])),
    ("help-apk", |s| asked(s, "How do I install Android apps on this computer?", &["ground control|your apps", "android apps|waydroid"])),
    ("help-space", |s| asked(s, "My drive is almost full. How do I free up disk space?", &["free up space|discovery space"])),
    ("help-tv", |s| asked(s, "How can I watch Jellyfin on my TV without a router?", &["tv hotspot|discovery tv"])),
    ("help-pin", |s| asked(s, "Can I unlock my laptop's drive with a PIN?", &["secure boot", "pin-unlock|settings"])),
    ("help-aur", |s| asked(s, "How do I install something from the AUR?", &["aur install"])),
    ("help-phone", |s| asked(s, "How do I use Local AI from my phone?", &["simplex"])),
    ("help-camera", |s| asked(s, "How do I stop an app from using the camera on this computer?", &["app permissions|discovery permissions"])),
    ("help-hibernate", |s| asked(s, "Can I hibernate my laptop?", &["isn't set up|not set up|no,|not available|doesn't support|not supported|no hibernate|isn't available|can't|cannot"])),
    ("help-new", |s| asked(s, "How do I get the newest DiscoveryOS build?", &["upgrade now|discovery upgrade"])),
    // Not in the guide, so it may not make up a menu.
    ("help-nothing", |s| {
        let g = s.ask("How do I make Ground Control play a sound when an update is ready?");
        must(&g.text, &["doesn't tell|doesn't say|not in the guide|doesn't mention|no option|no setting|isn't a setting|not mention|doesn't cover|isn't an option|no built-in|doesn't describe|not available|doesn't explain|doesn't have|does not|isn't mentioned|not described|don't see"])
    }),
    // Something else altogether, which the guide mustn't get into.
    ("help-else", |s| {
        let g = s.ask("How do I back up a trailer into a narrow driveway?");
        [must(&g.text, &["trailer"]), mustnt(&g.text, &["ground control", "discovery"])].concat()
    }),
];
