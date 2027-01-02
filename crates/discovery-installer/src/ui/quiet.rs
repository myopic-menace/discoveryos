//! Pages that are mostly one line per thing (5.177): a name, a few words, and
//! what can be pressed. The longer words are behind an "i" or a plus.

use super::{fold_body, App, Msg, Step};
use crate::style::{self, AMBER, BOLD, MUTED, TEXT2, VOID};
use crate::keys::{self, button};
use iced::widget::{column, container, row, text, Column, Row, Space};
use iced::{Alignment, Color, Element, Length};

/// Lines in one card, with a hairline between them.
pub(super) fn lines<'a>(rows: Vec<Element<'a, Msg>>) -> Element<'a, Msg> {
    let mut t = Column::new();
    for (n, r) in rows.into_iter().enumerate() {
        if n > 0 {
            t = t.push(container(Space::with_height(1)).width(Length::Fill).style(style::line));
        }
        t = t.push(r);
    }
    crate::fx::lined(container(t).width(Length::Fill).style(style::card), style::R_S).into()
}

/// What belongs to the line above it in the same card.
pub(super) fn under<'a>(what: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    container(what).padding(iced::Padding { top: 4.0, right: 20.0, bottom: 16.0, left: 20.0 }).width(Length::Fill).into()
}

fn sign<'a>(s: &'a str) -> Element<'a, Msg> {
    text(s).font(style::SYMBOL).size(18).color(MUTED).width(14).into()
}
/// The mark of a line that opens in place, and of one that leads on.
pub(super) fn plus<'a>(open: bool) -> Element<'a, Msg> {
    sign(if open { "\u{2212}" } else { "+" })
}
pub(super) fn onward<'a>() -> Element<'a, Msg> {
    sign("\u{203a}")
}

impl App {
    fn words<'a>(&self, name: impl text::IntoFragment<'a>, say: String, color: Color, end: Vec<Element<'a, Msg>>) -> Row<'a, Msg> {
        let mut r = Row::new().spacing(14).align_y(Alignment::Center);
        let say = (!say.is_empty()).then_some(say);
        r = if self.narrow {
            r.push(Column::new().spacing(2).push(text(name).size(15)).push_maybe(say.map(|s| text(s).size(13.5).color(color))).width(Length::Fill))
        } else {
            // Shared out, so neither is squeezed by the other.
            r.push(text(name).size(15).width(Length::FillPortion(3))).push_maybe(say.map(|s| text(s).size(14).color(color).width(Length::FillPortion(3)).align_x(Alignment::End)))
        };
        end.into_iter().fold(r, |r, e| r.push(e))
    }

    /// One line, not pressed as a whole.
    pub(super) fn one<'a>(&self, name: impl text::IntoFragment<'a>, say: impl Into<String>, color: Color, end: Vec<Element<'a, Msg>>) -> Element<'a, Msg> {
        container(container(self.words(name, say.into(), color, end)).center_y(Length::Shrink).padding([13, 20])).width(Length::Fill).into()
    }

    /// One line, pressed anywhere.
    pub(super) fn press<'a>(&self, name: impl text::IntoFragment<'a>, say: impl Into<String>, color: Color, end: Vec<Element<'a, Msg>>, msg: Msg) -> Element<'a, Msg> {
        button(self.words(name, say.into(), color, end)).padding([13, 20]).width(Length::Fill).style(style::row_line).on_press(msg).into()
    }

    pub(super) fn shows(&self, key: &str) -> bool {
        self.open.contains(key)
    }

    /// The "i" of a line: shows and hides the longer words under it.
    pub(super) fn info<'a>(&self, key: &str) -> Element<'a, Msg> {
        let on = self.shows(key);
        let dot = container(text("i").font(BOLD).size(12).color(VOID)).center_x(17).center_y(17).style(move |_: &iced::Theme| container::Style {
            background: Some(if on { style::soft() } else { MUTED }.into()),
            border: iced::Border { radius: 8.5.into(), ..Default::default() },
            ..Default::default()
        });
        button(dot).padding(5).style(style::ghost).on_press(Msg::Open(key.to_string())).into()
    }

    /// A line with an "i", and the longer words when they are asked for.
    pub(super) fn about<'a>(&self, key: &str, name: &'a str, say: impl Into<String>, color: Color, about: impl text::IntoFragment<'a>, end: Element<'a, Msg>) -> Element<'a, Msg> {
        let head = self.one(name, say, color, vec![self.info(key), end]);
        if !self.shows(key) {
            return head;
        }
        column![head, under(text(about).size(14).color(TEXT2))].into()
    }

    /// The drive on the last page. What is erased stays in sight; pressing it
    /// shows the drive as it is now and after. When only a part of the drive
    /// changes, all of that shows by itself.
    fn drive_line(&self) -> Element<'_, Msg> {
        if !self.plan().is_none_or(|p| p.is_erase()) {
            return crate::fx::lined(container(self.drive_review(true)).padding(20).width(Length::Fill).style(style::card), style::R_S).into();
        }
        let open = self.shows("i:drive");
        let title = self.drive.and_then(|i| self.drives.get(i)).map(|d| d.title.clone()).unwrap_or_default();
        let mut rows = column![self.press(title, "Everything on it is erased", style::RED, vec![plus(open)], Msg::Open("i:drive".into()))];
        if open {
            rows = rows.push(under(self.drive_review(false)));
        }
        lines(vec![rows.into()])
    }

    pub(super) fn review(&self) -> Element<'_, Msg> {
        let go = |name: &'static str, say: String, step: Step| self.press(name, say, MUTED, vec![onward()], Msg::Goto(step));
        let count = |n: usize| if n == 0 { "None".to_string() } else { format!("{n} picked") };
        let mut rows = Vec::new();
        if let Some(words) = self.bring_review() {
            rows.push(go("Your backup", words, Step::Restore));
        }
        if !self.others.is_empty() {
            let words = self.others.iter().map(discovery_core::drives::describe).collect::<Vec<_>>().join("; ");
            rows.push(go("Other drives", format!("Kept as they are: {words}"), Step::Drive));
        }
        rows.push(go("Account", format!("{} on {}", self.user, self.host), Step::Account));
        let lock = match (self.encrypt, self.once) {
            (false, _) => "Off",
            (true, true) => "On, password once",
            (true, false) => "On",
        };
        rows.push(go("Drive lock", lock.into(), Step::Account));
        let zone = self.zone.as_ref().map(|z| z.label.clone()).unwrap_or_default();
        let keys = self.layout.as_ref().map(|k| k.name.clone()).unwrap_or_default();
        rows.push(go("Region and keyboard", format!("{zone}, {keys}"), Step::Region));
        rows.push(go("Apps", count(self.picked().len()), Step::Apps));
        rows.push(go("Use cases", count(self.extras.len()), Step::Extras));
        let open = self.shows("i:else");
        rows.push(self.press("Everything else", "", MUTED, vec![plus(open)], Msg::Open("i:else".into())));
        if open {
            let mut hardware: Vec<&str> = Vec::new();
            if self.nvidia && self.hw.nvidia_new {
                hardware.push("NVIDIA's driver");
            }
            if self.firmware {
                hardware.push("firmware updates");
            }
            let protection = match (self.secure_boot, self.pin_unlock && self.encrypt) {
                (false, _) => "Secure Boot: off. You can add it later in Ground Control",
                (true, false) if self.hw.setup_mode => "Secure Boot: set up during installation",
                (true, false) => "Secure Boot: finished after the first start",
                (true, true) => "Secure Boot, and a PIN for unlocking, finished after the first start",
            };
            rows.push(go("Protection", protection.into(), Step::Account));
            rows.push(go("Storage", format!("Btrfs with snapshots, and {}", self.swap.words()), Step::Drive));
            rows.push(go("Language and clock", format!("{}, {} clock", self.lang.name, if self.clock12 { "12-hour" } else { "24-hour" }), Step::Region));
            rows.push(go("Keyboard", keys, Step::Keyboard));
            rows.push(go("Hardware", if hardware.is_empty() { "Nothing extra".to_string() } else { format!("After restarting: {}", hardware.join(" and ")) }, Step::Extras));
        }
        column![super::h1("Ready to install"), self.drive_line(), lines(rows)].spacing(18).into()
    }

    pub(super) fn welcome(&self) -> Element<'_, Msg> {
        use crate::style::DISPLAY;
        let main = button(text("Install DiscoveryOS").font(DISPLAY).size(19)).padding([22, 22]).width(Length::Fill).style(style::choice_main).on_press(Msg::Start);
        let explore = button(text("Keep Exploring").font(DISPLAY).size(19)).padding([22, 22]).width(Length::Fill).style(style::choice).on_press(Msg::Leave);
        let mut col = column![
            super::h1("Welcome to DiscoveryOS"),
            super::lede("Nothing changes until you choose Install."),
            Space::with_height(4),
            self.pair(container(main).padding(1.5).width(Length::Fill).style(style::aurora_edge(style::R_M)).into(), explore.into()),
            self.precheck_line(),
        ]
        .spacing(14);
        let say = |words: &'static str, link: &'static str, msg: Msg| row![text(words).size(14).color(TEXT2), button(text(link).size(14)).padding(0).style(style::link).on_press(msg)].spacing(8).wrap();
        // Whoever starts the stick beside a DiscoveryOS that won't start must
        // not meet only a button that installs over it.
        if self.checks_open || self.drives.iter().any(|d| d.detail.contains("Has DiscoveryOS")) {
            col = col.push(say("DiscoveryOS is on this computer and won't start?", "Repair this computer", Msg::Repair));
        }
        if self.checks_open {
            col = col.push(say("Asking for help, or checking this computer first?", "Hardware report", Msg::HwReport));
            col = col.push(super::small("Installing takes about 10 minutes. You can reopen this window any time from Install DiscoveryOS in your apps.", MUTED));
        }
        col.into()
    }

    /// A use case: its switch, what is picked of it, and the rest when opened.
    pub(super) fn use_case<'a>(&'a self, e: &'a discovery_core::catalog::Extra) -> Element<'a, Msg> {
        let on = self.extras.contains(&e.id);
        let open = self.shows(&e.id);
        let n = e.parts.iter().filter(|p| p.fixed || self.parts.contains(&format!("{}/{}", e.id, p.id))).count();
        let (say, color) = if self.has_case(&e.id) {
            ("Set up".to_string(), style::GREEN)
        } else if on && n == 0 {
            ("Nothing picked yet".into(), AMBER)
        } else if on {
            (format!("{n} picked"), MUTED)
        } else if self.suggested.contains(&e.id) {
            ("Suggested".into(), style::soft())
        } else {
            (String::new(), MUTED)
        };
        let id = e.id.clone();
        // What is set up stays: no switch for it, only its parts.
        let flip: Element<'a, Msg> = if self.has_case(&e.id) {
            Space::new(48, 24).into()
        } else {
            keys::press(iced::widget::toggler(on).on_toggle(move |v| Msg::Extra(id.clone(), v)).size(24).style(style::switch))
        };
        let head = self.press(e.name.as_str(), say, color, vec![plus(open), flip], Msg::Open(e.id.clone()));
        if !open {
            return head;
        }
        let mut more = column![text(&e.text).size(14).color(TEXT2)].spacing(12);
        if on {
            more = more.push(fold_body(self, e));
        }
        column![head, under(more)].into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looks;
    use iced::Size;

    /// The pages of one line per thing, as they open and with everything
    /// shown, in the installer and in Change your apps.
    #[test]
    fn they_look_right_at_every_size() {
        let mut out = Vec::new();
        for (name, step, only) in [("welcome", Step::Welcome, false), ("account", Step::Account, false), ("apps", Step::Apps, false), ("use cases", Step::Extras, false), ("review", Step::Review, false), ("change", Step::Apps, true), ("change uses", Step::Extras, true)] {
            for open in [false, true] {
                let mut a = App::new();
                a.demo = true;
                a.drives = crate::probe::demo_drives();
                a.jump_for_preview();
                (a.name, a.user, a.host) = ("Sam Carter".into(), "sam".into(), "sam-computer".into());
                (a.pw, a.pw2) = ("fourrandomwords".into(), "fourrandomwords".into());
                (a.encrypt, a.once, a.secure_boot, a.apps_only, a.step) = (true, true, open, only, step);
                a.cat = 4;
                for id in ["signal", "vlc"] {
                    a.apps.insert(id.into());
                }
                for id in ["games", "ai"] {
                    a.extras.insert(id.into());
                }
                a.parts.insert("ai/local".into());
                if open {
                    (a.checks_open, a.xp_open, a.show_picks, a.show_setup, a.hw_open) = (true, true, true, true, true);
                    let keys: Vec<String> = a.catalog.extras.iter().map(|e| e.id.clone()).chain(a.catalog.apps().map(|x| format!("i:{}", x.id))).collect();
                    a.open.extend(keys);
                    a.open.extend(["lock", "once", "boot", "pin", "drive", "else"].map(|k| format!("i:{k}")));
                }
                for (x, y) in [(1900.0, 1000.0), (1366.0, 700.0), (910.0, 480.0), (683.0, 700.0), (400.0, 620.0)] {
                    a.narrow = x < 680.0;
                    // Tall enough for all of the page.
                    out.extend(looks::faults(&format!("Installer {name}{}", if open { " open" } else { "" }), Size::new(x, f32::max(y, if open { 5200.0 } else { 1500.0 })), a.view()));
                }
            }
        }
        looks::none(out);
    }

    /// Change your apps adds and never removes: what is set up can't be
    /// switched off there, as if it would go.
    #[test]
    fn what_is_set_up_stays_switched_on() {
        let mut a = App::new();
        (a.demo, a.apps_only) = (true, true);
        a.mark_set_up(["ai/local".to_string()].into());
        let _ = a.update(Msg::Extra("ai".into(), false));
        let _ = a.update(Msg::Part("ai/local".into(), false));
        assert!(a.extras.contains("ai") && a.parts.contains("ai/local"));
        let _ = a.update(Msg::Extra("games".into(), true));
        let _ = a.update(Msg::Extra("games".into(), false));
        assert!(!a.extras.contains("games"));
    }

    /// With only the keyboard: Tab goes through every page and comes round
    /// again, and what it is on always shows.
    #[test]
    fn the_keyboard_gets_everywhere() {
        let mut out = Vec::new();
        for want in ["welcome-checks", "region", "keyboard", "keyboard-more", "account", "apps-picked", "drive", "drive-windows", "drive-replace", "drive-manual", "review-windows", "restore", "restore-locked"] {
            let mut a = App::new();
            a.drives = crate::probe::demo_drives();
            a.demo = true;
            a.jump_to(want);
            for (x, y) in [(1366.0, 700.0), (683.0, 384.0)] {
                a.narrow = x < 680.0;
                let (n, bad) = crate::keys::stops(want, Size::new(x, y), a.view());
                println!("{want} {x}: {n}");
                assert!(n >= 3, "{want}: Tab reaches only {n}");
                out.extend(bad);
            }
        }
        looks::none(out);
    }

    /// What can't be undone is said without pressing anything.
    #[test]
    fn what_is_erased_stays_in_sight() {
        let mut a = App::new();
        a.drives = crate::probe::demo_drives();
        a.jump_for_preview();
        a.demo = true;
        (a.step, a.mode) = (Step::Review, None);
        let said = looks::words(Size::new(1366.0, 900.0), a.view());
        assert!(said.iter().any(|w| w == "Everything on it is erased"), "{said:?}");
        a.step = Step::Account;
        a.encrypt = true;
        let said = looks::words(Size::new(1366.0, 900.0), a.view());
        assert!(said.iter().any(|w| w.contains("Can't be recovered")), "{said:?}");
    }
}
