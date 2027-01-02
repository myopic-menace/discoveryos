//! Settings › Models: one slim list, the person's own first, then what can be
//! had, by how it runs on this computer.

use super::*;
use cosmic::iced::widget::{column, row};

/// "Thinks": COSMIC has no light bulb of its own.
const BULB: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#232323" d="M8 1a5 5 0 0 0-3 9c.6.5 1 1 1 1.700V12h4v-.3c0-.7.4-1.200 1-1.700a5 5 0 0 0-3-9zm0 1.500a3.500 3.500 0 0 1 2.100 6.300c-.7.5-1.200 1.100-1.400 1.700H7.300c-.2-.6-.7-1.200-1.400-1.700A3.500 3.500 0 0 1 8 2.500zM6 13h4v1a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1z"/></svg>"##;

/// How a model runs on this computer.
#[derive(Clone, Copy, PartialEq)]
enum Fit {
    Quick,
    Slower,
    TooBig,
}

/// One row of the list.
struct Line {
    id: String,
    name: String,
    /// What it is good at, in a few words, and in full.
    line: String,
    about: String,
    /// Thinks, uses tools, sees pictures.
    can: [bool; 3],
    bytes: u64,
    experts: bool,
}

impl App {
    fn fit(&self, bytes: u64) -> Fit {
        if self.room == 0 || bytes <= self.room {
            Fit::Quick
        } else if bytes <= self.run_room.max(self.room * 2) {
            Fit::Slower
        } else {
            Fit::TooBig
        }
    }

    fn runs(&self, l: &Line) -> &'static str {
        match self.fit(l.bytes) {
            Fit::Quick => "Quick on this computer.",
            Fit::Slower if l.bytes >= ai::BIG_BRAIN => "Runs mostly from memory: a few words a second.",
            Fit::Slower if l.experts => "Runs partly from memory here, still fairly quick: only a small part of it works on each word.",
            Fit::Slower => "Runs partly from memory here, so it's slower.",
            Fit::TooBig => "Bigger than this computer's memory, so it may not run.",
        }
    }

    pub(super) fn models_part(&self) -> Element<'_, Msg> {
        let offers = ai::offers();
        let mut c = Column::new().spacing(20);
        let q = self.pull_name.trim().to_lowercase();
        let wanted = |kind: Option<&str>, words: &str| (self.model_filter.is_empty() || kind == Some(self.model_filter)) && (q.is_empty() || words.to_lowercase().contains(&q));
        let of = |id: &str| offers.iter().find(|o| o.id == id || format!("{}:latest", o.id) == id);
        // The person's own, also those that aren't on the list.
        let locals: Vec<&Model> = self.models.iter().filter(|m| !m.online).collect();
        let yours: Vec<Line> = locals
            .iter()
            .filter(|m| wanted(of(&m.id).map(|o| o.kind.as_str()), &format!("{} {} {}", m.id, m.label(), of(&m.id).map(|o| o.about.as_str()).unwrap_or(""))))
            .map(|m| Line {
                id: m.id.clone(),
                name: m.label(),
                line: of(&m.id).map(|o| o.short()).unwrap_or_else(|| m.about().split(',').next().unwrap_or_default().to_string()),
                about: of(&m.id).map(|o| o.about.clone()).unwrap_or_else(|| m.about()),
                can: [m.think, m.tools, m.vision],
                bytes: m.bytes,
                experts: m.experts,
            })
            .collect();
        let mut more: Vec<Line> = offers
            .iter()
            .filter(|o| !locals.iter().any(|m| of(&m.id).is_some_and(|x| x.id == o.id)) && wanted(Some(o.kind.as_str()), &format!("{} {} {}", o.id, o.name, o.about)))
            .map(|o| Line { id: o.id.clone(), name: o.name.clone(), line: o.short(), about: o.about.clone(), can: o.can(), bytes: (o.gb * 1e9) as u64, experts: o.experts })
            .collect();
        more.sort_by_key(|l| std::cmp::Reverse(l.bytes));
        let nothing = yours.is_empty() && more.is_empty();

        // Enter fetches a name that isn't on the list; one that is has its own button.
        let typed = self.pull_name.trim().to_string();
        let can_manage = self.pulling.is_none() && self.pull_dropping.is_none() && self.moving.is_none();
        let fetch = (!typed.is_empty() && can_manage && (nothing || (typed.contains(':') && !offers.iter().any(|o| o.id == typed)))).then(|| Msg::Pull(typed.clone()));
        let find = text_input::search_input("Search models", &self.pull_name).size(px(14.0)).width(Length::Fill).on_input(Msg::PullName).on_submit_maybe(fetch.clone().map(|m| move |_: String| m.clone()));
        let kinds: Vec<&str> = KINDS.iter().map(|k| if k.0.is_empty() { "All kinds" } else { k.1 }).collect();
        let kind = KINDS.iter().position(|k| k.0 == self.model_filter);
        c = c.push(row![ui::named("pull-name", find), ui::choose(kinds, kind, |i| Msg::ModelFilter(KINDS[i].0))].spacing(8).align_y(Alignment::Center));

        if let Some((id, done, total, stop)) = &self.pulling {
            let part = if *total > 0 { *done as f32 / *total as f32 } else { 0.0 };
            let name = of(id).map(|o| o.name.clone()).unwrap_or_else(|| id.clone());
            let pausing = stop.load(Ordering::Relaxed);
            let how = if pausing { "Pausing\u{2026}".into() } else if *total > 0 && self.narrow() { format!("{:.0}%", part * 100.0) } else if *total > 0 { format!("{} of {}", gb(*done), gb(*total)) } else { "Starting\u{2026}".into() };
            c = c.push(section("Downloading", vec![Item::Row(
                row![column![row![ui::one_line(body(name)).width(Length::Fill), small(how)].spacing(12).align_y(Alignment::Center), meter(part)].spacing(8).width(Length::Fill), icon_btn("media-playback-pause-symbolic", "Pause", false, (!pausing).then_some(Msg::PullPause))].spacing(16).align_y(Alignment::Center).into(),
            )]));
            if self.place.missing.is_some() {
                c = c.push(body("The drive it goes to isn't connected. Connect it and the download goes on from there.").tone(Tone::Warn));
            }
        }
        if self.pull_dropping.is_some() {
            c = c.push(body("Removing a paused download…"));
        }
        let paused: Vec<Item<Msg>> = self
            .halves
            .iter()
            .filter(|h| self.pulling.as_ref().is_none_or(|p| p.0 != h.id))
            .map(|h| {
                let part = if h.total > 0 { h.done as f32 / h.total as f32 } else { 0.0 };
                let name = of(&h.id).map(|o| o.name.clone()).unwrap_or_else(|| h.id.clone());
                let how = if h.total == 0 { "Just begun".to_string() } else if self.narrow() { format!("{:.0}%", part * 100.0) } else { format!("{} of {}", gb(h.done), gb(h.total)) };
                let ask = sure(&format!("Remove {name}?"), "What has been downloaded so far is deleted.", "Remove", Msg::PullDrop(h.id.clone()));
                let ends = row![
                    icon_btn("media-playback-start-symbolic", "Resume", false, can_manage.then(|| Msg::PullNow(h.id.clone()))),
                    icon_btn("edit-delete-symbolic", "Remove", false, can_manage.then_some(ask))
                ]
                .spacing(4);
                Item::Row(row![column![row![ui::one_line(body(name)).width(Length::Fill), small(how)].spacing(12).align_y(Alignment::Center), meter(part)].spacing(8).width(Length::Fill), ends].spacing(16).align_y(Alignment::Center).into())
            })
            .collect();
        if !paused.is_empty() {
            c = c.push(section("Paused", paused));
        }
        if let Some(m) = fetch {
            c = c.push(section("", vec![self.item(format!("Get \u{201c}{typed}\u{201d}"), if nothing { "It isn't on this list. Fetch it by that name from ollama.com." } else { "Fetch it by that name from ollama.com." }, Some(go("Get", Some(m))))]));
        } else if nothing && !self.pulling.as_ref().is_some_and(|p| p.0 == typed) {
            c = c.push(body(if typed.is_empty() { "Nothing of this kind." } else { "Nothing here by that name." }));
        }

        if let Some((id, done, total, stop)) = &self.model_check {
            let status = if stop.load(Ordering::Relaxed) { "Stopping…".into() } else { format!("{done}/{total} sample tasks checked") };
            c = c.push(section("Model check", vec![self.item(id.clone(), status, Some(btn("Stop", Some(Msg::ModelCheckStop))))]));
        }
        if let Some(report) = &self.model_check_result {
            let mut rows = vec![self.item(report.model.clone(), "Direct-model check with thinking off where supported. Scores are not overall intelligence; times include model loading.", None)];
            for line in report.words() {
                rows.push(self.item(line, "", None));
            }
            c = c.push(section("Saved model check", rows));
        }
        if !yours.is_empty() {
            let rows = yours
                .iter()
                .map(|l| {
                    let ask = sure(&format!("Remove {}?", l.name), &format!("This frees {} on the drive. To use it again it has to be downloaded again.", gb(l.bytes)), "Remove", Msg::RemoveModel(l.id.clone()));
                    self.model_row(l, icon_btn("edit-delete-symbolic", "Remove", false, Some(ask)))
                })
                .collect();
            c = c.push(section("Yours", rows));
        } else if locals.is_empty() && q.is_empty() && self.model_filter.is_empty() {
            c = c.push(section("Yours", vec![self.item("None yet", "Get one below. It stays on this computer.", None)]));
        }
        if q.is_empty() && self.model_filter.is_empty() {
            c = c.push(self.online_part());
        }
        for (fit, head) in [(Fit::Quick, "Quick on this computer"), (Fit::Slower, "Slower"), (Fit::TooBig, "Too big")] {
            let rows: Vec<Item<Msg>> = more
                .iter()
                .filter(|l| self.fit(l.bytes) == fit)
                .map(|l| {
                    // Its buttons are above, under Downloading or Paused.
                    let end = if self.pulling.as_ref().is_some_and(|p| p.0 == l.id) || self.halves.iter().any(|h| h.id == l.id) {
                        container(small("\u{2026}")).center_x(32).into()
                    } else if fit == Fit::TooBig {
                        Space::new().width(32).height(32).into()
                    } else {
                        icon_btn("folder-download-symbolic", "Get", false, can_manage.then(|| Msg::Pull(l.id.clone())))
                    };
                    self.model_row(l, end)
                })
                .collect();
            if !rows.is_empty() {
                c = c.push(section(head, rows));
            }
        }
        c = c.push(self.place_part());
        c.into()
    }

    /// A model on one line; pressing it says more about it underneath.
    fn model_row(&self, l: &Line, end: Element<'static, Msg>) -> Item<'static, Msg> {
        let open = self.model_open.as_deref() == Some(l.id.as_str());
        let slim = self.width - if self.core.nav_bar_active() && !self.core.is_condensed() { 296.0 } else { 0.0 } < 620.0 + px(60.0);
        let name = ui::one_line(body(l.name.clone()));
        let mut r = Row::new().spacing(16).align_y(Alignment::Center);
        if slim {
            r = r.push(name.width(Length::Fill));
        } else {
            r = r.push(name.width(px(210.0))).push(ui::one_line(small(l.line.clone())).width(Length::Fill)).push(container(can_do(l.can, false)).width(64));
        }
        r = r.push(ui::one_line(small(format!("{:.0} GB", l.bytes as f64 / 1e9))).width(px(46.0)).align_x(Alignment::End));
        let press = cosmic::widget::button::custom(r).class(ui::plain()).padding([6, 0]).width(Length::Fill).on_press(Msg::ModelOpen(l.id.clone()));
        let mut col = column![row![press, end].spacing(12).align_y(Alignment::Center)].width(Length::Fill);
        if open {
            col = col.push(column![small(format!("{}. {}", l.about.trim_end_matches('.'), self.runs(l))), can_do(l.can, true)].spacing(8).padding(ui::sides(2.0, 0.0, 8.0, 0.0)));
            if self.models.iter().any(|m| !m.online && m.id == l.id) {
                let available = self.model_check.is_none() && self.notebook.reading.is_none() && !self.answering() && self.pulling.is_none() && self.pull_dropping.is_none() && self.moving.is_none() && self.voice.is_none() && !self.forge.busy() && self.addon.is_none() && !self.computer_running && !self.plan_running && !self.helpers.iter().any(|j| !j.done) && !matches!(self.fit(l.bytes), Fit::TooBig);
                col = col.push(column![
                    small("Ten sample tasks with thinking off where supported, no personal data and no real tool actions. It may take a few minutes."),
                    btn("Check model", available.then(|| Msg::ModelCheck(l.id.clone())))
                ].spacing(6).padding(ui::sides(2.0, 0.0, 8.0, 0.0)));
            }
        }
        col.into()
    }

    /// Before a big download: how big, how long, and on whose data.
    pub(super) fn pull_dialog(&self) -> Option<Element<'_, Msg>> {
        let (id, gb) = self.pull_ask.as_ref()?;
        let name = ai::offers().into_iter().find(|o| &o.id == id).map(|o| o.name).unwrap_or_else(|| id.clone());
        let hours = gb * 8.0 / 100.0 / 3.6; // at about 100 Mbit/s
        let long = if hours < 1.0 { "under an hour".to_string() } else { format!("{hours:.0} hour{}", if hours.round() == 1.0 { "" } else { "s" }) };
        let mut c = column![body(format!("It's {gb:.0} GB: about {long} at 100 Mbit/s. You can go on using Local AI, and pause it any time."))].spacing(8);
        if discovery_core::localai_index::metered() {
            c = c.push(body("You're on a metered connection, like a phone hotspot, so it uses that much of your data.").tone(Tone::Warn));
        }
        Some(cosmic::widget::dialog().title(format!("Get {name}?")).control(c).primary_action(go("Get it", Some(Msg::PullAnswer(true)))).secondary_action(btn("Not now", Some(Msg::PullAnswer(false)))).into())
    }
}

/// What a model can do, as symbols, with their words when there is room.
fn can_do(can: [bool; 3], words: bool) -> Element<'static, Msg> {
    let mut r = Row::new().spacing(if words { 16 } else { 8 }).align_y(Alignment::Center);
    let bulb = || -> Element<'static, Msg> { cosmic::widget::icon(cosmic::widget::icon::from_svg_bytes(BULB).symbolic(true)).size(16).into() };
    for (on, mark, what) in [
        (can[0], bulb(), "Thinks"),
        (can[1], symbol("preferences-other-symbolic", 16, Tone::Plain), "Uses tools"),
        (can[2], symbol("image-x-generic-symbolic", 16, Tone::Plain), "Sees pictures"),
    ] {
        if on {
            r = r.push(if words { row![mark, small(what)].spacing(6).align_y(Alignment::Center).into() } else { mark });
        }
    }
    if words { r.wrap().into() } else { r.into() }
}
