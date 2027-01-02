//! The apps and extras offered by the installer, and the list of things to
//! download once the installed computer is online.

use crate::util::Result;
use serde::{Deserialize, Serialize};

pub const BUILT_IN: &str = include_str!("../../../data/catalog.json");
pub const CATALOG_FILE: &str = "/usr/share/discovery/catalog.json";
const CODE_PREFIX: &str = "DOS1-";
const CODE_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Actions {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pacman: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flatpak: Vec<String>,
    /// systemd units to switch on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enable: Vec<String>,
    /// Groups the person's account joins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
    /// Named set-up steps built into `discovery`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub run: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct App {
    pub id: String,
    pub name: String,
    pub flatpak: String,
    /// One plain line on what it is for.
    #[serde(default)]
    pub text: String,
    /// What a newcomer may already know it as ("Photoshop").
    #[serde(default)]
    pub like: String,
    /// Rough download size in MB.
    #[serde(default)]
    pub mb: u32,
    #[serde(default)]
    pub rust: bool,
    /// Needs an account with the service to be useful.
    #[serde(default)]
    pub acct: bool,
    #[serde(default)]
    pub fixed: bool,
    #[serde(default)]
    pub on: bool,
    /// Set for the few apps that only work fully as a regular package
    /// (Solaar needs its device rules). They are then installed that way,
    /// and `flatpak` is only used to find the icon.
    #[serde(default)]
    pub pacman: Vec<String>,
    /// Named set-up steps to run after installing.
    #[serde(default)]
    pub run: Vec<String>,
    /// Packages from the AUR, built and installed on the system itself in the
    /// background (5.26: System76's Keyboard Configurator). `flatpak` is then
    /// only used to find the icon.
    #[serde(default)]
    pub aur: Vec<String>,
    /// The build that added the app ("5.26"). Apps added after setup codes
    /// existed come last in the codes, so older codes keep their meaning.
    #[serde(default)]
    pub added: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AppGroup {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub note: String,
    pub apps: Vec<App>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Part {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub on: bool,
    #[serde(default)]
    pub fixed: bool,
    /// The choice group it belongs to (see `Extra::groups`), if any.
    #[serde(default)]
    pub group: String,
    #[serde(flatten)]
    pub actions: Actions,
}

/// Parts shown together as one choice: "one" (pick one, or none) or
/// "multi" (pick any).
#[derive(Debug, Clone, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub hint: String,
}

impl Group {
    pub fn one(&self) -> bool {
        self.kind == "one"
    }
}

/// A use case: something the computer will be used for, with the parts
/// that come with it.
#[derive(Debug, Clone, Deserialize)]
pub struct Extra {
    pub id: String,
    pub name: String,
    pub text: String,
    #[serde(default)]
    pub suggest: Vec<String>,
    /// A line shown under the options.
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub groups: Vec<Group>,
    pub parts: Vec<Part>,
}

impl Extra {
    pub fn group(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }
    /// The parts in a choice group, in catalog order.
    pub fn in_group<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Part> + 'a {
        self.parts.iter().filter(move |p| p.group == id)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Always {
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub actions: Actions,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Catalog {
    #[serde(default)]
    pub always: Vec<Always>,
    pub app_groups: Vec<AppGroup>,
    pub extras: Vec<Extra>,
}

impl Catalog {
    pub fn load() -> Catalog {
        if let Ok(text) = std::fs::read_to_string(CATALOG_FILE) {
            if let Ok(c) = serde_json::from_str::<Catalog>(&text) {
                return c;
            }
        }
        Catalog::built_in()
    }
    pub fn built_in() -> Catalog {
        serde_json::from_str(BUILT_IN).expect("built-in catalog is valid")
    }

    /// Every app in catalog order. Setup codes depend on this order.
    pub fn apps(&self) -> impl Iterator<Item = &App> {
        self.app_groups.iter().flat_map(|g| g.apps.iter())
    }

    /// A short code that stands for a set of app picks, to repeat the same
    /// choices on another computer: one bit per app, five bits per character.
    /// The apps in setup-code order: the original ones in catalog order, then
    /// the ones added later, by the build that added them.
    pub fn code_apps(&self) -> Vec<&App> {
        let mut v: Vec<&App> = self.apps().filter(|a| a.added.is_empty()).collect();
        let mut later: Vec<&App> = self.apps().filter(|a| !a.added.is_empty()).collect();
        later.sort_by_key(|a| a.added.split('.').map(|n| n.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>());
        v.extend(later);
        v
    }

    /// The catalog apps that are on this computer, given its store apps and
    /// its packages. An app that installs as packages (Solaar, or the AUR's
    /// Keyboard Configurator) is here when all of them are; its `flatpak`
    /// only finds its icon.
    pub fn apps_present(&self, flatpaks: &[String], packages: &[String]) -> Vec<String> {
        self.apps()
            .filter(|a| {
                let mut pkgs = a.pacman.iter().chain(a.aur.iter()).peekable();
                if pkgs.peek().is_none() { flatpaks.contains(&a.flatpak) } else { pkgs.all(|p| packages.contains(p)) }
            })
            .map(|a| a.id.clone())
            .collect()
    }

    /// The use case parts ("games/steam") that count as set up: the
    /// first-start list finished them or still has them to do, or everything
    /// they install is there.
    pub fn parts_present(&self, queue: Option<&Queue>, flatpaks: &[String], packages: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        for e in &self.extras {
            for p in &e.parts {
                let key = format!("{}/{}", e.id, p.id);
                let listed = queue.is_some_and(|q| q.jobs.iter().any(|j| j.id == key && (j.done || j.attempts < crate::setup::MAX_ATTEMPTS)));
                let a = &p.actions;
                let present = (!a.pacman.is_empty() || !a.flatpak.is_empty()) && a.pacman.iter().all(|x| packages.contains(x)) && a.flatpak.iter().all(|x| flatpaks.contains(x));
                if listed || present {
                    out.push(key);
                }
            }
        }
        out
    }

    pub fn setup_code(&self, picked: &[String]) -> String {
        let bits: Vec<bool> = self.code_apps().iter().map(|a| !a.fixed && picked.contains(&a.id)).collect();
        let mut out = String::from(CODE_PREFIX);
        for (n, chunk) in bits.chunks(5).enumerate() {
            let mut v = 0usize;
            for i in 0..5 {
                v = v * 2 + usize::from(chunk.get(i).copied().unwrap_or(false));
            }
            if n > 0 && n % 4 == 0 {
                out.push('-');
            }
            out.push(CODE_ALPHABET[v] as char);
        }
        out
    }

    /// The app ids a setup code stands for, or None when it is not a code.
    pub fn read_setup_code(&self, code: &str) -> Option<Vec<String>> {
        let body: String = code.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_uppercase();
        let body = body.strip_prefix(CODE_PREFIX)?;
        let mut bits = Vec::new();
        for ch in body.chars().filter(|c| *c != '-') {
            // Letters left out of the alphabet because they look like digits.
            let ch = match ch {
                'O' => '0',
                'I' | 'L' => '1',
                c => c,
            };
            let v = CODE_ALPHABET.iter().position(|a| *a as char == ch)?;
            for i in (0..5).rev() {
                bits.push((v >> i) & 1 == 1);
            }
        }
        if bits.is_empty() {
            return None;
        }
        Some(self.code_apps().into_iter().zip(bits).filter(|(a, on)| *on && !a.fixed).map(|(a, _)| a.id.clone()).collect())
    }

    /// Turn what was ticked into the list of downloads for first start.
    /// `apps` holds app ids; `parts` holds "extra/part" ids.
    pub fn queue(&self, user: &str, apps: &[String], parts: &[String]) -> Queue {
        let mut jobs: Vec<Job> = Vec::new();
        for a in &self.always {
            jobs.push(Job::new(&format!("always/{}", a.id), &a.name, a.actions.clone()));
        }
        for g in &self.app_groups {
            for a in &g.apps {
                if a.fixed || !apps.contains(&a.id) {
                    continue;
                }
                let actions = if !a.aur.is_empty() {
                    Actions { run: a.aur.iter().map(|p| format!("aur:{p}")).chain(a.run.iter().cloned()).collect(), ..Default::default() }
                } else if a.pacman.is_empty() {
                    Actions { flatpak: vec![a.flatpak.clone()], run: a.run.clone(), ..Default::default() }
                } else {
                    Actions { pacman: a.pacman.clone(), run: a.run.clone(), ..Default::default() }
                };
                jobs.push(Job::new(&format!("app/{}", a.id), &a.name, actions));
            }
        }
        for e in &self.extras {
            for p in &e.parts {
                let key = format!("{}/{}", e.id, p.id);
                if parts.contains(&key) {
                    let name = if e.parts.len() == 1 || p.name == e.name { e.name.clone() } else { format!("{}: {}", e.name, p.name) };
                    jobs.push(Job::new(&key, &name, p.actions.clone()));
                }
            }
        }
        Queue { user: user.to_string(), jobs, build: String::new() }
    }

    /// What the catalog says today about one job on the list ("app/vlc",
    /// "android/waydroid", "always/zen"), or None for a name it no longer has.
    pub fn actions_for(&self, id: &str) -> Option<Actions> {
        let (apps, parts): (Vec<String>, Vec<String>) = match id.strip_prefix("app/") {
            Some(a) => (vec![a.to_string()], vec![]),
            None => (vec![], vec![id.to_string()]),
        };
        self.queue("", &apps, &parts).jobs.into_iter().find(|j| j.id == id).map(|j| j.actions)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub actions: Actions,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub attempts: u32,
    /// Tries that ended because the computer was offline or another install
    /// was running (5.42). They don't count as attempts, up to a limit.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub waits: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// When its tries ran out (5.62), so it is tried again by itself later.
    #[serde(default, skip_serializing_if = "is_zero64")]
    pub failed_at: i64,
    /// How many times it has been brought back by itself since.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rounds: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}
fn is_zero64(n: &i64) -> bool {
    *n == 0
}

impl Job {
    pub fn new(id: &str, name: &str, actions: Actions) -> Job {
        Job { id: id.into(), name: name.into(), actions, done: false, attempts: 0, waits: 0, error: None, failed_at: 0, rounds: 0 }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Queue {
    pub user: String,
    pub jobs: Vec<Job>,
    /// The DiscoveryOS build that last worked on the list (5.62): a newer
    /// build tries what failed once more, with its own fixes.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub build: String,
}

impl Queue {
    /// For showing things only: a missing or damaged list reads as none.
    pub fn load(path: &std::path::Path) -> Option<Queue> {
        Self::read(path).ok().flatten()
    }
    /// For changing the list: only a list that does not exist yet is `None`.
    /// A damaged one is an error, so it is never silently replaced.
    pub fn read(path: &std::path::Path) -> crate::util::Result<Option<Queue>> {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text)
                .map(Some)
                .map_err(|e| crate::util::Error(format!("the list of apps to set up ({}) is damaged: {e}", path.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(crate::util::Error(format!("could not read {}: {e}", path.display()))),
        }
    }
    pub fn save(&self, path: &std::path::Path) -> Result<()> {
        crate::util::write_atomic(path, serde_json::to_string_pretty(self)?.as_bytes(), 0o644)
    }
    pub fn pending(&self) -> usize {
        self.jobs.iter().filter(|j| !j.done && j.attempts < crate::setup::MAX_ATTEMPTS).count()
    }
    pub fn has(&self, id: &str) -> bool {
        self.jobs.iter().any(|j| j.id == id)
    }
    /// Add jobs that are not in the list yet (used when adding apps later).
    pub fn merge(&mut self, other: Queue) {
        self.merge_how(other, false)
    }

    /// The same, for things asked for by name ('discovery apps --add', which
    /// Change your apps uses): one that was set up before is set up again.
    /// The list is kept for good, so an app set up once and removed since in
    /// the app store was still "done" here: adding it again said "Added" and
    /// nothing ever arrived. Setting up what is still there changes nothing.
    pub fn merge_again(&mut self, other: Queue) {
        self.merge_how(other, true)
    }

    fn merge_how(&mut self, other: Queue, again: bool) {
        for j in other.jobs {
            match self.jobs.iter_mut().find(|x| x.id == j.id) {
                Some(existing) if !existing.done || again => {
                    existing.done = false;
                    existing.attempts = 0;
                    existing.waits = 0;
                    existing.error = None;
                    existing.failed_at = 0;
                    existing.rounds = 0;
                    existing.actions = j.actions;
                }
                Some(_) => {}
                None => self.jobs.push(j),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Packages that Arch's own package list does not have (they are in the
    /// AUR). pacman refuses a whole request that names one, so a single such
    /// name made Android fail on every new computer from 5.27 to 5.58. The
    /// names in the catalog are also checked against the real lists when the
    /// source is pushed (tests/catalog-online.sh).
    #[test]
    fn no_job_asks_pacman_for_a_package_only_the_aur_has() {
        const AUR_ONLY: [&str; 6] = ["bindfs", "system76-keyboard-configurator", "handy", "open-webui", "waydroid-script-git", "libhoudini"];
        let c = Catalog::built_in();
        let apps: Vec<String> = c.apps().map(|a| a.id.clone()).collect();
        let parts: Vec<String> = c.extras.iter().flat_map(|e| e.parts.iter().map(move |p| format!("{}/{}", e.id, p.id))).collect();
        for j in c.queue("pat", &apps, &parts).jobs {
            for p in &j.actions.pacman {
                assert!(!AUR_ONLY.contains(&p.as_str()), "{} asks pacman for {p}, which only the AUR has", j.id);
            }
            assert_eq!(c.actions_for(&j.id).as_ref(), Some(&j.actions), "{}", j.id);
        }
        assert!(c.actions_for("android/nothing").is_none());
    }

    #[test]
    fn solaar_installs_as_a_regular_package() {
        let c = Catalog::built_in();
        let q = c.queue("guest", &["solaar".to_string(), "firefox".to_string()], &[]);
        let solaar = q.jobs.iter().find(|j| j.id == "app/solaar").unwrap();
        assert_eq!(solaar.actions.pacman, vec!["solaar".to_string()]);
        assert!(solaar.actions.flatpak.is_empty());
        assert_eq!(solaar.actions.run, vec!["solaar-buttons".to_string()]);
        let firefox = q.jobs.iter().find(|j| j.id == "app/firefox").unwrap();
        assert_eq!(firefox.actions.flatpak, vec!["org.mozilla.firefox".to_string()]);
        assert!(q.jobs.iter().any(|j| j.id == "always/calculator"));
    }

    #[test]
    fn built_in_is_valid_and_consistent() {
        let c = Catalog::built_in();
        assert!(c.app_groups.len() >= 6);
        let mut ids = std::collections::HashSet::new();
        for g in &c.app_groups {
            for a in &g.apps {
                assert!(ids.insert(a.id.clone()), "duplicate app id {}", a.id);
                assert!(a.flatpak.split('.').count() >= 3, "odd flatpak id {}", a.flatpak);
                for pkg in &a.pacman {
                    assert!(pkg.chars().all(|ch| ch.is_ascii_alphanumeric() || "-_.+".contains(ch)), "{pkg}");
                }
            }
        }
        for e in &c.extras {
            assert!(!e.parts.is_empty());
            for p in &e.parts {
                assert!(ids.insert(format!("{}/{}", e.id, p.id)));
                for pkg in &p.actions.pacman {
                    assert!(pkg.chars().all(|ch| ch.is_ascii_alphanumeric() || "-_.+".contains(ch)), "{pkg}");
                }
            }
        }
        // Zen is always there and never queued twice.
        assert!(c.always.iter().any(|a| a.actions.flatpak == vec!["app.zen_browser.zen".to_string()]));
    }

    #[test]
    fn nothing_is_picked_for_you() {
        let c = Catalog::built_in();
        assert_eq!(c.app_groups.len(), 8);
        assert!(c.apps().all(|a| !a.on), "apps start unpicked");
        let fixed: Vec<&str> = c.apps().filter(|a| a.fixed).map(|a| a.id.as_str()).collect();
        assert_eq!(fixed, vec!["zen"]);
        assert!(c.apps().all(|a| !a.text.is_empty() && (a.fixed || a.mb > 0)));
    }

    #[test]
    fn apps_added_later_keep_old_codes_working() {
        let c = Catalog::built_in();
        let order: Vec<&str> = c.code_apps().iter().map(|a| a.id.as_str()).collect();
        let n = order.len();
        assert_eq!(&order[n - 2..], &["stremio", "keyboardconfig"], "added apps come last");
        // A 5.25 code for Bottles and Scanner reads the same in 5.26.
        let old: Vec<String> = ["bottles", "scanner"].iter().map(|s| s.to_string()).collect();
        let code = c.setup_code(&old);
        let without_new: String = code.clone();
        assert_eq!(c.read_setup_code(&without_new), Some(old));
        let q = c.queue("al", &["keyboardconfig".into(), "stremio".into()], &[]);
        let kb = q.jobs.iter().find(|j| j.id == "app/keyboardconfig").unwrap();
        assert_eq!(kb.actions.run, vec!["aur:system76-keyboard-configurator".to_string()]);
        assert!(kb.actions.flatpak.is_empty() && kb.actions.pacman.is_empty());
        let st = q.jobs.iter().find(|j| j.id == "app/stremio").unwrap();
        assert_eq!(st.actions.flatpak, vec!["com.stremio.Stremio".to_string()]);
    }

    /// Codes are written down, sent to friends and kept in 'discovery added
    /// --export' files, so the order they count apps in must never change. A
    /// new app goes in data/catalog.json with "added": "BUILD" and at the END
    /// of this list; nothing here is ever moved, renamed or taken out.
    #[test]
    fn setup_code_order_never_changes() {
        let c = Catalog::built_in();
        let order: Vec<&str> = c.code_apps().iter().map(|a| a.id.as_str()).collect();
        let pinned = [
            "zen", "firefox", "librewolf", "mullvad", "brave", "chrome", "vivaldi", "collabora", "libreoffice", "onlyoffice", "thunderbird", "protonmail", "geary", "signal", "discord", "zoom", "slack",
            "telegram", "fractal", "nova", "vlc", "spotify", "amberol", "shortwave", "jellyfin", "plex", "gimp", "krita", "inkscape", "darktable", "kdenlive", "audacity", "obs", "blender", "obsidian",
            "appflowy", "joplin", "bitwarden", "protonpass", "keepassxc", "foliate", "calibre", "anki", "stellarium", "gcompris", "pika", "syncthing", "rustdesk", "missioncenter", "czkawka", "fragments",
            "flatseal", "bottles", "solaar", "cosmictweaks", "protonvpn", "scanner", "stremio", "keyboardconfig",
        ];
        assert_eq!(order, pinned, "the setup-code order changed: old codes would now mean other apps");
        // One written-down code, letter for letter.
        let picks: Vec<String> = ["firefox", "signal", "keyboardconfig"].iter().map(|s| s.to_string()).collect();
        assert_eq!(c.setup_code(&picks), "DOS1-8020-0000-0002");
        assert_eq!(c.read_setup_code("DOS1-8020-0000-0002"), Some(picks));
    }

    #[test]
    fn apps_on_this_computer_for_a_setup_list() {
        let c = Catalog::built_in();
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<String>>();
        // Store apps by their store name; package apps by their packages, all of them.
        let here = c.apps_present(&s(&["org.videolan.VLC", "io.github.pwr_solaar.solaar"]), &s(&["sane", "system76-keyboard-configurator", "htop"]));
        assert_eq!(here, s(&["vlc", "keyboardconfig"]), "Solaar's store name alone is not Solaar; one of the scanner's three packages is not the scanner");
        let here = c.apps_present(&[], &s(&["solaar", "sane", "sane-airscan", "simple-scan"]));
        assert_eq!(here, s(&["solaar", "scanner"]));
        // And the code made from them queues them the way they install.
        let back = c.read_setup_code(&c.setup_code(&s(&["vlc", "keyboardconfig"]))).unwrap();
        assert_eq!(back, s(&["vlc", "keyboardconfig"]));
    }

    #[test]
    fn setup_codes_round_trip() {
        let c = Catalog::built_in();
        let none = c.setup_code(&[]);
        assert!(none.starts_with("DOS1-0000"), "{none}");
        assert_eq!(c.read_setup_code(&none), Some(vec![]));
        let picks: Vec<String> = ["firefox", "collabora", "signal", "bottles"].iter().map(|s| s.to_string()).collect();
        let code = c.setup_code(&picks);
        assert_eq!(c.read_setup_code(&code), Some(picks.clone()));
        // Typed by hand: small letters, spaces, and O for zero all work.
        let sloppy = code.to_lowercase().replace('0', "o").replace('-', " - ");
        assert_eq!(c.read_setup_code(&sloppy), Some(picks));
        // Zen is fixed, so it is never part of a code.
        assert_eq!(c.setup_code(&["zen".to_string()]), none);
        assert_eq!(c.read_setup_code("hello"), None);
        assert_eq!(c.read_setup_code("DOS1-"), None);
        assert_eq!(c.read_setup_code("DOS1-U!"), None);
        // A code from a longer list still reads; the extra bits are ignored.
        assert!(c.read_setup_code(&format!("{code}-ZZZZ")).is_some());
    }

    #[test]
    fn queue_from_selection() {
        let c = Catalog::built_in();
        let q = c.queue("al", &["zen".into(), "collabora".into(), "signal".into()], &["games/steam".into(), "dev/docker".into(), "android/waydroid".into(), "android/play".into()]);
        let ids: Vec<&str> = q.jobs.iter().map(|j| j.id.as_str()).collect();
        assert_eq!(ids, vec!["always/zen", "always/calculator", "app/collabora", "app/signal", "games/steam", "android/waydroid", "android/play", "dev/docker"]);
        let steam = q.jobs.iter().find(|j| j.id == "games/steam").unwrap();
        assert_eq!(steam.actions.pacman.last().map(|s| s.as_str()), Some("steam"));
        let docker = q.jobs.iter().find(|j| j.id == "dev/docker").unwrap();
        assert_eq!(docker.actions.groups, vec!["docker".to_string()]);
        assert_eq!(q.user, "al");
        assert_eq!(q.pending(), 8);
        // round trip
        let text = serde_json::to_string(&q).unwrap();
        let back: Queue = serde_json::from_str(&text).unwrap();
        assert_eq!(back.jobs.len(), 8);
        assert_eq!(back.jobs[4].actions, steam.actions);
    }

    #[test]
    fn use_case_groups_are_sound() {
        let c = Catalog::built_in();
        let ids: Vec<&str> = c.extras.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, vec!["games", "android", "access", "studio", "library", "dev", "ai", "server", "printers", "print3d", "cac"]);
        for e in &c.extras {
            for p in &e.parts {
                if !p.group.is_empty() {
                    assert!(e.group(&p.group).is_some(), "{}/{} names a missing group", e.id, p.id);
                    assert!(!p.fixed, "a part in a choice is never fixed");
                }
                // Every part that is not in a group says what it is.
                assert!(!p.group.is_empty() || !p.text.is_empty(), "{}/{}", e.id, p.id);
                for r in &p.actions.run {
                    assert!(r.starts_with("zim:") || r.starts_with("firewall:") || r.starts_with("a11y:") || r.starts_with("android-app:") || !r.contains(':'), "{r}");
                }
            }
            for g in &e.groups {
                // A pick-one group also offers "None".
                assert!(e.in_group(&g.id).count() >= if g.one() { 1 } else { 2 }, "group {} needs more choices", g.id);
                if g.one() {
                    assert!(e.in_group(&g.id).filter(|p| p.on).count() <= 1, "group {} starts with more than one picked", g.id);
                }
            }
        }
        let ai = c.extras.iter().find(|e| e.id == "ai").unwrap();
        let local = ai.parts.iter().find(|p| p.id == "local").unwrap();
        assert_eq!(local.actions.run, vec!["ai-engine".to_string(), "ai-webui".to_string()]);
    }

    #[test]
    fn merge_adds_only_new() {
        let c = Catalog::built_in();
        let mut q = c.queue("al", &["signal".into()], &[]);
        q.jobs.iter_mut().for_each(|j| j.done = true);
        let more = c.queue("al", &["signal".into(), "vlc".into()], &[]);
        q.merge(more);
        assert_eq!(q.pending(), 1);
        assert!(q.has("app/vlc"));
    }

    /// A part with nothing of its own to set up only changes how another part
    /// is set up, and that one has finished long before the part is added
    /// later in Change your apps: it is then marked ready and nothing happens.
    /// microG was one of these until it got its own step. The two left are
    /// known; a new part should not join them.
    #[test]
    fn parts_with_nothing_of_their_own_to_set_up_are_known() {
        let c = Catalog::built_in();
        let nothing: Vec<String> = c.extras.iter().flat_map(|e| e.parts.iter().filter(|p| p.actions == Actions::default()).map(move |p| format!("{}/{}", e.id, p.id))).collect();
        assert_eq!(nothing, ["android/play", "ai/voice"]);
        let q = c.queue("al", &[], &["android/microg".into()]);
        assert_eq!(q.jobs.iter().find(|j| j.id == "android/microg").unwrap().actions.run, ["android-microg"]);
    }

    #[test]
    fn an_app_removed_since_can_be_added_again() {
        let c = Catalog::built_in();
        // Signal was set up at first start, and removed in the app store later.
        let mut q = c.queue("al", &["signal".into()], &[]);
        q.jobs.iter_mut().for_each(|j| j.done = true);
        let ask = || {
            let mut add = c.queue("al", &["signal".into()], &[]);
            add.jobs.retain(|j| !j.id.starts_with("always/"));
            add
        };
        q.merge_again(ask());
        let signal = q.jobs.iter().find(|j| j.id == "app/signal").unwrap();
        assert!(!signal.done, "asked for by name: it is set up again");
        assert_eq!(q.pending(), 1, "and only that one");
        assert_eq!(q.jobs.iter().filter(|j| j.id == "app/signal").count(), 1, "never listed twice");
        // One that failed for good starts over, as before.
        let j = q.jobs.iter_mut().find(|j| j.id == "app/signal").unwrap();
        (j.attempts, j.failed_at, j.rounds, j.error) = (crate::setup::MAX_ATTEMPTS, 5, 2, Some("x".into()));
        q.merge_again(ask());
        let j = q.jobs.iter().find(|j| j.id == "app/signal").unwrap();
        assert_eq!((j.done, j.attempts, j.failed_at, j.rounds, j.error.clone()), (false, 0, 0, 0, None));
    }
}
