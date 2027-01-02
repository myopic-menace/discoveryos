//! The smaller additions around the main steps: the checks on the welcome
//! screen, the internet panel, what was found in the computer, the Local AI
//! settings, the install log, and repair mode.

use super::{h1, lede, small, switch_card, App, Msg};
use crate::repair::{Found, Opened};
use crate::style::{self, AMBER, soft, BOLD, DISPLAY, GREEN, MUTED, RED, TEXT, TEXT2};
use discovery_core::ai;
use crate::keys::button;
use iced::widget::{column, container, horizontal_space, row, scrollable, text, text_input, Column, Row, Space};
use iced::{Alignment, Element, Length};

/// Told when the computer comes online or goes offline: the installer opens
/// before a cable is ready, and Wi-Fi can be joined from the panel too.
pub fn connection() -> iced::Subscription<Msg> {
    iced::Subscription::run_with_id(
        "connection",
        iced::stream::channel(4, |mut out| async move {
            let (tx, mut rx) = iced::futures::channel::mpsc::unbounded::<bool>();
            std::thread::spawn(move || {
                let mut was = None;
                while !tx.is_closed() {
                    let now = Some(crate::probe::online());
                    if now != was && tx.unbounded_send(now == Some(true)).is_err() {
                        return;
                    }
                    was = now;
                    std::thread::sleep(std::time::Duration::from_secs(3));
                }
            });
            use iced::futures::{SinkExt, StreamExt};
            while let Some(online) = rx.next().await {
                if out.send(Msg::Net(online)).await.is_err() {
                    return;
                }
            }
        }),
    )
}

/// Everything repair mode keeps track of.
#[derive(Debug, Clone, Default)]
pub struct Repair {
    pub found: Vec<Found>,
    pub looked: bool,
    pub pick: usize,
    pub pw: String,
    pub opened: Option<Opened>,
    pub busy: bool,
    pub error: String,
    pub note: String,
}

fn mark<'a>(level: u8, words: String) -> Element<'a, Msg> {
    let (sign, color) = match level {
        0 => ("\u{2713}", GREEN),
        1 => ("!", AMBER),
        _ => ("\u{2715}", RED),
    };
    row![text(sign).font(style::SYMBOL_BOLD).size(14).color(color).width(16), text(words).size(14.5).color(TEXT2)].spacing(8).into()
}

impl App {
    /// The checks behind "This computer is ready": (0 good, 1 worth a look, 2 stops the install).
    pub(super) fn prechecks(&self) -> Vec<(u8, String)> {
        let mut out = Vec::new();
        if self.hw.uefi || self.demo {
            out.push((0, "Started in UEFI mode".to_string()));
        } else {
            out.push((2, "Started in legacy (BIOS) mode. DiscoveryOS needs UEFI mode: switch it in the computer's firmware settings, then start from the USB stick again.".to_string()));
        }
        if self.drives.iter().any(|d| d.usable) {
            out.push((0, "A drive with enough room (25 GB) was found".to_string()));
        } else {
            out.push((2, "No drive with at least 25 GB was found".to_string()));
        }
        match self.hw.on_battery {
            Some(true) => out.push((1, "Running on battery. Plug in the charger before you install.".to_string())),
            Some(false) => out.push((0, "Plugged in".to_string())),
            None => out.push((0, "Plugged in (this computer has no battery)".to_string())),
        }
        if self.online {
            out.push((0, "Connected to the internet".to_string()));
        } else {
            out.push((0, "Not connected to the internet. That's fine: everything needed is on the USB stick, and your apps download later.".to_string()));
        }
        out.push((
            0,
            if self.hw.secure_boot_on {
                "Secure Boot is on in this computer's firmware. DiscoveryOS can use it with its own keys (Account step).".to_string()
            } else if self.hw.setup_mode {
                "Secure Boot is off and ready to be set up (Account step, optional)".to_string()
            } else {
                "Secure Boot is off (optional; you can add it later)".to_string()
            },
        ));
        out
    }

    pub(super) fn precheck_line(&self) -> Element<'_, Msg> {
        let checks = self.prechecks();
        let worst = checks.iter().map(|c| c.0).max().unwrap_or(0);
        let count = checks.iter().filter(|c| c.0 > 0).count();
        let (words, color) = match (worst, count) {
            (0, _) => ("This computer is ready".to_string(), GREEN),
            (_, 1) => ("One thing to check first.".to_string(), AMBER),
            (_, n) => (format!("{n} things to check first."), AMBER),
        };
        let mut col = Column::new().spacing(8).push(
            row![
                text(words).font(BOLD).size(15).color(color),
                horizontal_space(),
                button(text(if self.checks_open { "Hide" } else { "Something wrong?" }).size(14.5)).padding(0).style(style::link).on_press(Msg::Checks)
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        );
        if self.checks_open || worst > 0 {
            let mut list = Column::new().spacing(6);
            for (level, words) in checks {
                if self.checks_open || level > 0 {
                    list = list.push(mark(level, words));
                }
            }
            col = col.push(container(list).padding(12).width(Length::Fill).style(style::inset));
        }
        col.into()
    }

    /// The two small buttons that sit on the header.
    pub(super) fn header_buttons(&self) -> Element<'_, Msg> {
        let net = row![
            text(if self.online { "\u{25cf}" } else { "\u{25cb}" }).font(style::SYMBOL).size(11).color(if self.online { GREEN } else { MUTED }),
            text(if self.online { "Online" } else { "Internet" }).size(13)
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        row![
            button(net).padding([5, 12]).style(style::header_button(self.wifi_open)).on_press(Msg::WifiToggle),
            button(text("Larger text").size(13)).padding([5, 12]).style(style::header_button(self.big_text)).on_press(Msg::BigText)
        ]
        .spacing(8)
        .into()
    }

    pub(super) fn wifi_panel(&self) -> Element<'_, Msg> {
        let mut col = Column::new().spacing(10).push(
            row![
                text(if self.online { "Connected to the internet" } else { "Connect to the internet" }).font(DISPLAY).size(18),
                horizontal_space(),
                button(text("Look again").size(14)).padding(0).style(style::link).on_press(Msg::WifiScan),
                button(text("Close").size(14)).padding(0).style(style::link).on_press(Msg::WifiToggle)
            ]
            .spacing(14)
            .align_y(Alignment::Center),
        );
        col = col.push(small("Optional. Everything DiscoveryOS needs is on the USB stick; being online only lets it find your time zone, and your apps download after you restart.", MUTED));
        if self.wifi_busy {
            col = col.push(text("Working\u{2026}").size(14.5).color(TEXT2));
        } else if self.nets.is_empty() {
            col = col.push(text("No Wi-Fi networks were found. A network cable works without any setup.").size(14.5).color(TEXT2));
        }
        for n in self.nets.iter().take(8) {
            let picked = self.wifi_pick == n.ssid;
            let bars = match n.signal {
                0..=35 => "\u{2582}",
                36..=60 => "\u{2582}\u{2584}",
                61..=80 => "\u{2582}\u{2584}\u{2586}",
                _ => "\u{2582}\u{2584}\u{2586}\u{2588}",
            };
            let mut line = Row::new().spacing(10).align_y(Alignment::Center).push(text(bars).font(style::SYMBOL).size(12).color(soft()).width(34)).push(text(&n.ssid).size(14.5).width(Length::Fill));
            if n.in_use {
                line = line.push(text("Connected").font(BOLD).size(13).color(GREEN));
            } else if n.locked {
                line = line.push(text("Needs a password").size(13).color(MUTED));
            }
            col = col.push(button(line).padding([8, 12]).width(Length::Fill).style(style::result_row(picked || n.in_use)).on_press(Msg::WifiPick(n.ssid.clone())));
            if picked && !n.in_use {
                let mut join = button(text("Connect").font(BOLD).size(14)).padding([10, 16]).style(style::primary);
                if !self.wifi_busy {
                    join = join.on_press(Msg::WifiJoin);
                }
                let mut r = Row::new().spacing(8).align_y(Alignment::Center);
                if n.locked {
                    r = r.push(text_input("Wi-Fi password", &self.wifi_pw).on_input(Msg::WifiPw).on_submit(Msg::WifiJoin).secure(true).padding(10).size(14.5).style(style::input));
                }
                col = col.push(r.push(join));
            }
        }
        if !self.wifi_note.is_empty() {
            col = col.push(small(&self.wifi_note, AMBER));
        }
        col = col.push(container(Space::with_height(1)).width(Length::Fill).style(style::line));
        col = col.push(
            column![
                text("Use your phone's connection").font(BOLD).size(14.5),
                small("Plug the phone in with its USB cable, then switch on USB tethering in the phone's hotspot settings. It connects by itself within a few seconds.", TEXT2)
            ]
            .spacing(3),
        );
        crate::fx::lined(container(col).padding(20).width(Length::Fill).style(style::card), style::R_S).into()
    }

    /// "Found in this computer", above the use cases: one line until opened.
    pub(super) fn hardware_found(&self) -> Element<'_, Msg> {
        let gfx = if self.hw.graphics.is_empty() { "the built-in graphics".to_string() } else { format!("{} graphics", self.hw.graphics.join(" and ")) };
        let mut adds: Vec<&str> = Vec::new();
        if self.hw.nvidia_new && self.nvidia {
            adds.push("NVIDIA's driver");
        }
        if self.firmware {
            adds.push("firmware updates");
        }
        let summary = if adds.is_empty() { String::new() } else { format!("Adds {}", adds.join(" and ")) };
        let head = self.press("This computer's hardware", summary, MUTED, vec![super::quiet::plus(self.hw_open)], Msg::HwOpen);
        let mut col = Column::new().spacing(10).push(text(format!("Found in this computer: {gfx}")).size(14).color(TEXT2));
        if self.hw_open {
            if self.hw.nvidia_new {
                col = col.push(switch_card(
                    "Use NVIDIA's own driver",
                    "Best speed for games and for local AI. It downloads (about 350 MB) the first time you're online after restarting; the built-in open driver works until then.",
                    self.nvidia,
                    Msg::Nvidia,
                ));
            } else if self.hw.nvidia_old {
                col = col.push(mark(1, "This NVIDIA card is too old for NVIDIA's current driver, so the built-in open driver is used.".to_string()));
            }
            col = col.push(switch_card(
                "Install firmware updates",
                "Updates from this computer's maker (for the mainboard, drives and docks), applied at a restart while plugged in.",
                self.firmware,
                Msg::Firmware,
            ));
            let mut devices: Vec<&str> = Vec::new();
            if self.hw.controller {
                devices.push("a game controller (see Games below)");
            }
            if self.hw.smartcard {
                devices.push("a smart card reader (see Smart card sign-in below)");
            }
            if self.hw.launch_keyboard {
                devices.push("a System76 Launch keyboard (its Keyboard Configurator is picked under Apps, Files and tools, and is set up in the background after restarting)");
            }
            for d in devices {
                col = col.push(mark(0, format!("Also found: {d}")));
            }
        }
        let mut rows = column![head];
        if self.hw_open {
            rows = rows.push(super::quiet::under(col));
        }
        super::quiet::lines(vec![rows.into()])
    }

    /// Under Local AI: what downloads, and where the rest is set up.
    pub(super) fn ai_settings(&self) -> Element<'_, Msg> {
        column![
            small(format!("{} About 1.6 GB downloads {}, plus the models you pick.", ai::vram_words(self.hw.vram_mb), if self.apps_only { "in the background" } else { "after you restart" }), TEXT2),
            container(
                text(if self.apps_only {
                    "Pick your models, choose which folders it may look in, and where models are kept, in Ground Control \u{203a} AI helpers once it is set up."
                } else {
                    "Pick your models, choose which folders it may look in, and where models are kept, in Ground Control \u{203a} AI helpers after you restart."
                })
                .size(14)
            )
            .padding([10, 14])
            .width(Length::Fill)
            .style(style::inset)
        ]
        .spacing(8)
        .into()
    }

    pub(super) fn installing(&self) -> Element<'_, Msg> {
        let tip = super::TIPS[((self.progress / 25.0) as usize).min(super::TIPS.len() - 1)];
        let power = match self.hw.on_battery {
            Some(true) => "The computer is running on battery: plug in the charger now. You can leave it and come back.",
            _ => "You can leave it and come back.",
        };
        let details = button(text(if self.details { "Hide details" } else { "Show details" }).size(14)).padding(0).style(style::link).on_press(Msg::Details);
        // Skyglass (5.114): a wide window shows a ring beside what is
        // happening; a narrow one keeps the bar.
        let mut col = if self.narrow {
            column![
                h1("Installing DiscoveryOS"),
                lede(power),
                iced::widget::progress_bar(0.0..=100.0, self.progress).height(style::BAR).style(style::meter),
                row![text(&self.stage).size(14.5).color(TEXT2), horizontal_space(), details, text(format!("{:.0}%", self.progress.floor())).size(14.5).color(TEXT2)].spacing(14),
            ]
            .spacing(16)
        } else {
            let ring = iced::widget::canvas(crate::sky::ProgressRing { pct: self.progress }).width(176).height(176);
            column![row![ring, column![h1("Installing DiscoveryOS"), text(&self.stage).font(BOLD).size(15.5).color(TEXT), lede(power), details].spacing(10).width(Length::Fill)].spacing(30).align_y(Alignment::Center)]
                .spacing(22)
        };
        if let Some(b) = self.bring_progress() {
            col = col.push(b);
        }
        if self.details {
            col = col.push(self.log_box(220.0));
        } else {
            col = col.push(crate::fx::lined(container(column![text(tip.0).font(DISPLAY).size(19), text(tip.1).size(15).color(TEXT2)].spacing(4)).padding(20).width(Length::Fill).style(style::card), style::R_S));
        }
        col.into()
    }

    fn log_box(&self, height: f32) -> Element<'_, Msg> {
        let words = if self.log_tail.is_empty() { "Nothing has been written yet.".to_string() } else { self.log_tail.clone() };
        container(scrollable(text(words).size(12.5).font(iced::Font::MONOSPACE).color(TEXT2)).height(height).width(Length::Fill).anchor_bottom().style(style::scroll))
            .padding(12)
            .width(Length::Fill)
            .style(style::log_box)
            .into()
    }

    pub(super) fn failed(&self) -> Element<'_, Msg> {
        let untouched = match self.mode {
            Some(super::drive::Mode::Erase) | None => "The drive you chose may be partly erased, so it will not start on its own. Your other drives were not touched.",
            _ => "Your other drives were not touched. On the drive you chose, anything that was to be kept is checked before each change, but look at it in Disks before relying on it.",
        };
        let mut col = column![
            h1("The installation did not finish"),
            container(text(&self.error).size(15)).padding(14).width(Length::Fill).style(style::warn),
            lede(untouched),
            lede("You can try again: the drive is read afresh, and you choose again what happens to it."),
        ]
        .spacing(16);
        col = col.push(
            row![
                button(style::label("Try again", 14.5)).padding([12, 24]).height(48).style(style::primary).on_press(Msg::Rescan),
                button(style::label("Copy the log", 14.5)).padding([12, 24]).height(48).style(style::plain).on_press(Msg::CopyLog),
                button(style::label("Save the log", 14.5)).padding([12, 24]).height(48).style(style::plain).on_press(Msg::SaveLog),
                button(style::label("Close", 14.5)).padding([12, 24]).height(48).style(style::plain).on_press(Msg::Leave)
            ]
            .spacing(12)
            .wrap(),
        );
        if !self.log_note.is_empty() {
            col = col.push(small(&self.log_note, GREEN));
        }
        col = col.push(text("What happened, step by step").font(BOLD).size(14.5)).push(self.log_box(240.0));
        col.into()
    }

    // ------------------------------------------------------------ repair

    pub(super) fn repair_step(&self) -> Element<'_, Msg> {
        let r = &self.rep;
        let mut col = column![h1("Repair this computer"), lede("For a computer that already has DiscoveryOS on it and won't start, or to get files off it. Nothing is erased here.")].spacing(16);
        let back = button(style::label("Back to the start", 14.5)).padding([12, 24]).height(48).style(style::plain).on_press(Msg::RepClose);
        if !r.error.is_empty() {
            col = col.push(container(text(&r.error).size(14.5)).padding(12).width(Length::Fill).style(style::warn));
        }
        if !r.note.is_empty() {
            col = col.push(container(text(&r.note).size(14.5)).padding(12).width(Length::Fill).style(style::note));
        }
        let Some(open) = &r.opened else {
            // First: find it and unlock it.
            if !r.looked {
                return col.push(text("Looking for DiscoveryOS on this computer\u{2026}").size(15).color(TEXT2)).push(back).into();
            }
            if r.found.is_empty() {
                col = col.push(container(text("No DiscoveryOS installation was found on this computer's drives.").size(14.5)).padding(12).width(Length::Fill).style(style::warn));
                return col.push(row![button(style::label("Open Disks", 14.5)).padding([12, 24]).height(48).style(style::plain).on_press(Msg::OpenDisks), back].spacing(12)).into();
            }
            let mut list = Column::new().spacing(8);
            for (i, f) in r.found.iter().enumerate() {
                let line = row![
                    column![text(format!("DiscoveryOS ({})", f.drive)).font(BOLD).size(15), text(if f.locked { "Locked. Type its password to open it." } else { "Not locked." }).size(14).color(TEXT2)].spacing(2).width(Length::Fill),
                ];
                list = list.push(button(line).padding([12, 14]).width(Length::Fill).style(style::row_card(r.pick == i)).on_press(Msg::RepPick(i)));
            }
            col = col.push(list);
            let locked = r.found.get(r.pick).map(|f| f.locked).unwrap_or(false);
            let mut go = button(style::label(if locked { "Unlock" } else { "Open" }, 14.5)).padding([12, 24]).height(48).style(style::primary);
            if !r.busy && (!locked || !r.pw.is_empty()) {
                go = go.on_press(Msg::RepOpen);
            }
            let mut line = Row::new().spacing(12).align_y(Alignment::Center);
            if locked {
                line = line.push(text_input("The password you unlock the drive with", &r.pw).on_input(Msg::RepPw).on_submit(Msg::RepOpen).secure(true).padding(11).size(15).style(style::input));
            }
            col = col.push(line.push(go));
            if locked {
                col = col.push(small(format!("Typing uses the keyboard chosen in this installer: {}.", self.layout.as_ref().map(|k| k.name.as_str()).unwrap_or("English (US)")), MUTED));
            }
            return col.push(back).into();
        };

        // Opened: the things that can be done.
        let busy = r.busy;
        let act = move |label: &'static str, msg: Msg| action_button(label, msg, busy);
        let rescue = card("Rescue your files", "Opens your home folders in the file manager, read-only, so you can copy them to a USB drive.", act("Open my files", Msg::RepFiles));
        let done = row![button(style::label("Lock it again and go back", 14.5)).padding([12, 24]).height(48).style(style::primary).on_press(Msg::RepClose)].spacing(12);
        if open.target.is_empty() {
            // The drive can only be read (repair.rs, open_drive).
            col = col.push(container(text("This drive is damaged. Copy your files off it, then install DiscoveryOS again.").size(14.5)).padding(12).width(Length::Fill).style(style::warn));
            return col.push(rescue).push(done).into();
        }
        let mut builds = Column::new().spacing(6);
        for b in &open.builds {
            let mut line = Row::new().spacing(10).align_y(Alignment::Center).push(text(&b.when).size(14.5).width(Length::Fill));
            if !b.kept.is_empty() {
                line = line.push(container(text(&b.kept).font(BOLD).size(12.5)).padding([2, 9]).style(style::word_tag(soft())));
            }
            if b.current {
                line = line.push(text("Starts now").font(BOLD).size(13).color(GREEN));
            } else {
                let mut pick = button(text("Start this one").size(14)).padding([6, 12]).style(style::plain);
                if !r.busy {
                    pick = pick.on_press(Msg::RepStart(b.id.clone()));
                }
                line = line.push(pick);
            }
            builds = builds.push(container(line).padding([8, 12]).width(Length::Fill).style(style::inset));
        }
        // None: the startup partition is empty, and Fix it fills it.
        if !open.builds.is_empty() {
            col = col.push(
                crate::fx::lined(container(
                    column![
                        text("Start an earlier build").font(BOLD).size(15.5),
                        text("If the newest build won't start, pick an older one. Your files and settings stay as they are.").size(14).color(TEXT2),
                        builds
                    ]
                    .spacing(8),
                )
                .padding(20)
                .width(Length::Fill)
                .style(style::card), style::R_S),
            );
        }
        col = col.push(card("Fix the startup menu", "Puts DiscoveryOS back in this computer's startup menu, for example after another system or a firmware update removed it.", act("Fix it", Msg::RepFix)));
        col = col.push(rescue);
        col = col.push(card("Disks", "Look at the drives and their health.", act("Open Disks", Msg::OpenDisks)));
        col = col.push(card("Terminal", "For experienced users: a terminal inside the installed system.", act("Open a terminal", Msg::RepTerminal)));
        col.push(done).into()
    }

    /// The last lines of the detailed log, for "Show details".
    pub(super) fn read_log(&mut self) {
        if let Ok(all) = std::fs::read_to_string(crate::backend::LOG) {
            let lines: Vec<&str> = all.lines().collect();
            let from = lines.len().saturating_sub(120);
            self.log_tail = lines[from..].join("\n");
        }
    }

    /// The whole log with passwords never in it (the helper does not write them).
    pub(super) fn whole_log(&self) -> String {
        std::fs::read_to_string(crate::backend::LOG).unwrap_or_else(|_| self.log_tail.clone())
    }
}

fn card<'a>(title: &'static str, body: &'static str, action: Element<'a, Msg>) -> Element<'a, Msg> {
    crate::fx::lined(container(row![column![text(title).font(BOLD).size(15.5), text(body).size(14).color(TEXT2)].spacing(2).width(Length::Fill), action].spacing(16).align_y(Alignment::Center))
        .padding([13, 16])
        .width(Length::Fill)
        .style(style::card), style::R_S)
        .into()
}

fn action_button<'a>(label: &'static str, msg: Msg, busy: bool) -> Element<'a, Msg> {
    let mut b = button(text(label).font(BOLD).size(14)).padding([9, 16]).style(style::plain);
    if !busy {
        b = b.on_press(msg);
    }
    b.into()
}

/// A place the log can be saved to that outlives the USB session: the first
/// drive that is mounted and can be written to, else nowhere.
pub fn log_destination() -> Option<std::path::PathBuf> {
    let user = std::env::var("USER").unwrap_or_default();
    for base in [format!("/run/media/{user}"), "/run/media".to_string(), "/media".to_string()] {
        if let Ok(rd) = std::fs::read_dir(&base) {
            for e in rd.flatten() {
                let p = e.path();
                let probe = p.join(".discovery-write-test");
                if p.is_dir() && std::fs::write(&probe, b"").is_ok() {
                    let _ = std::fs::remove_file(&probe);
                    return Some(p);
                }
            }
        }
    }
    None
}
