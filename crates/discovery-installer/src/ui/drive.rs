//! The drive step: which drive, what happens to it, and the picture of it
//! shown again on the review step.

use super::{h1, lede, small, App, Msg};
use crate::disk::{self, Disk, DiskPlan, Level, Role, Seg, SegKind, SlotKind, Tag, GIB};
use crate::style::{self, AMBER, soft, BOLD, DISPLAY, GREEN, MUTED, a2, RED, TEAL, TEXT, TEXT2};
use discovery_core::util::human_size;
use crate::keys::{self, button};
use iced::widget::{checkbox, column, container, horizontal_space, pick_list, row, slider, text, text_input, Column, Row, Space};
use iced::{Alignment, Color, Element, Length};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Erase,
    Alongside,
    Free,
    Replace,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Swap {
    Zram,
    File,
    None,
}

impl Swap {
    pub fn code(self) -> &'static str {
        match self {
            Swap::Zram => "zram",
            Swap::File => "file",
            Swap::None => "none",
        }
    }
    pub fn words(self) -> &'static str {
        match self {
            Swap::Zram => "compressed memory",
            Swap::File => "an 8 GB swap file",
            Swap::None => "no swap",
        }
    }
}

fn seg_color(k: SegKind) -> (Color, bool) {
    match k {
        SegKind::Ours => (soft(), false),
        SegKind::Startup => (TEAL, false),
        SegKind::Windows => (a2(), false),
        SegKind::Kept => (MUTED, false),
        SegKind::Going => (RED, false),
        SegKind::Free => (MUTED, true),
    }
}

/// A picture of a drive: one coloured stretch per partition, with a key under it.
pub fn bar<'a>(segs: &[Seg]) -> Element<'a, Msg> {
    let total: u64 = segs.iter().map(|s| s.size).sum::<u64>().max(1);
    let mut line = Row::new().spacing(3).height(22);
    let mut key = Row::new().spacing(14);
    for s in segs {
        // Small partitions still get a sliver wide enough to see.
        let share = ((s.size as u128 * 1000 / total as u128) as u16).max(14);
        let (color, hollow) = seg_color(s.kind);
        line = line.push(container(Space::new(Length::Fill, Length::Fill)).width(Length::FillPortion(share)).style(style::seg(color, hollow)));
        if s.size >= total / 200 || matches!(s.kind, SegKind::Ours | SegKind::Startup) {
            key = key.push(
                row![
                    container(Space::new(10, 10)).style(style::seg(color, hollow)),
                    text(format!("{} {}", s.label, human_size(s.size))).size(12.5).color(TEXT2)
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
    }
    column![line, key.wrap()].spacing(7).into()
}

/// The line under the choices on a drive that holds another Linux system.
/// More options is only pointed to when it has a way to keep that system.
fn linux_note(name: &str, other_ways: bool) -> String {
    let keep = if other_ways { "look under More options" } else { "use another drive" };
    format!("Installing next to {name} isn't possible yet. To keep it, {keep}.")
}

impl App {
    /// What was read from the drive that is picked.
    pub(super) fn disk(&self) -> Option<&Disk> {
        self.drive.and_then(|i| self.disks.get(&i))
    }

    /// The Windows partition and how much room DiscoveryOS could be given next to it.
    fn windows_range(&self) -> Option<(u32, u64, u64)> {
        let p = self.disk()?.windows_part()?;
        let (least, most) = disk::alongside_range(p)?;
        Some((p.number, least, most))
    }

    pub(super) fn plan(&self) -> Option<DiskPlan> {
        let d = self.disk();
        match self.mode? {
            Mode::Erase => Some(DiskPlan::erase()),
            Mode::Alongside => {
                let (number, _, _) = self.windows_range()?;
                disk::plan_alongside(d?, number, self.room_gb as u64 * GIB)
            }
            Mode::Free => disk::plan_free(d?),
            Mode::Replace => disk::plan_replace(d?, self.replace?),
            Mode::Manual => self.manual.ready().then(|| self.manual.plan()),
        }
    }

    /// Why the drive step cannot be left yet, if anything.
    pub(super) fn drive_problem(&self) -> Option<&'static str> {
        if self.drive.is_none() {
            return Some("Pick a drive to continue.");
        }
        if self.drive.and_then(|i| self.drives.get(i)).is_some_and(|d| self.has_the_backup(d)) {
            return Some("That drive holds the backup you are bringing back. Pick another.");
        }
        if self.probing.is_some() {
            return Some("Still looking at what is on that drive. One moment.");
        }
        let Some(mode) = self.mode else { return Some("Choose what should happen to the drive.") };
        if self.plan().is_none() {
            return Some(match mode {
                Mode::Replace => "Pick the part of the drive to replace.",
                Mode::Manual => "Finish setting up the partitions: the list under the table shows what is missing.",
                _ => "That choice is not possible on this drive. Pick another.",
            });
        }
        if mode != Mode::Erase && self.disk().map(|d| d.has_bitlocker()).unwrap_or(false) && !self.bitlocker_ok {
            return Some("Tick the box about your BitLocker recovery key to continue.");
        }
        None
    }

    /// Called when a drive has been read: offer what fits it.
    pub(super) fn drive_read(&mut self) {
        self.mode = None;
        self.replace = None;
        self.bitlocker_ok = false;
        self.man_sizes.clear();
        let Some(d) = self.disk().cloned() else {
            // Nothing could be read, so the only safe offer is the plain one.
            self.mode = Some(Mode::Erase);
            return;
        };
        self.manual = disk::Manual::from_disk(&d);
        if let Some((_, least, most)) = self.windows_range() {
            // Start with half of what Windows can spare.
            self.room_gb = ((most / 2).clamp(least, most) / GIB) as u32;
        }
        // With nothing worth keeping there is only one thing to do.
        if self.choices().len() == 1 && self.more_choices().is_empty() && d.parts.is_empty() {
            self.mode = Some(Mode::Erase);
        }
    }

    /// The choices that apply to the drive: (mode, title, what it means, chip, why not).
    /// The first two (erase, or next to Windows) are shown up front; the rest
    /// are under More options.
    fn choices(&self) -> Vec<(Mode, String, String, &'static str, String)> {
        let mut out = vec![(Mode::Erase, "Erase this drive and use all of it".to_string(), "Everything on it now is removed.".to_string(), "Simplest", String::new())];
        let Some(d) = self.disk() else { return out };
        if d.table != "gpt" {
            return out;
        }
        if let Some(w) = d.windows_part() {
            let name = d.windows_name();
            let why = if w.bitlocker() && disk::plan_free(d).is_some() {
                // Room was already made from inside Windows: say where to go, not how to make it.
                format!("{name} on this drive is locked with BitLocker, so it cannot be made smaller from here. This drive already has unused space: pick \u{201c}Use the unused space on this drive\u{201d} under More options.")
            } else if w.bitlocker() {
                format!("{name} on this drive is locked with BitLocker, so it can only be made smaller from inside Windows. In Windows, open Disk Management, right-click the Windows drive, choose Shrink Volume and free at least 30 GB. Then come back: a choice to use that space appears under More options.")
            } else if !w.problem.is_empty() {
                w.problem.clone()
            } else if self.windows_range().is_none() {
                format!("{name} is using too much of this drive to make room for DiscoveryOS. Free up space in Windows first, or pick another choice.")
            } else {
                String::new()
            };
            out.push((Mode::Alongside, format!("Install next to {name}"), format!("{name} is made smaller and both stay. You pick which one starts."), "Keeps Windows", why));
        }
        out
    }

    /// The other ways to use the drive, under More options.
    fn more_choices(&self) -> Vec<(Mode, String, String, &'static str, String)> {
        let mut out = Vec::new();
        let Some(d) = self.disk() else { return out };
        if d.table != "gpt" {
            return out;
        }
        if let Some(p) = disk::plan_free(d) {
            let size = p.create.iter().map(|c| c.size).sum();
            out.push((Mode::Free, "Use the unused space on this drive".to_string(), format!("{} of this drive is not in use. Nothing that is there now is touched.", human_size(size)), "Keeps everything", String::new()));
        }
        let data = d.replaceable();
        if data.len() >= 2 && data.iter().any(|p| disk::plan_replace(d, p.number).is_some()) {
            out.push((Mode::Replace, "Replace one part of this drive".to_string(), "One partition is erased for DiscoveryOS. The others stay.".to_string(), "Keeps the rest", String::new()));
        }
        out
    }

    /// One choice of what happens to the drive, with what opens under it.
    fn choice_rows<'a>(&'a self, col: Column<'a, Msg>, list: Vec<(Mode, String, String, &'static str, String)>) -> Column<'a, Msg> {
        let mut col = col;
        for (mode, title, body, chip, why_not) in list {
            let on = self.mode == Some(mode);
            let possible = why_not.is_empty();
            let head = row![
                column![text(title).font(BOLD).size(15.5).color(if possible { TEXT } else { MUTED }), text(body).size(14).color(if possible { TEXT2 } else { MUTED })].spacing(2).width(Length::Fill),
                container(text(chip).font(BOLD).size(12.5)).padding([3, 10]).style(if mode == Mode::Erase { style::chip_hint } else { style::chip_safe })
            ]
            .spacing(14)
            .align_y(Alignment::Center);
            let mut b = button(head).padding([14, 20]).width(Length::Fill).style(style::row_card(on));
            if possible {
                b = b.on_press(Msg::Mode(mode));
            }
            col = col.push(b);
            if !possible {
                col = col.push(container(text(why_not).size(14)).padding(12).width(Length::Fill).style(style::warn));
            }
            if on && mode == Mode::Erase {
                // One calm line, only when there is something to lose.
                if self.disk().is_none() && self.probing.is_none() {
                    // Unreadable is not the same as empty: say so before anything is erased.
                    col = col.push(container(text("What is on this drive could not be read. Erasing removes everything on it, including any system or files it holds.").size(14.5)).padding([12, 16]).width(Length::Fill).style(style::warn));
                } else if let Some(d) = self.disk().filter(|d| !d.parts.is_empty()) {
                    let systems = d.systems();
                    let what = if systems.is_empty() { "every file on this drive".to_string() } else { format!("{} and every file on this drive", systems.join(" and ")) };
                    col = col.push(container(text(format!("This removes {what}. Copy anything you want to keep first.")).size(14.5)).padding([12, 16]).width(Length::Fill).style(style::inset));
                }
            } else if on {
                if let Some(detail) = self.mode_detail(mode) {
                    col = col.push(container(detail).padding(16).width(Length::Fill).style(style::inset));
                }
            }
        }
        col
    }

    fn drive_chip(&self, selected: bool) -> (&'static str, fn(&iced::Theme) -> container::Style) {
        if !selected {
            return ("Stays as it is", style::chip_safe);
        }
        match self.mode {
            Some(Mode::Erase) => ("Will be erased", style::chip_erase),
            Some(Mode::Alongside) | Some(Mode::Free) => ("Will be shared", style::chip_hint),
            Some(Mode::Replace) => ("One part replaced", style::chip_erase),
            Some(Mode::Manual) => ("Your changes", style::chip_hint),
            None => ("Picked", style::chip_hint),
        }
    }

    pub(super) fn drive_step(&self) -> Element<'_, Msg> {
        let mut list = Column::new().spacing(20);
        for (i, d) in self.drives.iter().enumerate() {
            let selected = self.drive == Some(i);
            let backup = self.backup_words(d);
            let usable = d.usable && !self.has_the_backup(d);
            let mut line = Row::new().spacing(14).align_y(Alignment::Center).push(
                column![text(&d.title).font(DISPLAY).size(18), text(match backup { Some(b) => format!("{} {b}", d.detail), None => d.detail.clone() }).size(14).color(if usable { TEXT2 } else { MUTED })].spacing(2).width(Length::Fill),
            );
            if d.usable && self.drive.is_some() {
                let (label, st) = self.drive_chip(selected);
                line = line.push(container(text(label).font(BOLD).size(13)).padding([4, 11]).style(st));
            }
            let mut b = button(line).padding([14, 20]).width(Length::Fill).style(style::row_card(selected));
            if usable {
                b = b.on_press(Msg::Drive(i));
            }
            list = list.push(b);
        }
        let mut col = column![h1("Choose a drive for DiscoveryOS"), lede("Pick the drive first. Your other drives are left exactly as they are."), list].spacing(14);
        if self.drives.iter().all(|d| !d.usable || self.has_the_backup(d)) {
            return col.push(container(text("No drive that DiscoveryOS can use was found in this computer.").size(14.5)).padding(12).style(style::warn)).into();
        }
        let Some(drive) = self.drive.and_then(|i| self.drives.get(i)) else {
            if self.strict_drive {
                col = col.push(container(text("Pick a drive to continue.").size(14.5)).padding(12).style(style::warn));
            }
            return col.into();
        };
        if self.probing.is_some() {
            return col.push(container(text("Looking at what is on that drive\u{2026}").size(14.5).color(TEXT2)).padding(12)).into();
        }

        // What should happen to it.
        let question = format!("What should happen to the {}?", super::lower_first(drive.title.split(',').next().unwrap_or("drive")));
        col = col.push(Space::with_height(2)).push(text(question).font(DISPLAY).size(20));
        col = self.choice_rows(col, self.choices());
        if let Some(d) = self.disk() {
            if let (Some(name), None) = (d.linux_name(), d.windows_part()) {
                col = col.push(small(linux_note(&name, !self.more_choices().is_empty()), MUTED));
            }
        }

        // Everything advanced sits behind one link.
        col = col.push(
            button(text(if self.more { "Hide more options" } else { "More options" }).size(14.5)).padding(0).style(style::link).on_press(Msg::More),
        );
        if self.more {
            col = col.push(crate::fx::lined(container(self.more_options()).padding(20).width(Length::Fill).style(style::card), style::R_S));
        }
        if self.strict_drive {
            if let Some(p) = self.drive_problem() {
                col = col.push(container(text(p).size(14.5)).padding(12).width(Length::Fill).style(style::warn));
            }
        }
        col.into()
    }

    /// The extra questions under the choice that is picked.
    fn mode_detail(&self, mode: Mode) -> Option<Element<'_, Msg>> {
        let d = self.disk()?;
        let mut col = Column::new().spacing(12);
        match mode {
            Mode::Erase => return None,
            Mode::Alongside => {
                let (number, least, most) = self.windows_range()?;
                let w = d.part(number)?;
                let (lo, hi) = ((least / GIB) as u32, (most / GIB) as u32);
                let room = self.room_gb.clamp(lo, hi);
                let windows_after = w.size.saturating_sub(room as u64 * GIB);
                col = col.push(text("How much room should DiscoveryOS get?").font(BOLD).size(14.5));
                let step = ((hi - lo) / 40).max(1);
                col = col.push(keys::turn(slider(lo..=hi, room, Msg::Room), Some(Msg::Room(room.saturating_sub(step).max(lo))), Some(Msg::Room((room + step).min(hi)))));
                col = col.push(
                    row![
                        text(format!("Windows keeps {}", human_size(windows_after))).size(14).color(a2()),
                        horizontal_space(),
                        text(format!("DiscoveryOS gets {}", human_size(room as u64 * GIB))).size(14).color(soft())
                    ]
                    .wrap(),
                );
                if let Some(p) = self.plan() {
                    col = col.push(bar(&disk::bar_after(d, &p)));
                }
                col = col.push(small(
                    format!("Windows is using {} and always keeps at least 25 GB free. It checks its drive once the next time it starts, which is normal.", human_size(w.ntfs_min)),
                    MUTED,
                ));
                col = col.push(small("DiscoveryOS gets its own startup partition, so nothing Windows starts from is changed. To pick which one starts, use your computer's startup menu, or \u{201c}Restart into Windows\u{201d} in your apps.", MUTED));
            }
            Mode::Free => {
                let p = disk::plan_free(d)?;
                col = col.push(bar(&disk::bar_after(d, &p)));
                col = col.push(small("DiscoveryOS gets its own startup partition in that space, so nothing other systems start from is changed.", MUTED));
            }
            Mode::Replace => {
                col = col.push(text("Which part should DiscoveryOS replace?").font(BOLD).size(14.5));
                for p in d.replaceable() {
                    let fits = disk::plan_replace(d, p.number).is_some();
                    let on = self.replace == Some(p.number);
                    let label = row![
                        text(p.what()).size(14.5).color(if fits { TEXT } else { MUTED }).width(Length::Fill),
                        text(if fits { human_size(p.size) } else { format!("{}, too small (25 GB needed)", human_size(p.size)) }).size(13.5).color(MUTED)
                    ]
                    .spacing(10);
                    let mut b = button(label).padding([9, 12]).width(Length::Fill).style(style::result_row(on));
                    if fits {
                        b = b.on_press(Msg::Replace(p.number));
                    }
                    col = col.push(b);
                }
                if let Some(p) = self.plan() {
                    col = col.push(bar(&disk::bar_after(d, &p)));
                }
            }
            Mode::Manual => return None,
        }
        if d.has_bitlocker() {
            col = col.push(self.bitlocker_box());
        }
        Some(col.into())
    }

    /// The tick asked for before anything but a full erase on a drive with BitLocker.
    fn bitlocker_box(&self) -> Element<'_, Msg> {
        container(
            column![
                text("This drive uses BitLocker. After the startup setup changes, Windows may ask for your BitLocker recovery key the next time it starts.").size(14),
                keys::press(checkbox("I have my recovery key, or I've turned BitLocker off", self.bitlocker_ok).on_toggle(Msg::BitlockerOk).size(18).spacing(10).text_size(14.5).style(style::tick))
            ]
            .spacing(8),
        )
        .padding(12)
        .width(Length::Fill)
        .style(style::warn)
        .into()
    }

    fn more_options(&self) -> Element<'_, Msg> {
        let chip = |label: &'static str, on: bool, msg: Msg| button(text(label).font(style::pick_font(on)).size(14.5)).padding([8, 14]).style(style::pick(on)).on_press(msg);
        let mut col = Column::new().spacing(14);
        let others = self.more_choices();
        if !others.is_empty() {
            col = col.push(text("Other ways to use this drive").font(BOLD).size(14.5));
            col = self.choice_rows(col, others);
            col = col.push(container(Space::with_height(1)).width(Length::Fill).style(style::line));
        }

        // Swap.
        col = col.push(
            column![
                text("Extra memory when the computer runs short (swap)").font(BOLD).size(14.5),
                row![
                    chip("Compressed memory (recommended)", self.swap == Swap::Zram, Msg::Swap(Swap::Zram)),
                    chip("Swap file, 8 GB", self.swap == Swap::File, Msg::Swap(Swap::File)),
                    chip("None", self.swap == Swap::None, Msg::Swap(Swap::None))
                ]
                .spacing(8)
                .wrap(),
                small(
                    match self.swap {
                        Swap::Zram => "Squeezes memory instead of writing to the drive. Fast, and right for nearly everyone.",
                        Swap::File => "Writes to the drive when memory fills up. Slower, but it holds more.",
                        Swap::None => "Programs may be closed when memory runs out.",
                    },
                    MUTED
                )
            ]
            .spacing(8),
        );
        col = col.push(small("DiscoveryOS always uses the Btrfs format for its own partition: updates that cannot break the computer, going back, and earlier copies of your files all depend on it. The drive lock is on the next step.", MUTED));
        col = col.push(container(Space::with_height(1)).width(Length::Fill).style(style::line));

        // Partitions by hand.
        let on = self.mode == Some(Mode::Manual);
        let gpt = self.disk().map(|d| d.table == "gpt").unwrap_or(false);
        let head = row![
            column![
                text("Set up partitions yourself").font(BOLD).size(15),
                text(if gpt { "Choose exactly which partition does what. Nothing is written until you press Install on the last step." } else { "This drive has no modern partition table yet, so it can only be erased as a whole." })
                    .size(14)
                    .color(TEXT2)
            ]
            .spacing(2)
            .width(Length::Fill),
            container(text("For experienced users").font(BOLD).size(12.5)).padding([3, 10]).style(style::word_tag(AMBER))
        ]
        .spacing(14)
        .align_y(Alignment::Center);
        let mut b = button(head).padding([12, 14]).width(Length::Fill).style(style::row_card(on));
        if gpt {
            b = b.on_press(Msg::Mode(Mode::Manual));
        }
        col = col.push(b);
        if on {
            col = col.push(self.manual_table());
        }
        col.into()
    }

    fn manual_table(&self) -> Element<'_, Msg> {
        let Some(d) = self.disk() else { return Space::with_height(0).into() };
        let mut col = Column::new().spacing(10);
        col = col.push(bar(&disk::bar_after(d, &self.manual.plan())));
        let mut table = Column::new().spacing(6);
        for (i, s) in self.manual.slots.iter().enumerate() {
            let size = human_size(s.size);
            let line: Element<'_, Msg> = match &s.kind {
                SlotKind::Free => row![
                    text(format!("Unused space, {size}")).size(14.5).color(MUTED).width(Length::Fill),
                    button(text("New partition").size(14)).padding([7, 12]).style(style::plain).on_press(Msg::ManCreate(i))
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .into(),
                SlotKind::Existing(p) => {
                    let mut r = Row::new().spacing(10).align_y(Alignment::Center).push(
                        column![text(p.what()).size(14.5), text(format!("{size}, partition {}", p.number)).size(12.5).color(MUTED)].spacing(1).width(Length::Fill),
                    );
                    if s.role == Role::Esp {
                        r = r.push(keys::press(checkbox("Erase", s.erase).on_toggle(move |v| Msg::ManErase(i, v)).size(17).spacing(7).text_size(14).style(style::tick)));
                    } else if s.role == Role::Root {
                        r = r.push(text("Erased").size(13.5).color(RED));
                    }
                    r = r.push(role_list(i, s.role));
                    r = r.push(button(text("Delete").size(14)).padding([7, 12]).style(style::plain).on_press(Msg::ManDelete(i)));
                    r.into()
                }
                SlotKind::New => {
                    let typed = self.man_sizes.get(&s.start).cloned().unwrap_or_else(|| format!("{:.0}", s.size as f64 / 1.0e9));
                    row![
                        column![text("New partition").size(14.5).color(GREEN), text(size).size(12.5).color(MUTED)].spacing(1).width(Length::Fill),
                        text_input("GB", &typed).on_input(move |t| Msg::ManSize(i, t)).padding(8).size(14).width(70).style(style::input),
                        text("GB").size(13.5).color(MUTED),
                        role_list(i, s.role),
                        button(text("Remove").size(14)).padding([7, 12]).style(style::plain).on_press(Msg::ManDelete(i))
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center)
                    .into()
                }
            };
            table = table.push(container(line).padding([8, 12]).width(Length::Fill).style(style::inset));
        }
        col = col.push(table);
        let mut checks = Column::new().spacing(5);
        for (level, words) in self.manual.checks() {
            let (mark, color) = match level {
                Level::Good => ("\u{2713}", GREEN),
                Level::Warn => ("!", AMBER),
                Level::Bad => ("\u{2715}", RED),
            };
            checks = checks.push(row![text(mark).font(style::SYMBOL_BOLD).size(14).color(color).width(16), text(words).size(14).color(if level == Level::Bad { RED } else { TEXT2 })].spacing(8));
        }
        col = col.push(checks);
        // The drive step waits for this tick here too, so it has to be shown here too.
        if d.has_bitlocker() {
            col = col.push(self.bitlocker_box());
        }
        col = col.push(small("The USB stick you started from is never listed. DiscoveryOS and the startup partition are the only two that are needed.", MUTED));
        col = col.push(
            row![
                button(text("Open Disks").size(14)).padding([8, 14]).style(style::plain).on_press(Msg::OpenDisks),
                button(text("Read the drive again").size(14)).padding([8, 14]).style(style::plain).on_press(Msg::Rescan),
                button(text("Start over").size(14)).padding([8, 14]).style(style::plain).on_press(Msg::ManReset)
            ]
            .spacing(8)
            .wrap(),
        );
        col.into()
    }

    /// The label of the last button, and whether it is the red kind.
    pub(super) fn install_button(&self) -> (&'static str, bool) {
        let erases = self.disk().zip(self.plan()).map(|(d, p)| disk::lines(d, &p).iter().any(|l| l.0 == Tag::Erase)).unwrap_or(true);
        match self.mode {
            Some(Mode::Alongside) => ("Resize and install", false),
            Some(Mode::Free) => ("Install in the unused space", false),
            Some(Mode::Replace) => ("Replace and install", true),
            Some(Mode::Manual) => ("Apply changes and install", erases),
            _ => ("Erase drive and install", true),
        }
    }

    /// The drive part of the review step: before, after, and what changes.
    /// The drive's name is left out under a line that has it.
    pub(super) fn drive_review(&self, named: bool) -> Element<'_, Msg> {
        let title = self.drive.and_then(|i| self.drives.get(i)).map(|d| d.title.clone()).unwrap_or_default();
        let plan = self.plan().unwrap_or_else(DiskPlan::erase);
        let change = button(text("Change").size(14)).padding(0).style(style::link).on_press(Msg::Goto(super::Step::Drive));
        let mut col = Column::new().spacing(12).push(row![text(if named { title } else { String::new() }).font(DISPLAY).size(18), horizontal_space(), change].align_y(Alignment::Center));
        let made_up;
        let d = match self.disk() {
            Some(d) => d,
            None => {
                // Nothing could be read from the drive: describe the erase in words only.
                made_up = Disk::default();
                &made_up
            }
        };
        if d.size > 0 {
            col = col.push(column![text("Now").size(13).color(MUTED), bar(&disk::bar_now(d, &plan))].spacing(5));
            col = col.push(column![text("After").size(13).color(MUTED), bar(&disk::bar_after(d, &plan))].spacing(5));
        }
        let mut lines = Column::new().spacing(7);
        for (tag, words) in disk::lines(d, &plan) {
            let color = match tag {
                Tag::Erase => RED,
                Tag::Shrink => AMBER,
                Tag::Add => soft(),
                Tag::Keep => GREEN,
            };
            lines = lines.push(
                row![container(text(tag.word()).font(BOLD).size(12.5)).padding([2, 9]).width(66).style(style::word_tag(color)), text(words).size(14.5).width(Length::Fill)]
                    .spacing(10)
                    .align_y(Alignment::Center),
            );
        }
        let others = self.drives.iter().enumerate().filter(|(i, d)| Some(*i) != self.drive && d.usable).count();
        if others > 0 {
            lines = lines.push(
                row![
                    container(text("Keep").font(BOLD).size(12.5)).padding([2, 9]).width(66).style(style::word_tag(GREEN)),
                    text(if others == 1 { "Your other drive, exactly as it is".to_string() } else { format!("Your {others} other drives, exactly as they are") }).size(14.5)
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        col.push(lines).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window with its made-up drives: Windows on the first, files on the second.
    fn app() -> App {
        let mut a = App::new();
        a.demo = true;
        a.drives = crate::probe::demo_drives();
        a.disks.clear();
        for i in 0..2 {
            let d = disk::demo_disk(&a.drives[i].path, a.drives[i].size, i == 0);
            a.disks.insert(i, d);
        }
        a.drive = None;
        a.mode = None;
        a
    }

    #[test]
    fn why_the_drive_step_cannot_be_left() {
        let mut a = app();
        assert_eq!(a.drive_problem(), Some("Pick a drive to continue."));
        let _ = a.update(Msg::Drive(0));
        assert_eq!(a.drive_problem(), Some("Choose what should happen to the drive."));
        a.probing = Some(0);
        assert!(a.drive_problem().unwrap().starts_with("Still looking"));
        a.probing = None;
        for mode in [Mode::Erase, Mode::Alongside, Mode::Free] {
            let _ = a.update(Msg::Mode(mode));
            assert_eq!(a.drive_problem(), None, "{mode:?}");
        }
        // Replace waits for a partition; by hand waits for the two that are needed.
        let _ = a.update(Msg::Mode(Mode::Replace));
        assert_eq!(a.drive_problem(), Some("Pick the part of the drive to replace."));
        let _ = a.update(Msg::Replace(4));
        assert_eq!(a.drive_problem(), None);
        let _ = a.update(Msg::Mode(Mode::Manual));
        assert!(a.drive_problem().unwrap().starts_with("Finish setting up the partitions"));
        // A drive of files with no room left has no unused space to install into.
        let _ = a.update(Msg::Drive(1));
        let _ = a.update(Msg::Mode(Mode::Free));
        assert_eq!(a.drive_problem(), Some("That choice is not possible on this drive. Pick another."));
    }

    #[test]
    fn bitlocker_asks_for_its_tick_unless_everything_is_erased() {
        let mut a = app();
        let _ = a.update(Msg::Drive(0));
        // The second Windows partition is locked; the first can still be made smaller.
        a.disks.get_mut(&0).unwrap().parts[3].fstype = "BitLocker".into();
        let _ = a.update(Msg::Mode(Mode::Alongside));
        assert_eq!(a.drive_problem(), Some("Tick the box about your BitLocker recovery key to continue."));
        let _ = a.update(Msg::BitlockerOk(true));
        assert_eq!(a.drive_problem(), None);
        let _ = a.update(Msg::BitlockerOk(false));
        let _ = a.update(Msg::Mode(Mode::Erase));
        assert_eq!(a.drive_problem(), None, "nothing of Windows is left to ask about");
    }

    #[test]
    fn bitlocker_by_hand_has_a_box_to_tick() {
        let mut a = app();
        let _ = a.update(Msg::Drive(0));
        a.disks.get_mut(&0).unwrap().parts[3].fstype = "BitLocker".into();
        let _ = a.update(Msg::More);
        let _ = a.update(Msg::Mode(Mode::Manual));
        // Startup and DiscoveryOS in the unused space: everything by hand is in order.
        let free = a.manual.slots.iter().position(|s| s.kind == SlotKind::Free).unwrap();
        a.manual.create(free, 2 * GIB);
        a.manual.set_role(free, Role::Esp);
        let free = a.manual.slots.iter().position(|s| s.kind == SlotKind::Free).unwrap();
        let _ = a.update(Msg::ManCreate(free));
        a.manual.set_role(free, Role::Root);
        assert!(a.manual.ready(), "{:?}", a.manual.checks());
        // What is left is the tick, which this screen now shows (it used to be asked for and never shown).
        assert_eq!(a.drive_problem(), Some("Tick the box about your BitLocker recovery key to continue."));
        let _ = a.drive_step();
        let _ = a.update(Msg::BitlockerOk(true));
        assert_eq!(a.drive_problem(), None);
    }

    #[test]
    fn locked_windows_with_room_already_made_points_to_it() {
        let mut a = app();
        let _ = a.update(Msg::Drive(0));
        let d = a.disks.get_mut(&0).unwrap();
        d.parts[2].fstype = "BitLocker".into();
        let why = |a: &App| a.choices()[1].4.clone();
        assert!(why(&a).contains("already has unused space") && !why(&a).contains("Shrink Volume"), "{}", why(&a));
        // With no unused space yet, it says how to make some, with a margin over the 25 GiB that is needed.
        let d = a.disks.get_mut(&0).unwrap();
        d.parts[3].size = d.parts[4].start - d.parts[3].start;
        assert!(disk::plan_free(d).is_none());
        assert!(why(&a).contains("Shrink Volume and free at least 30 GB"), "{}", why(&a));
    }

    #[test]
    fn a_drive_that_could_not_be_read_can_only_be_erased() {
        let mut a = app();
        a.drive = Some(1);
        let _ = a.update(Msg::Probed(1, None));
        assert_eq!(a.mode, Some(Mode::Erase));
        assert_eq!(a.drive_problem(), None);
        assert_eq!(a.install_button(), ("Erase drive and install", true));
    }

    #[test]
    fn a_typed_size_goes_with_its_partition() {
        let mut a = app();
        let _ = a.update(Msg::Drive(0));
        let _ = a.update(Msg::Mode(Mode::Manual));
        let free = a.manual.slots.iter().position(|s| s.kind == SlotKind::Free).unwrap();
        let (start, whole) = (a.manual.slots[free].start, a.manual.slots[free].size);
        let _ = a.update(Msg::ManCreate(free));
        let _ = a.update(Msg::ManSize(free, "20".into()));
        assert_eq!(a.manual.slots[free].size, disk::down(20_000_000_000));
        // Text that is not a size changes nothing.
        let _ = a.update(Msg::ManSize(free, "lots".into()));
        assert_eq!(a.manual.slots[free].size, disk::down(20_000_000_000));
        // More than there is room for stops at the room there is.
        let _ = a.update(Msg::ManSize(free, "99999".into()));
        assert_eq!(a.manual.slots[free].size, whole);
        // Taken back and made again: the box starts from the new partition's own size.
        let _ = a.update(Msg::ManDelete(free));
        let _ = a.update(Msg::ManCreate(free));
        assert_eq!(a.manual.slots[free].start, start);
        assert_eq!(a.man_sizes.get(&start), None);
    }

    #[test]
    fn another_linux_is_only_sent_to_more_options_when_they_help() {
        assert_eq!(linux_note("Fedora Linux", true), "Installing next to Fedora Linux isn't possible yet. To keep it, look under More options.");
        assert_eq!(linux_note("Ubuntu", false), "Installing next to Ubuntu isn't possible yet. To keep it, use another drive.");
        // One Linux partition filling the drive: nothing under More options keeps it.
        let mut a = app();
        let _ = a.update(Msg::Drive(1));
        assert!(a.more_choices().is_empty());
    }
}

/// What a partition is for.
fn role_list<'a>(i: usize, now: Role) -> Element<'a, Msg> {
    let (before, next) = keys::beside(&Role::ALL, &now);
    let list = pick_list(Role::ALL, Some(now), move |role| Msg::ManRole(i, role)).padding(8).text_size(14.0).width(170).style(style::select).menu_style(style::dropdown);
    keys::turn(list, before.map(|r| Msg::ManRole(i, r)), next.map(|r| Msg::ManRole(i, r)))
}
