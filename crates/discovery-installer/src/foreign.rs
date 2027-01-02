//! A program made for another system, opened with a double-click (5.142):
//! a Windows installer, a Mac disk image, a package for another Linux, or an
//! AppImage. Someone new to Linux downloads these from a website out of
//! habit; before, nothing happened, or an archive opened. This window says
//! what the file is and gets the same app the way it works here.
//! A letter, table or book that no app here opens comes here too (5.181):
//! before, it was unpacked like a zip, into a folder of its parts.
//! `discovery-installer --not-from-here FILE`.

use crate::style::{self, BOLD, DISPLAY, MUTED, TEXT, TEXT2};
use discovery_core::catalog::{App, Catalog};
use discovery_core::util;
use crate::keys::{self, button};
use iced::widget::{column, container, row, scrollable, text, Space};
use iced::{window, Alignment, Element, Length, Size, Task};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const BOTTLES: &str = "com.usebottles.bottles";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Windows,
    Mac,
    OtherLinux,
    AppImage,
    /// A letter, a table or slides.
    Office,
    Book,
    /// A photo as the camera took it.
    Raw,
    Torrent,
}

impl Kind {
    /// The app that opens it, for a file that is no program.
    fn opener(self) -> Option<&'static str> {
        match self {
            Kind::Office => Some("collabora"),
            Kind::Book => Some("foliate"),
            Kind::Raw => Some("darktable"),
            Kind::Torrent => Some("fragments"),
            _ => None,
        }
    }
}

/// What a file is, from its name; one without a telling name (a download
/// called "setup") by its first letters.
pub fn kind_of(file: &Path) -> Option<Kind> {
    let ext = file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    Some(match ext.as_str() {
        "exe" | "msi" | "msix" | "bat" => Kind::Windows,
        "dmg" | "pkg" => Kind::Mac,
        "deb" | "rpm" => Kind::OtherLinux,
        "appimage" => Kind::AppImage,
        "doc" | "docx" | "docm" | "odt" | "rtf" | "xls" | "xlsx" | "xlsm" | "ods" | "ppt" | "pptx" | "ppsx" | "odp" => Kind::Office,
        "epub" | "mobi" | "azw" | "azw3" | "fb2" | "cbz" => Kind::Book,
        "dng" | "cr2" | "cr3" | "nef" | "arw" | "raf" | "orf" | "rw2" | "pef" => Kind::Raw,
        "torrent" => Kind::Torrent,
        _ => {
            use std::io::Read;
            let mut head = [0u8; 11];
            std::fs::File::open(file).ok()?.read_exact(&mut head).ok()?;
            match &head {
                [b'M', b'Z', ..] => Kind::Windows,
                [0x7f, b'E', b'L', b'F', _, _, _, _, b'A', b'I', _] => Kind::AppImage,
                _ => return None,
            }
        }
    })
}

/// Letters and digits only, small: "Zoom_cm.Setup-5.exe" is "zoomcmsetup5".
fn plain(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The app in DiscoveryOS's own list that a downloaded file is about: by its
/// name first, then by the app it stands in for ("OfficeSetup" for one that
/// opens Microsoft Office files).
///
/// The answer says which of the two it was: true for the same app.
pub fn same_app<'a>(c: &'a Catalog, file: &str) -> Option<(&'a App, bool)> {
    let stem = plain(file.rsplit_once('.').map(|x| x.0).unwrap_or(file));
    // Short names only at the start: "vlc-3.0.exe", not any word with those letters in it.
    let hit = |name: &str| {
        let n = plain(name);
        (n.len() >= 5 && stem.contains(&n)) || (n.len() >= 3 && stem.starts_with(&n))
    };
    // Only apps from the store: the few that are system packages stay with Ground Control.
    let from_store = |a: &&App| !a.flatpak.is_empty() && a.pacman.is_empty() && a.aur.is_empty();
    let named = c.apps().filter(from_store).filter(|a| hit(&a.name)).max_by_key(|a| plain(&a.name).len());
    named.map(|a| (a, true)).or_else(|| {
        c.apps().filter(from_store).find(|a| a.like.split(',').any(|l| hit(l) || l.trim().strip_prefix("Microsoft ").is_some_and(&hit))).map(|a| (a, false))
    })
}

#[derive(Debug, Clone)]
enum Msg {
    Tab(bool),
    Close,
    Get,
    Got(Result<(), String>),
    Open,
    Store,
    Bottles,
    Run,
}

struct Win {
    file: PathBuf,
    name: String,
    kind: Kind,
    app: Option<App>,
    /// The very app, not one that does the same job.
    same: bool,
    have: bool,
    bottles: bool,
    busy: bool,
    said: Option<(String, bool)>,
}

fn quiet(program: &str, args: &[&str]) -> std::io::Result<()> {
    Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ())
}

fn update(w: &mut Win, m: Msg) -> Task<Msg> {
    let id = w.app.as_ref().map(|a| a.flatpak.clone()).unwrap_or_default();
    let started = match m {
        Msg::Tab(back) => return keys::go(back),
        Msg::Close => return iced::exit(),
        Msg::Get => {
            let Some(a) = w.app.as_ref().filter(|_| !w.busy) else { return Task::none() };
            w.busy = true;
            w.said = None;
            let want = format!("app/{}", a.id);
            return Task::perform(
                async move {
                    match util::run(&["pkexec", "/usr/bin/discovery", "apps", "--add", &want]) {
                        Ok(o) if o.code == 0 => Ok(()),
                        Ok(o) if o.code == 126 || o.code == 127 => Err("Nothing was added: the password prompt was closed. Press the button again to go on.".to_string()),
                        _ => Err("It could not be added. Try Ground Control \u{203a} Your apps.".to_string()),
                    }
                },
                Msg::Got,
            );
        }
        Msg::Got(r) => {
            w.busy = false;
            w.said = Some(match r {
                Ok(()) if w.kind.opener().is_some() => (format!("{} is downloading. Open the file again when it is in your apps.", w.app.as_ref().map(|a| a.name.as_str()).unwrap_or("It")), true),
                Ok(()) => (format!("{} is downloading in the background. It appears in your apps when it is ready.", w.app.as_ref().map(|a| a.name.as_str()).unwrap_or("It")), true),
                Err(e) => (e, false),
            });
            return Task::none();
        }
        // The @@ marks let the app read this one file wherever it is.
        Msg::Open if w.kind.opener().is_some() => quiet("flatpak", &["run", "--file-forwarding", &id, "@@", util::path_str(&w.file), "@@"]),
        Msg::Open => quiet("flatpak", &["run", &id]),
        Msg::Store => quiet("cosmic-store", &[]),
        Msg::Bottles => quiet("flatpak", &["run", "--file-forwarding", BOTTLES, "@@", util::path_str(&w.file), "@@"]),
        Msg::Run => run_appimage(&w.file),
    };
    match started {
        Ok(()) => iced::exit(),
        Err(e) => {
            w.said = Some((format!("It could not be opened ({e})."), false));
            Task::none()
        }
    }
}

/// An AppImage is a program in one file. It needs the permission to run,
/// which a browser never gives a download, and an old library to open itself
/// that is not always here; without it, it unpacks itself to run.
fn run_appimage(file: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut p = std::fs::metadata(file)?.permissions();
    if p.mode() & 0o100 == 0 {
        p.set_mode(p.mode() | 0o100);
        std::fs::set_permissions(file, p)?;
    }
    let mut c = Command::new(file);
    if !Path::new("/usr/lib/libfuse.so.2").exists() {
        c.env("APPIMAGE_EXTRACT_AND_RUN", "1");
    }
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ())
}

fn view(w: &Win) -> Element<'_, Msg> {
    let (kicker, what) = match w.kind {
        Kind::Windows => ("Windows program", "is made for Windows, so it cannot be installed here."),
        Kind::Mac => ("Mac program", "is made for Mac computers, so it cannot be installed here."),
        Kind::OtherLinux => ("Package for another Linux", "is made for another kind of Linux (Ubuntu, Debian or Fedora), so it is not installed here."),
        Kind::AppImage => ("Program from a website", "is a program in one file. It can run here."),
        Kind::Office => ("Document", "needs an office app."),
        Kind::Book => ("Book", "needs a book reader."),
        Kind::Raw => ("Camera photo", "is a photo as the camera took it, and needs an app that develops it."),
        Kind::Torrent => ("Torrent", "needs an app that downloads it."),
    };
    let opens = w.kind.opener().is_some();
    let head = match &w.app {
        Some(a) if opens && w.have => format!("Open it with {}", a.name),
        Some(a) if opens => format!("Get {} to open it", a.name),
        Some(a) if w.have => format!("You already have {}", a.name),
        Some(a) => format!("Get {} for this computer", a.name),
        None if w.kind == Kind::AppImage => "Run this program?".into(),
        None => "This one is for another system".into(),
    };
    let mut body = column![
        style::kicker(kicker, true),
        text(head).font(DISPLAY).size(24).color(TEXT),
        text(format!("\u{201c}{}\u{201d} {what}", w.name)).size(15).color(TEXT2),
    ]
    .spacing(12);
    body = body.push(
        text(match (&w.app, w.have) {
            _ if w.kind == Kind::Office => "It opens Word, Excel and PowerPoint files. Other office apps are in Ground Control \u{203a} Your apps.".into(),
            _ if w.kind == Kind::Book => "Other readers are in Ground Control \u{203a} Your apps.".into(),
            _ if opens => "It comes from the app store, is checked, and updates by itself.".into(),
            (Some(a), true) => format!("{} is in your apps already, and updates by itself.", a.name),
            (Some(a), false) => format!("{} It comes from the app store, is checked, and updates by itself.", if w.same { format!("{} is here too.", a.name) } else { format!("{} does the same job here.", a.name) }),
            _ if w.kind == Kind::AppImage => "Only run it if you trust the website it came from: nobody has checked it, it can read your files, and it does not update by itself. The store may have the same app.".into(),
            _ => "Look for its name in the store. Most well-known apps are there, or one that opens the same files. Apps from the store are checked and update by themselves.".into(),
        })
        .size(15)
        .color(TEXT2),
    );
    if w.kind == Kind::AppImage && w.app.is_some() {
        body = body.push(text("Run the downloaded one only if you trust the website it came from: nobody has checked it, and it can read your files.").size(13.5).color(MUTED));
    }
    if w.kind == Kind::Windows {
        body = body.push(
            text(if w.bottles {
                "Bottles, which you have, can run some Windows programs. Only try one you trust."
            } else {
                "For a Windows program with no version for this computer, add Bottles in Ground Control \u{203a} Your apps. It runs some of them."
            })
            .size(13.5)
            .color(MUTED),
        );
    }
    if let Some((t, ok)) = &w.said {
        body = body.push(text(t.clone()).size(14).color(if *ok { style::GREEN } else { style::AMBER }));
    }
    let done = w.said.as_ref().is_some_and(|s| s.1);
    let plain_b = |label: &'static str, m: Msg| button(text(label).size(14.5)).padding([10, 18]).style(style::plain).on_press(m);
    let main = |label: String, m: Option<Msg>| button(text(label).font(BOLD).size(14.5)).padding([10, 18]).style(style::primary).on_press_maybe(m);
    let mut buttons = row![Space::with_width(Length::Fill), plain_b("Close", Msg::Close)].spacing(10).align_y(Alignment::Center);
    if !done {
        if w.kind == Kind::Windows && w.bottles {
            buttons = buttons.push(plain_b("Open in Bottles", Msg::Bottles));
        }
        if w.kind == Kind::AppImage {
            buttons = buttons.push(plain_b("Run it", Msg::Run));
        }
        buttons = buttons.push(match &w.app {
            Some(a) if w.have => main(format!("Open {}", a.name), Some(Msg::Open)),
            Some(a) => main(if w.busy { "Adding\u{2026}".into() } else { format!("Get {}", a.name) }, (!w.busy).then_some(Msg::Get)),
            None => main("Open the store".into(), Some(Msg::Store)),
        });
    }
    iced::widget::stack![
        crate::fx::backdrop(),
        container(column![scrollable(body).height(Length::Fill).style(style::scroll), buttons].spacing(18)).padding(26).width(Length::Fill).height(Length::Fill).style(style::clear)
    ]
    .into()
}

/// Show the window for this file. A file that is none of these is an error.
pub fn run(file: &str) -> Result<(), String> {
    let file = std::path::absolute(file).map_err(|e| e.to_string())?;
    let kind = kind_of(&file).ok_or("this file is neither a program for another system nor a document")?;
    let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let has = |id: &str| util::flatpak_app_installed(Path::new("/"), home.as_deref(), id);
    let catalog = Catalog::load();
    let found = match kind.opener() {
        Some(id) => catalog.apps().find(|a| a.id == id).map(|a| (a, true)),
        None => same_app(&catalog, &name),
    };
    let same = found.is_some_and(|f| f.1);
    let app = found.map(|f| f.0.clone());
    let have = app.as_ref().is_some_and(|a| has(&a.flatpak));
    let bottles = has(BOTTLES);
    iced::application(if kind.opener().is_some() { "Open this file" } else { "Program for another system" }, update, view)
        .subscription(|_| keys::tabs(Msg::Tab))
        .theme(|_| style::theme())
        .font(crate::textimg::FONTS[0])
        .font(crate::textimg::FONTS[1])
        .font(crate::textimg::FONTS[2])
        .font(crate::textimg::FONTS[3])
        .font(crate::textimg::FONTS[4])
        .font(crate::textimg::FONTS[5])
        .font(crate::textimg::FONTS[6])
        .font(crate::textimg::FONTS[7])
        .font(crate::textimg::FONTS[8])
        .default_font(style::BODY)
        .window(window::Settings {
            size: Size::new(540.0, 380.0),
            min_size: Some(Size::new(360.0, 300.0)),
            platform_specific: window::settings::PlatformSpecific { application_id: "org.discoveryos.NotFromHere".to_string(), ..Default::default() },
            ..Default::default()
        })
        .run_with(move || (Win { file, name, kind, app, same, have, bottles, busy: false, said: None }, Task::none()))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_are_known_for_what_they_are() {
        for (f, k) in [("a/ZoomInstaller.EXE", Kind::Windows), ("x.msi", Kind::Windows), ("Spotify.dmg", Kind::Mac), ("discord-0.1.deb", Kind::OtherLinux), ("Obsidian-1.8.AppImage", Kind::AppImage), ("Letter.DOCX", Kind::Office), ("book.epub", Kind::Book), ("IMG_1.CR2", Kind::Raw), ("linux.torrent", Kind::Torrent)] {
            assert_eq!(kind_of(Path::new(f)), Some(k), "{f}");
        }
        let d = std::env::temp_dir().join(format!("discovery-foreign-{}", std::process::id()));
        std::fs::write(&d, b"MZ\x90\0 and so on").unwrap();
        assert_eq!(kind_of(&d), Some(Kind::Windows));
        std::fs::write(&d, b"%PDF-1.7 hello").unwrap();
        assert_eq!(kind_of(&d), None);
        let _ = std::fs::remove_file(&d);
    }

    #[test]
    fn the_apps_that_open_documents_are_in_the_list() {
        let c = Catalog::built_in();
        for k in [Kind::Office, Kind::Book, Kind::Raw, Kind::Torrent] {
            assert!(c.apps().any(|a| Some(a.id.as_str()) == k.opener() && !a.flatpak.is_empty()), "{k:?}");
        }
    }

    #[test]
    fn the_same_app_is_found_in_the_list() {
        let c = Catalog::built_in();
        let id = |f: &str| same_app(&c, f).map(|a| a.0.id.clone()).unwrap_or_default();
        assert_eq!(id("ZoomInstallerFull.exe"), "zoom");
        assert_eq!(id("vlc-3.0.21-win64.exe"), "vlc");
        assert_eq!(id("Firefox Setup 128.0.exe"), "firefox");
        assert_eq!(id("discord-0.0.90.deb"), "discord");
        assert!(same_app(&c, "OfficeSetup.exe").is_some_and(|a| !a.1), "one that opens the same files");
        assert_eq!(id("setup.exe"), "");
        assert_eq!(id("printer_driver_x64.exe"), "");
    }
}
