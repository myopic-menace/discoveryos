//! What each page shows. All of it is COSMIC's own parts (see ui.rs): a
//! heading, then sections of rows, and one card on top of the pages that
//! have something to sum up.

use super::*;
use crate::tour_art::{self, TourArt};
use crate::ui::{arrow, beside, bold, buttons, card, choose, copyable, danger, flip, folds, item, label, line, link, mark, opens, page, plain, primary, quiet, section, small, switch, symbol, toned, words, Item, Tone};
use cosmic::iced::widget::{image, stack, svg};
use cosmic::iced::{Alignment, Color, Length};
use cosmic::theme;
use cosmic::widget::{button, canvas::Canvas, checkbox, column, container, flex_row, progress_bar, row, scrollable, secure_input, text_input, toggler, Column, Row, Space};
use cosmic::Theme;

/// Pages are never wider than this, as in COSMIC Settings.
const PAGE_W: f32 = 840.0;

type Col<'a> = Column<'a, Msg, Theme>;

/// Room between things that belong together, and between things that don't.
fn gap() -> u16 {
    theme::spacing().space_xxs
}
fn room() -> u16 {
    theme::spacing().space_s
}

fn level_tone(l: Level) -> Tone {
    match l {
        Level::Good => Tone::Good,
        Level::Note => Tone::Warn,
        Level::Problem => Tone::Bad,
    }
}

fn meter<'a>(share: f32) -> El<'a> {
    progress_bar::determinate_linear(share.clamp(0.0, 1.0)).width(Length::Fill).into()
}

/// A picture beside words, or above them in a narrow window.
pub(super) fn hero<'a>(narrow: bool, picture: El<'a>, side: Col<'a>) -> El<'a> {
    if narrow {
        column![container(picture).center_x(Length::Fill), side.width(Length::Fill)].spacing(room()).into()
    } else {
        row![picture, side.width(Length::Fill)].spacing(theme::spacing().space_m).align_y(Alignment::Center).into()
    }
}

/// The steps of an update or upgrade: a mark each, the current one last.
pub(super) fn steps_list<'a>(upd: &UpdRun) -> Col<'a> {
    let mut steps = column::with_capacity(upd.steps.len() + 1).spacing(gap());
    for (what, done) in &upd.steps {
        let dot = if *done { symbol("object-select-symbolic", 16, Tone::Good) } else { symbol("go-next-symbolic", 16, Tone::Accent) };
        steps = steps.push(row![dot, words(what.clone())].spacing(gap()).align_y(Alignment::Center));
    }
    if !upd.detail.is_empty() {
        steps = steps.push(small(upd.detail.clone()));
    }
    steps
}

/// Bulleted lines, for what changed in a build.
fn bullets<'a>(lines: impl Iterator<Item = &'a String>) -> Col<'a> {
    lines.fold(column::with_capacity(4).spacing(gap()), |c, l| c.push(row![widget::text::caption("\u{2022}"), small(l.clone()).width(Length::Fill)].spacing(gap())))
}

impl App {
    fn item<'a>(&self, title: impl Into<String>, about: impl Into<String>, right: Option<El<'a>>) -> Item<'a> {
        item(self.narrow(), title, about, right)
    }

    /// Whether a line, or an "i", is open.
    fn is_open(&self, key: &str) -> bool {
        self.open.contains(key) || self.open.contains("*")
    }

    /// A line that opens, with what it then shows inside the same row.
    fn opening<'a>(&self, key: String, name: impl Into<String>, say: impl Into<String>, tone: Tone, inside: impl FnOnce() -> El<'a>) -> Item<'a> {
        let open = self.is_open(&key);
        opens(self.narrow(), name, say, tone, open, Msg::Open(key), open.then(inside))
    }

    /// The head of a part of the page that is folded away, and its rows when
    /// it is open (for ui::folds).
    fn part<'a>(&self, name: &'a str, say: impl Into<String>, open: bool, msg: Msg, rows: impl FnOnce() -> Vec<Item<'a>>) -> (Item<'a>, Option<Vec<Item<'a>>>) {
        (opens(self.narrow(), name, say, Tone::Plain, open, msg, None), open.then(rows))
    }

    /// One line that leads somewhere: another page, app or website.
    fn goes<'a>(&self, name: impl Into<String>, say: impl Into<String>, msg: Option<Msg>) -> Item<'a> {
        Item::Press(widget::list::button(line(self.narrow(), name, say, Tone::Plain, vec![symbol("go-next-symbolic", 16, Tone::Plain)])).on_press_maybe(msg))
    }

    /// The "i" that shows the longer words about a row. On a row that is a
    /// button itself it has no hint: libcosmic's button adds its own place to
    /// what floats above its insides, so the hint showed in the window's corner.
    fn info<'a>(&self, key: &str, hint: bool) -> El<'a> {
        let b = button::icon(widget::icon::from_name("dialog-information-symbolic")).selected(self.open.contains(key)).name(format!("About {key}")).on_press(Msg::Open(key.to_string()));
        if !hint {
            return b.into();
        }
        widget::tooltip(b, widget::text::body("What this is"), widget::tooltip::Position::Bottom).into()
    }

    /// One line with an "i" that opens the longer words under it.
    fn about_line<'a>(&self, name: &str, say: impl Into<String>, about: impl Into<String>, right: Option<El<'a>>) -> El<'a> {
        self.about(name, say, about, right, true)
    }

    fn about<'a>(&self, name: &str, say: impl Into<String>, about: impl Into<String>, right: Option<El<'a>>, hint: bool) -> El<'a> {
        let mut all = vec![self.info(name, hint)];
        all.extend(right);
        let head = line(self.narrow(), name, say, Tone::Plain, all);
        column![head].push_maybe(self.is_open(name).then(|| small(about.into()))).spacing(gap()).width(Length::Fill).into()
    }

    /// The same with a switch, pressed anywhere else on the row.
    fn about_switch<'a>(&self, name: &str, say: impl Into<String>, about: impl Into<String>, on: bool, set: Option<impl Fn(bool) -> Msg + 'static>) -> Item<'a> {
        let press = set.as_ref().map(|f| f(!on));
        let t = toggler(on).width(Length::Shrink).on_toggle_maybe(set);
        Item::Press(widget::list::button(self.about(name, say, about, Some(t.into()), false)).on_press_maybe(press))
    }

    /// The three dots of a row, and what is in them when they are open.
    fn dots<'a>(&self, key: &str, what: Vec<(String, Option<Msg>)>) -> El<'a> {
        self.menu(key, "view-more-symbolic", "More", what)
    }

    /// An icon that opens a short list of things to do.
    fn menu<'a>(&self, key: &str, icon: &'static str, name: &'static str, what: Vec<(String, Option<Msg>)>) -> El<'a> {
        let open = self.dots.as_deref() == Some(key);
        let b = button::icon(widget::icon::from_name(icon)).selected(open).name(name).on_press(Msg::Dots((!open).then(|| key.to_string())));
        let p = widget::popover(b).position(widget::popover::Position::Bottom);
        if !open {
            return p.into();
        }
        let list = what.into_iter().fold(Column::new(), |c, (name, msg)| {
            c.push(button::custom(words(name)).class(theme::Button::MenuItem).padding([gap(), room()]).width(Length::Fill).on_press_maybe(msg.map(|m| Msg::Picked(Box::new(m)))))
        });
        p.popup(container(widget::id_container(list, Id::new(keys::MENU))).width(240).padding(gap()).class(theme::Container::Dropdown)).into()
    }

    /// The working line or last result on a page.
    pub(super) fn status_line(&self, page: Page) -> Option<El<'_>> {
        if let Some((_, doing)) = self.busy.as_ref().filter(|b| b.0 == page) {
            // Its close button was pressed meanwhile: say why it is still here.
            let doing = if self.close_after { format!("{doing} Ground Control closes by itself when it is done.") } else { doing.clone() };
            return Some(row![progress_bar::indeterminate_circular().size(20.0), words(doing).width(Length::Fill)].spacing(gap()).align_y(Alignment::Center).into());
        }
        let (_, t, ok) = self.note.as_ref().filter(|n| n.0 == page)?;
        let tone = if *ok { Tone::Good } else { Tone::Warn };
        Some(row![mark(tone, 16), toned(t.clone(), tone).width(Length::Fill)].spacing(gap()).align_y(Alignment::Center).into())
    }

    /// "Explain this" for one failed item, or its answer once asked.
    pub(super) fn explain_ui(&self, id: String, log: String) -> Option<El<'_>> {
        if !self.claude.ready() {
            return None;
        }
        Some(match &self.claude.explain {
            Some((on, answer)) if *on == id => {
                let body: El<'_> = match answer {
                    None => small("Asking\u{2026}").into(),
                    Some(Ok(a)) => ui::answer(a),
                    Some(Err(e)) => toned(e.clone(), Tone::Warn).into(),
                };
                container(column![body, quiet("Close", Some(Msg::ExplainClose))].spacing(gap())).padding(room()).width(Length::Fill).class(theme::Container::Secondary).into()
            }
            _ => quiet("Explain this", Some(Msg::Explain(id, log))),
        })
    }

    pub(super) fn page_view(&self) -> El<'_> {
        if let Some(i) = self.tour {
            return self.tour_view(i);
        }
        let s = theme::spacing();
        let pane = match (self.job.as_ref().filter(|j| j.page == self.page), self.page) {
            (Some(j), _) => self.job_page(j),
            (_, Page::Home) => self.home_page(),
            (_, Page::Updates) => self.updates_page(),
            (_, Page::Settings) => self.settings_page(),
            (_, Page::Tools) => self.tools_page(),
            (_, Page::Personal) => self.personal_page(),
            (_, Page::Boxes) => self.boxes_page(),
            (_, Page::Ai) => self.ai_page(),
            (_, Page::Apps) => self.apps_page(),
            (_, Page::Backup) => self.backup_page(),
            (_, Page::Help) => self.help_page(),
            (_, Page::Guide) => self.guide_page(),
            (_, Page::Android) => self.android_page(),
        };
        let side = if self.narrow() { s.space_s } else { s.space_l };
        // A page that is not in the list at the side says where it belongs.
        let pane = match inside(self.page) {
            Some(up) => column![button::text(page_name(up)).leading_icon(widget::icon::from_name("go-previous-symbolic")).on_press(Msg::Go(up)), pane].spacing(gap()),
            None => pane,
        };
        let pane = container(pane.max_width(PAGE_W)).padding([s.space_xs, side, s.space_l, side]).center_x(Length::Fill);
        let pane = scrollable(pane).id(PAGE_SCROLL.clone()).width(Length::Fill).height(Length::Fill);
        // How it goes, or went, stays in sight under the page. At its top it
        // was out of sight for a switch further down, and pushed every row
        // down as it came: the next press landed on the wrong one.
        let own = self.job.as_ref().is_some_and(|j| j.page == self.page) || matches!(self.page, Page::Home | Page::Updates);
        let line = if own { None } else { self.status_line(self.page) };
        let all = column![pane].push_maybe(line.map(|l| container(container(l).max_width(PAGE_W)).padding([s.space_xs, side]).center_x(Length::Fill)));
        // While a row's three dots are open, a press beside them closes them
        // and does nothing else. (The dots themselves are above this.)
        let cover = self.dots.as_ref().map(|_| widget::mouse_area(Space::new().width(Length::Fill).height(Length::Fill)).on_press(Msg::Dots(None)));
        let mut both = stack![all];
        if let Some(c) = cover {
            both = both.push(c);
        }
        both.into()
    }

    /// Asked on top of the page, for what can't be taken back.
    pub(super) fn dialog_view(&self) -> Option<El<'_>> {
        let ask = self.ask.as_ref()?;
        let (title, about, yes) = ask.words();
        let go = Some(Msg::Asked(true));
        Some(
            widget::dialog()
                .icon(symbol("dialog-warning-symbolic", 48, Tone::Warn))
                .title(title)
                .body(about)
                .primary_action(if *ask == Sure::Restart { primary(yes, go) } else { danger(yes, go) })
                .secondary_action(plain("Cancel", Some(Msg::Asked(false))))
                .into(),
        )
    }

    /// Above that list: a note by itself is nothing that needs doing.
    fn look_title(&self) -> &'static str {
        match self.report.as_ref().map(|r| r.worst()) {
            Some(Level::Problem) => "Needs a look",
            _ => "Notes",
        }
    }

    /// The checks that are not fine, problems first, each with its one-click fix.
    fn needs_look(&self) -> Vec<Item<'_>> {
        let free = self.free();
        let mut sorted: Vec<_> = self.report.iter().flat_map(|r| &r.checks).filter(|c| c.level != Level::Good).collect();
        sorted.sort_by_key(|c| c.level != Level::Problem);
        // Home lists apps that could not be set up by themselves, with the reason.
        let home = self.page == Page::Home;
        if home && self.jobs.iter().any(|j| j.failed) {
            sorted.retain(|c| c.fix.as_deref() != Some("apps"));
        }
        let mut rows = Vec::new();
        // One main button on the page: Restart when an update waits for it.
        let mut first = !home || self.updates.waiting.is_none();
        for c in sorted {
            let mut col = column![words(c.title.clone())].spacing(4).width(Length::Fill);
            if !c.detail.is_empty() {
                col = col.push(widget::selectable_text::caption(c.detail.clone()));
            }
            let key = format!("look:{}", c.title);
            let open = self.is_open(&key);
            let mut more = column::with_capacity(2).spacing(gap());
            let mut any = false;
            let mut acts: Vec<El<'_>> = Vec::new();
            if let Some(f) = &c.fix {
                let (what, undo) = health::fix_about(f).unwrap_or(("", ""));
                // Only promise an undo where there is something to undo.
                let tail = if health::FIXES_AS_YOU.contains(&f.as_str()) {
                    ""
                } else if undo.starts_with("Nothing to undo") { "It asks for your password." } else { "It asks for your password and can be undone." };
                more = more.push(small(format!("{what} {tail}").trim().to_string()));
                any = true;
                let b = if std::mem::take(&mut first) { primary } else { plain };
                acts.push(b("Fix".to_string(), free.then(|| Msg::Fix(f.clone()))));
            }
            if let Some(e) = self.explain_ui(format!("check:{}", c.title), check_log(c)) {
                more = more.push(e);
                any = true;
            }
            // What Fix does, and "Explain this", are behind the arrow.
            if any {
                let b = button::icon(widget::icon::from_name(if open { "pan-up-symbolic" } else { "pan-down-symbolic" })).name("More about this").on_press(Msg::Open(key));
                acts.push(b.into());
                if open {
                    col = col.push(more);
                }
            }
            let right = (!acts.is_empty()).then(|| buttons(acts));
            rows.push(Item::Row(row![mark(level_tone(c.level), 20), beside(self.narrow(), col.into(), right)].spacing(room()).align_y(Alignment::Center).into()));
        }
        rows
    }

    // ---------------------------------------------------------------- home

    fn home_page(&self) -> Col<'_> {
        let n = self.narrow();
        let free = self.free();
        let today = util::fmt_time(util::now_unix(), "%A, %-d %B", true);
        let mut page = page(greeting(), today);

        if let Some(r) = self.rollback.as_ref().filter(|r| !r.answered) {
            let say = column![widget::text::title4("An update didn't start"), words("You're back on the version before it. Nothing was lost.")].spacing(gap()).width(Length::Fill);
            let more = self.is_open("rollback").then(|| {
                small(format!(
                    "The update prepared {} didn't start properly, so you are using the version from {}. Your files, apps and settings are as they were. Keeping this version is recommended: next week's update brings newer packages, which usually fix it.",
                    deploy::id_when(&r.failed),
                    deploy::id_when(&r.running)
                ))
            });
            let acts = vec![
                primary("Keep this version", free.then_some(Msg::RollbackKeep)),
                plain("Try again", free.then_some(Msg::RollbackRetry)),
                self.dots("rollback", vec![("What happened".into(), Some(Msg::Open("rollback".into()))), ("Save a report".into(), Some(Msg::RollbackReport))]),
            ];
            let mut b = column![row![mark(Tone::Warn, 32), say].spacing(room()).align_y(Alignment::Center)].push_maybe(more).push(buttons(acts)).spacing(room());
            b = b.push_maybe(self.status_line(Page::Home));
            page = page.push(card(b));
        }

        // How things are, in one line, and when that was checked.
        let (tone, title, about) = match &self.report {
            None => (Tone::Plain, "Not checked yet".to_string(), "It checks by itself soon after the computer starts.".to_string()),
            Some(r) => {
                let title = match r.worst() {
                    Level::Good => "All good".to_string(),
                    Level::Note if r.notes() == 1 => "All good, with a note".to_string(),
                    Level::Note => format!("All good, with {} notes", r.notes()),
                    // The list below shows the notes too: count them as well.
                    Level::Problem => {
                        let k = r.problems();
                        let notes = if r.notes() == 0 { String::new() } else { format!(", and {}", plural(r.notes(), "note", "notes")) };
                        format!("{} need{} a look{notes}", plural(k, "thing", "things"), if k == 1 { "s" } else { "" })
                    }
                };
                (level_tone(r.worst()), title, format!("Checked {}", ago(r.when)))
            }
        };
        let check = plain(if self.checking { "Checking\u{2026}" } else { "Check again" }, (!self.checking).then_some(Msg::CheckAgain));
        let state = row![mark(tone, 40), column![widget::text::title4(title), small(about)].spacing(2).width(Length::Fill)].spacing(room()).align_y(Alignment::Center);
        page = page.push(card(beside(n, state.into(), Some(check))));

        // A prepared update, with the main button.
        if self.updates.waiting.is_some() {
            let what = match self.updates.waiting_build.as_deref().filter(|b| discovery_core::release::newer(b, &self.release.version)) {
                Some(b) => format!("Build {b} is ready"),
                None => "An update is ready".to_string(),
            };
            page = page.push(section("Up next", vec![self.item(what, "Restart when it suits you.", Some(primary("Restart", Some(Msg::Ask(Sure::Restart)))))]));
        }

        let looks = self.needs_look();
        if !looks.is_empty() {
            page = page.push(section(self.look_title(), looks));
        }
        if self.rollback.as_ref().map(|r| r.answered).unwrap_or(true) {
            page = page.push_maybe(self.status_line(Page::Home));
        }
        page = page.push_maybe(self.setup_progress());

        // Each part of the computer, how it is, and the way to its page.
        let u = &self.updates;
        let (upd_about, upd_tone) = match &u.waiting {
            Some(_) => ("Ready to restart".to_string(), Tone::Good),
            None if self.upd.running => ("Preparing\u{2026}".to_string(), Tone::Accent),
            // Not "Up to date" right after an update that did not finish.
            None if self.upd.failed.is_some() => ("Last one didn't finish".to_string(), Tone::Warn),
            None if u.held.is_some() => ("Waiting for your OK".to_string(), Tone::Warn),
            None => match self.newer_build() {
                Some(v) => (format!("Build {v} is out"), Tone::Accent),
                None => (format!("Up to date, build {}", self.release.version), Tone::Plain),
            },
        };
        let history = if self.file_history { ("Every hour".to_string(), Tone::Plain) } else { ("Not keeping copies".to_string(), Tone::Warn) };
        let ai = match &self.ai {
            _ if self.claude.has_key => format!("Claude, {}", self.claude.spent),
            None => "Add Claude or Local AI".to_string(),
            Some(a) if a.files && !a.folders.is_empty() => match a.editable().len() {
                0 => format!("Reads {}", plural(a.folders.len(), "folder", "folders")),
                n if n == a.folders.len() => format!("Reads and edits {}", plural(n, "folder", "folders")),
                n => format!("Reads {} folders, edits {n}", a.folders.len()),
            },
            Some(_) => "Can't see your files".to_string(),
        };
        let mut rows = vec![
            link("Updates", "preferences-updates-and-recovery-symbolic", upd_about, upd_tone, Msg::Go(Page::Updates)),
            link("File history", "document-open-recent-symbolic", history.0, history.1, Msg::Go(Page::Backup)),
            link("Your apps", "preferences-applications-symbolic", "Add apps".into(), Tone::Plain, Msg::Go(Page::Apps)),
            link("AI helpers", "chat-symbolic", ai, Tone::Plain, Msg::Go(Page::Ai)),
        ];
        if !self.boxes.list.is_empty() {
            let names: Vec<&str> = self.boxes.list.iter().filter(|b| b.2).map(|b| box_title(&b.0)).collect();
            let what = if names.is_empty() { "None made right now".to_string() } else { names.join(" and ") };
            let size = if self.boxes.bytes > 0 { format!(", {}", util::human_size(self.boxes.bytes)) } else { String::new() };
            let tone = if self.boxes.bytes > BOXES_BIG { Tone::Warn } else { Tone::Plain };
            rows.push(link("Dev boxes", "package-x-generic-symbolic", format!("{what}{size}"), tone, Msg::Go(Page::Boxes)));
        }
        rows.push(link("Something not right?", "applications-utilities-symbolic", "Fix a problem".into(), Tone::Plain, Msg::Go(Page::Tools)));
        page.push(section("This computer", rows))
    }

    // ---------------------------------------------------------------- updates

    fn updates_page(&self) -> Col<'_> {
        let n = self.narrow();
        let free = self.free();
        let u = &self.updates;
        let st = self.upd_state();
        let ver = &self.release.version;
        let when_next = if !self.settings.weekly {
            "Weekly updates are off, so check here now and then.".to_string()
        } else if u.next_weekly.is_empty() {
            "The next update prepares itself in the background within a week.".to_string()
        } else {
            format!("The next update prepares itself on {}.", u.next_weekly)
        };
        // Arch's news says the next update may need a step by hand: it waits
        // for the person's word (discovery_core::news).
        let held = u.held.as_ref().filter(|_| st == UpdState::UpToDate);
        let (head, about): (String, String) = match st {
            UpdState::UpToDate if held.is_some() => (
                "An update is waiting for your OK".into(),
                format!("It may need a step done by hand.{}", u.held_reminder.as_deref().map(|r| format!(" {r}")).unwrap_or_default()),
            ),
            // Not "You're up to date" above a newer build's button (5.177).
            UpdState::UpToDate if self.newer_build().is_some() => ("A newer build is out".into(), "Upgrade whenever it suits you.".into()),
            UpdState::UpToDate => (
                "You're up to date".into(),
                when_next,
            ),
            UpdState::Checking => ("Checking for updates\u{2026}".into(), "Looking for newer packages. Keep working: nothing changes until you restart.".into()),
            UpdState::Preparing if self.upd.installing() => (
                "Preparing the update".into(),
                "It is being set up in a copy of the system, so you can keep working. Nothing changes until you restart.".into(),
            ),
            UpdState::Preparing => ("Updating your apps".into(), "Apps from the store update right away and need no restart.".into()),
            UpdState::Ready => (
                // After an upgrade, say which build is waiting (5.56).
                match u.waiting_build.as_deref().filter(|b| discovery_core::release::newer(b, ver)) {
                    Some(b) => format!("DiscoveryOS {b} is ready"),
                    None => "An update is ready".into(),
                },
                "Restart when it suits you.".into(),
            ),
            UpdState::Failed => (
                "The update could not be prepared".into(),
                format!("{} Nothing was changed.", self.upd.failed.clone().unwrap_or_default()),
            ),
        };
        // One line, and the button beside it, but for while it works.
        let calm = !matches!(st, UpdState::Checking | UpdState::Preparing) && !n;
        let mut side = column![widget::text::title4(head), words(about)].spacing(gap());
        if st == UpdState::Preparing {
            side = side.push(steps_list(&self.upd));
        }
        let act: El<'_> = match st {
            UpdState::UpToDate if held.is_some() => buttons(vec![primary("Update anyway", free.then_some(Msg::UpdAnyway)), self.dots("update", vec![("Check again".into(), free.then_some(Msg::UpdCheck))])]),
            UpdState::UpToDate => primary("Check for updates", free.then_some(Msg::UpdCheck)),
            UpdState::Checking => primary("Checking\u{2026}", None),
            UpdState::Preparing => small("You can keep working, and close this window: it finishes first.").into(),
            UpdState::Ready => {
                buttons(vec![primary("Restart now", Some(Msg::Ask(Sure::Restart))), self.dots("update", vec![("Later".into(), Some(Msg::UpdLater)), ("Don't use it".into(), free.then_some(Msg::UpdDrop))])])
            },
            UpdState::Failed => buttons(vec![primary("Try again", free.then_some(Msg::UpdCheck)), self.dots("update", vec![("Fix a problem".into(), Some(Msg::Go(Page::Tools)))])]),
        };
        let mut beside_it = None;
        if calm {
            beside_it = Some(act);
        } else {
            side = side.push(act);
        }
        if st == UpdState::Failed {
            let steps: Vec<String> = self.upd.steps.iter().map(|(l, d)| format!("{l}{}", if *d { " (done)" } else { " (stopped here)" })).collect();
            let said = &self.upd.said;
            let log = format!(
                "A DiscoveryOS update (discovery update, run from Ground Control) did not finish.\nWhy, in its own words: {}\nSteps: {}\nWhat it printed:\n{}\n",
                self.upd.failed.clone().unwrap_or_default(),
                steps.join(", "),
                said[said.len().saturating_sub(80)..].join("\n")
            );
            side = side.push_maybe(self.explain_ui("update".into(), log));
        }
        side = side.push_maybe(self.status_line(Page::Updates));
        let mut page = page("Updates", "").push(card(beside(n, hero(n, if held.is_some() { mark(Tone::Warn, 72) } else { self.ring(st, self.upd.pct) }, side), beside_it)));

        // What an update that waits is about, and the way back from it.
        let back = match st {
            UpdState::UpToDate if held.is_some() => Some("Nothing has changed yet. If you update anyway and the new version has trouble starting, the computer goes back to this one by itself.".to_string()),
            UpdState::Ready => Some(format!("This update was prepared {}. If it ever gives trouble, the computer goes back to the version you use now by itself.", u.waiting.clone().unwrap_or_default())),
            _ => None,
        };
        if let Some(back) = back {
            let news = held.map(|h| self.goes("What Arch Linux says about it", h.0.clone(), h.1.starts_with("https://").then_some(Msg::UpdNews)));
            let back = self.opening("back".into(), "If it goes wrong", "It goes back by itself", Tone::Plain, || small(back).into());
            page = page.push(section("", news.into_iter().chain([back]).collect()));
        }

        // A newer DiscoveryOS build downloaded (Check for updates looks for one too).
        let from_file = self.upgrade.as_ref().filter(|(_, v)| self.online.as_ref().map(|o| !discovery_core::release::newer(&o.version, v)).unwrap_or(true));
        // Not when the version waiting for a restart already carries that
        // build (5.56: the card stayed after an upgrade, beside "Restart now").
        let prepared = |v: &str| u.waiting_build.as_deref().map(|w| !discovery_core::release::newer(v, w)).unwrap_or(false);
        let ready: Option<(String, String)> = match (from_file.filter(|(_, v)| !prepared(v)), self.online.as_ref().filter(|o| !prepared(&o.version))) {
            (Some((file, v)), _) => {
                let name = file.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                Some((v.clone(), format!("Found in your downloads: {name}. It checks the file, shows its progress, and tells you when to restart. Your files, apps and settings stay.")))
            }
            (None, Some(o)) => Some((
                o.version.clone(),
                format!("From GitHub{}. It downloads the build, makes sure it is signed by DiscoveryOS, shows its progress, and tells you when to restart. Your files, apps and settings stay.", o.size_note(", ", "")),
            )),
            _ => None,
        };
        if let Some((v, how)) = ready {
            page = page.push(section("A newer build", vec![self.item(format!("DiscoveryOS {v} is ready to install"), how, Some(primary("Upgrade now", free.then_some(Msg::UpgradeNow))))]));
        }

        let s = &self.settings;
        let set = |which: Switch| free.then_some(move |v| Msg::Set(which, v));
        let when_say = match (s.weekly, s.hotspot) {
            (true, true) => "Every week, also over a phone hotspot",
            (true, false) => "Every week, not over a phone hotspot",
            (false, _) => "Only when you check",
        };
        let when = self.part("When updates happen", when_say, self.is_open("when"), Msg::Open("when".into()), || {
            vec![
                switch("Prepare updates every week", "In the background, and only on mains power. A late week catches up the next time the computer is on.", s.weekly, set(Switch::Weekly)),
                switch("Also over a phone hotspot", "Lets the weekly update use mobile data. Checking by hand always works.", s.hotspot, set(Switch::Hotspot)),
                self.item("Apps update by themselves", "Apps from Flathub update in the background each day and need no restart. Checking for updates here updates them too.", None),
            ]
        });
        let firmware = Item::Row(self.about_line(
            "Firmware from the computer's maker",
            "",
            "Fixes for the computer itself (BIOS, battery, ports), checked when you ask and then installed. Plug in the charger first; an update finishes during the next restart.",
            Some(plain("Check", free.then_some(Msg::Firmware))),
        ));

        // Every version, the one in use and one waiting first.
        let booted = u.versions.iter().find(|v| v.running).map(|v| v.id.clone()).unwrap_or_default();
        let version = |v: &Version| {
            let what = match v {
                v if v.running => "In use",
                v if v.waiting => "Ready for the next restart",
                v if v.failed => "Did not start",
                _ => "Kept to go back to",
            };
            let can_go = !v.running && !v.waiting && !v.failed && !booted.is_empty() && v.id < booted;
            let back = can_go.then(|| plain("Go back to this", free.then(|| Msg::GoBackTo(v.id.clone()))));
            self.item(format!("Prepared {}", v.when), format!("Packages from {}. {what}.", v.packages), back)
        };
        let (now, older): (Vec<&Version>, Vec<&Version>) = u.versions.iter().partition(|v| v.running || v.waiting);
        let mut say = format!("Build {ver} in use");
        if !older.is_empty() {
            say.push_str(&format!(", {} older", older.len()));
        }
        let versions = self.part("Versions", say, self.old_versions, Msg::Fold(2), || {
            let packages = if u.packages.is_empty() { String::new() } else { format!("Packages from {}.", u.packages) };
            let mut rows = vec![self.item(format!("DiscoveryOS build {ver}"), packages, None)];
            rows.extend(now.into_iter().chain(older).map(version));
            rows
        });
        page.extend(folds(vec![when, (firmware, None), versions]))
    }

    /// The round mark beside what an update or a command is doing.
    pub(super) fn ring<'a>(&self, st: UpdState, pct: f32) -> El<'a> {
        const SIZE: f32 = 72.0;
        match st {
            UpdState::UpToDate => mark(Tone::Good, SIZE as u16),
            UpdState::Ready => symbol("preferences-updates-and-recovery-symbolic", SIZE as u16, Tone::Accent),
            UpdState::Failed => mark(Tone::Warn, SIZE as u16),
            UpdState::Checking => progress_bar::indeterminate_circular().size(SIZE).bar_height(6.0).into(),
            UpdState::Preparing => {
                let ring = progress_bar::determinate_circular((pct / 100.0).clamp(0.0, 1.0)).size(SIZE).bar_height(6.0);
                stack![ring, container(widget::text::heading(format!("{pct:.0}%"))).center(SIZE)].into()
            }
        }
    }

    // ---------------------------------------------------------------- settings

    fn settings_page(&self) -> Col<'_> {
        let free = self.free();
        let s = &self.settings;
        let set = |which: Switch, can: bool| (free && can).then_some(move |v| Msg::Set(which, v));
        let mut page = page("Settings", "");
        // Said behind each "i": the switch below it changes the system.
        let asks = |t: &str| format!("{t} It asks for your password and can be turned back.");

        let mut sign_in = vec![self.about_switch(
            "Type the password once",
            if s.sign_in_once.is_none() { "Needs a drive password" } else { "" },
            match s.sign_in_once {
                Some(_) => asks("After unlocking the drive, go straight to the desktop. The lock screen still asks for the password."),
                None => "Only possible when the drive is locked with a password.".into(),
            },
            s.sign_in_once.unwrap_or(false),
            set(Switch::SignInOnce, s.sign_in_once.is_some()),
        )];
        if let Some(on) = s.fingerprint {
            sign_in.push(self.about_switch("Fingerprint sign-in", "", asks("Accept a finger at sign-in and password prompts. Turning it on records a finger first."), on, set(Switch::Fingerprint, true)));
        }
        let (pin_say, pin_about) = match s.pin {
            Some(_) => ("", asks("Unlock the drive with a short PIN held by the security chip.")),
            None if !s.locked => ("Needs a drive password", "Only possible when the drive is locked with a password.".into()),
            None => ("Needs Secure Boot first", "Unlock the drive with a short PIN held by the security chip. Needs Secure Boot first, further down this page.".into()),
        };
        sign_in.push(self.about_switch("PIN unlock", pin_say, pin_about, s.pin.unwrap_or(false), set(Switch::Pin, s.pin.is_some())));
        page = page.push(section("Sign-in", sign_in));

        let mut protect = vec![
            self.about_switch(
                "Protect system files",
                "",
                asks("Keep the system read-only, so scripts and mistakes cannot change it. Updates and installing system programs still work and keep an undo copy."),
                s.read_only,
                set(Switch::ReadOnly, true),
            ),
            self.about_switch(
                "Guard network services",
                "",
                asks("Printer discovery and the hotspot's address service may only do what they need, so a flaw in one cannot reach the rest of the computer. Apps and games are not limited."),
                s.apparmor,
                set(Switch::AppArmor, true),
            ),
        ];
        if let Some((about, action)) = s.secure_boot.words() {
            let say = match s.secure_boot {
                SecureBoot::On => "On",
                SecureBoot::Waiting => "One more press",
                SecureBoot::Off => "Off in the firmware",
                _ => "Off",
            };
            protect.push(Item::Row(self.about_line("Secure Boot", say, about, action.map(|a| plain(a, free.then_some(Msg::SecureBoot))))));
        }
        page = page.push(section("Protection", protect));

        let mut parts = Vec::new();
        if !self.mouse.found.mice.is_empty() || !self.mouse.conf.mice.is_empty() {
            let say = self.mouse.sel.map(|m| m.name()).unwrap_or_default();
            parts.push(self.part("Mouse buttons", say, self.mouse.open, Msg::Fold(5), || self.mouse_rows()));
        }
        let mic = self.mic.state.as_ref().and_then(|st| st.current()).map(|m| m.description.clone()).unwrap_or_default();
        parts.push(self.part("Microphone", mic, self.mic.open, Msg::Fold(8), || self.mic_rows()));
        let tv = self.tv.state.as_ref().map(|t| if t.on { "On" } else { "Off" }).unwrap_or_default();
        parts.push(self.part("TV hotspot", tv, self.tv.open, Msg::Fold(11), || self.tv_rows()));
        if Path::new("/usr/bin/flatpak").exists() {
            parts.push(self.part("App permissions", "", self.perm_open, Msg::Fold(7), || self.perm_rows()));
        }
        if launch_keyboard_plugged() {
            let (about, action) = match launch_configurator() {
                Some(id) => ("Change its keys, lights and firmware in Keyboard Configurator. Settings are saved on the keyboard itself.", plain("Open", Some(Msg::LaunchOpen(id)))),
                None => ("Its keys, lights and firmware are changed with System76's Keyboard Configurator. Get it sets it up in the background (about 10 minutes); Home shows how far along it is.", plain("Get it", free.then_some(Msg::LaunchGet))),
            };
            parts.push((Item::Row(self.about_line("System76 Launch keyboard", "", about, Some(action))), None));
        }
        let at_sign_in = self.about_switch("Open Ground Control when I sign in", "", "Find it any time as Ground Control in your apps.", self.at_sign_in, Some(Msg::AtSignIn));
        parts.push((at_sign_in, None));
        page.extend(folds(parts))
    }

    /// Settings › Microphone (5.108): the microphone apps hear, anything
    /// that keeps it from hearing, a five-second test with a level meter,
    /// and the other microphones to pick from.
    fn mic_rows(&self) -> Vec<Item<'_>> {
        use discovery_core::mic::{self, Heard, Problem};
        let m = &self.mic;
        let Some(st) = &m.state else {
            return vec![Item::Row(small("The sound server isn't answering, so no microphone can be read. Signing out and in again restarts it.").into())];
        };
        let mut rows = Vec::new();
        if let Some(p) = st.problem() {
            let fix = match &p {
                Problem::Muted => Some("Unmute"),
                Problem::Quiet(_) => Some("Turn up"),
                p if p.fixable() => Some("Use the first microphone"),
                _ => None,
            };
            rows.push(self.item("Something keeps apps from hearing you", p.say(), fix.map(|l| plain(l, (!m.testing).then(|| Msg::MicFix(p.clone()))))));
        }
        // The test's results line up with the microphones only while the
        // same ones are plugged in.
        let same = m.tested == st.mics.iter().map(|x| x.name.clone()).collect::<Vec<_>>();
        let results: &[(Heard, f32)] = if same && !m.testing { &m.heard } else { &[] };
        if let Some(b) = mic::better(st, results).and_then(|b| st.mics.get(b)) {
            let now = st.current().map(|c| format!("Apps use {}, which doesn't hear you well.", c.description)).unwrap_or_else(|| "Apps don't use a microphone that hears you.".into());
            rows.push(self.item(format!("{} hears you clearly", b.description), format!("{now} Use this one instead, for every app and website."), Some(primary("Use this one", Some(Msg::MicUse(b.name.clone()))))));
        }
        // Each on one line: what it hears, and whether apps use it.
        for (i, x) in st.mics.iter().enumerate() {
            let in_use = x.name == st.default;
            let levels = if m.testing { &m.level } else { &m.peak };
            let shown = if same { levels.get(i).copied().unwrap_or(0.0) } else { 0.0 };
            let heard = results.get(i).map(|r| r.0);
            let (say, tone) = match heard {
                Some(Heard::Silence) => ("Only silence", Tone::Warn),
                Some(Heard::Faint) => ("Doesn't hear you", Tone::Warn),
                Some(Heard::Nothing) => ("Couldn't be opened", Tone::Warn),
                _ if x.unplugged => ("Nothing plugged in", Tone::Plain),
                _ if x.muted => ("Muted", Tone::Warn),
                Some(Heard::Quiet) => ("Hears you quietly", Tone::Plain),
                _ if in_use => ("In use", Tone::Good),
                _ => ("", Tone::Plain),
            };
            let pick = || (!m.testing).then(|| Msg::MicUse(x.name.clone()));
            let end: El<'_> = if in_use && say != "In use" {
                small(format!("In use. {say}")).class(tone.class()).into()
            } else if say.is_empty() {
                plain("Use", pick())
            } else if in_use {
                small(say).class(tone.class()).into()
            } else {
                row![small(say).class(tone.class()), self.dots(&format!("mic:{}", x.name), vec![("Use it anyway".into(), pick())])].spacing(gap()).align_y(Alignment::Center).into()
            };
            let bar = widget::tooltip(container(meter(shown)).width(150), widget::text::body(format!("Turned to {}%", x.volume)), widget::tooltip::Position::Bottom);
            let end = container(end).align_x(Alignment::End).width(170);
            rows.push(Item::Row(if self.narrow() {
                column![words(x.description.clone()), row![bar, end.width(Length::Fill)].spacing(room()).align_y(Alignment::Center)].spacing(gap()).into()
            } else {
                row![words(x.description.clone()).width(Length::Fill), bar, end].spacing(room()).align_y(Alignment::Center).into()
            }));
        }
        let (say, again) = if m.testing { ("Say something", "Listening\u{2026}") } else { ("5 seconds", if results.is_empty() { "Test" } else { "Test again" }) };
        rows.push(Item::Row(self.about_line(
            "Test them all",
            say,
            "Listens to every microphone at once, so you can see which ones hear you. Talk in your normal voice during it and watch the bars. Afterwards they show the loudest each one heard.",
            Some(plain(again, (!m.testing).then_some(Msg::MicTest))),
        )));
        if let Some((t, ok)) = &m.note {
            rows.push(Item::Row(toned(t.clone(), if *ok { Tone::Good } else { Tone::Bad }).into()));
        }
        rows
    }

    /// Settings › TV hotspot: one switch, then what is typed on the TV.
    fn tv_rows(&self) -> Vec<Item<'_>> {
        use discovery_core::tv::{self, Jellyfin};
        use discovery_core::tv_services as services;
        let Some(s) = &self.tv.state else {
            return vec![Item::Row(small("Looking at this computer's Wi-Fi\u{2026}").into())];
        };
        let problem = if s.on { None } else { s.problem() };
        let jellyfin = s.jellyfin != Jellyfin::Missing;
        let set = (self.tv.busy.is_none() && problem.is_none()).then_some(Msg::TvSwitch);
        let about = match (self.tv.busy, problem) {
            (Some(b), _) => b.into(),
            (_, Some(p)) => p.say().into(),
            _ => match s.radio.as_ref().and_then(|r| r.on_wifi.as_ref()) {
                Some(w) if jellyfin => format!("Starts Jellyfin too. This computer leaves the Wi-Fi \u{201c}{w}\u{201d} while it is on."),
                Some(w) => format!("This computer leaves the Wi-Fi \u{201c}{w}\u{201d} while it is on."),
                None if jellyfin => "Starts Jellyfin too.".into(),
                None => "This computer makes its own Wi-Fi.".into(),
            },
        };
        let mut rows = Vec::new();
        // On, it says who is there. Off, what switching it on does.
        rows.push(if s.on && self.tv.busy.is_none() {
            let who = match (s.watching, s.devices) {
                (true, _) => "On, a device has Jellyfin open".to_string(),
                (_, 0) => "On, no device yet".into(),
                (_, 1) => "On, one device".into(),
                (_, n) => format!("On, {n} devices"),
            };
            self.about_switch("Wi-Fi for the TV", who, "Switches itself off when nothing has been on it for an hour.", true, set)
        } else {
            switch("Wi-Fi for the TV", about, s.on, set)
        });
        if let Some(f) = &self.tv.fault {
            rows.push(Item::Row(toned(f.clone(), Tone::Bad).into()));
        }
        if let Some(h) = &s.hotspot {
            for (what, value) in [("Wi-Fi name", h.name.clone()), ("Password", h.password.clone())] {
                rows.push(self.item(what, "", Some(copyable(value).into())));
            }
            if jellyfin {
                rows.push(self.item("Address for the Jellyfin app", "", Some(copyable(tv::typed_address()).into())));
            }
            if let Some((_, code)) = &self.tv.code {
                rows.push(self.item("Code for phones and tablets", "", Some(plain(if self.tv.show_code { "Hide" } else { "Show" }, Some(Msg::TvCode)))));
                if self.tv.show_code {
                    let picture = widget::svg(code.clone()).width(Length::Fixed(220.0)).height(Length::Fixed(220.0));
                    rows.push(Item::Row(widget::container(picture).center_x(Length::Fill).into()));
                }
            }
        }
        if problem.is_none() {
            // The start page and each service, behind one line.
            let mut on: Vec<&str> = if s.kiwix { vec!["Kiwix"] } else { Vec::new() };
            on.extend(self.tv.services.iter().flatten().filter(|x| x.on).map(|x| x.name.as_str()));
            let say = if on.is_empty() { "None switched on".to_string() } else { name_list(&on, 2) };
            let open = self.is_open("services");
            rows.push(opens(self.narrow(), "Services for phones and tablets", say, Tone::Plain, open, Msg::Open("services".into()), None));
            if !open {
                return rows;
            }
            rows.push(self.item("Start page for phones and tablets", "Bookmark it once in the phone's browser. What you switch on here shows up there.", Some(copyable(services::start_page()).into())));
            if s.kiwix {
                rows.push(self.item("Kiwix", tv::kiwix_address(), Some(small("Built in").into())));
            }
            for one in self.tv.services.iter().flatten() {
                let about = match (self.tv.setting == Some(one.port), one.on, one.running) {
                    (true, ..) => "Waiting for your password\u{2026}".into(),
                    (_, true, true) => one.address(),
                    (_, true, false) => format!("{}. Not running now.", one.address()),
                    _ => "Running on this computer. Blocked on the hotspot.".into(),
                };
                let port = one.port;
                rows.push(switch(one.name.clone(), about, one.on, self.tv.setting.is_none().then_some(move |v| Msg::TvAllow(port, v))));
            }
            let more = match (self.tv.looking, self.tv.services.as_ref().is_some_and(|l| !l.is_empty())) {
                (true, _) => "Looking for services\u{2026}",
                (_, true) => "Started another service? Look again and it shows up here.",
                _ => "Nothing else with a page of its own runs on this computer. Start a service, then look again.",
            };
            rows.push(self.item("Your services", more, Some(plain("Look again", (!self.tv.looking).then_some(Msg::TvServices)))));
        }
        rows
    }

    /// Settings › App permissions: each App Store app that asks for
    /// something, with a switch for each thing it asked for (5.67). Files
    /// are said in plain words, never as paths; "Choose folders" opens a
    /// choice for each folder.
    fn perm_rows(&self) -> Vec<Item<'_>> {
        use discovery_core::perms::{self, Kind, Mode, KINDS};
        if self.perms.is_empty() {
            return vec![Item::Row(small("No store app asks for the internet, camera, microphone or your files.").into())];
        }
        let name = |k: Kind| match k {
            Kind::Net => "Internet",
            Kind::Camera => "Camera",
            Kind::Mic => "Microphone",
            Kind::Files => "Files",
        };
        // Apps that still have a question come first.
        let asking = |a: &perms::AppView| KINDS.into_iter().any(|k| a.wants.has(k) && a.answers.get(k).is_none());
        let mut apps: Vec<&perms::AppView> = self.perms.iter().collect();
        apps.sort_by_key(|a| !asking(a));
        let mut rows = Vec::new();
        for a in apps {
            let folders = self.perm_folders.as_deref() == Some(a.id.as_str());
            let files = a.wants.has(Kind::Files);
            let key = format!("perm:{}", a.id);
            let open = self.is_open(&key);
            // What it may use, in a few words.
            let (say, tone) = if asking(a) {
                ("New, asks when it opens".to_string(), Tone::Warn)
            } else {
                let may: Vec<String> = KINDS
                    .into_iter()
                    .filter(|k| a.wants.has(*k) && a.answers.get(*k) == Some(true))
                    .map(|k| if k == Kind::Files { perms::files_now(&a.wants, &a.answers) } else { name(k).to_string() })
                    .enumerate()
                    .map(|(i, t)| if i == 0 || ["Internet", "Camera", "Microphone", "All your", "A few", "Other", "Only"].iter().all(|w| !t.starts_with(w)) { t } else { t[..1].to_lowercase() + &t[1..] })
                    .collect();
                (if may.is_empty() { "Nothing".to_string() } else { may.join(", ") }, Tone::Plain)
            };
            // Each switch with its name, going on to a second line if needed.
            let mut set = Vec::new();
            for k in KINDS.into_iter().filter(|k| a.wants.has(*k)) {
                let id = a.id.clone();
                set.push(flip(name(k), true, a.answers.get(k) == Some(true), move |v| Msg::PermSet(id.clone(), k, v)));
            }
            if files {
                set.push(quiet(if folders { "Done" } else { "Choose folders" }, Some(Msg::PermFolders(a.id.clone()))));
            }
            let set = row::with_children(set).spacing(theme::spacing().space_m).align_y(Alignment::Center).wrap();
            let set = column![].push_maybe(files.then(|| small(format!("Files: {}.", perms::files_now(&a.wants, &a.answers))))).push(set).spacing(gap());
            rows.push(opens(self.narrow(), a.name.clone(), say, tone, open, Msg::Open(key), open.then(|| set.into())));
            if !open || !folders || !files {
                continue;
            }
            for g in perms::file_groups(&a.wants, &a.answers) {
                let about = if g.added { "Added by you".to_string() } else { g.detail.join(", ") };
                let (id, entries) = (a.id.clone(), g.entries.clone());
                let names: Vec<String> = Mode::ALL.iter().map(|m| m.label().to_string()).collect();
                let now = Mode::ALL.iter().position(|m| *m == g.mode);
                let pick = choose(g.label.clone(), names, now, move |i| Msg::PermFolder(id.clone(), entries.clone(), Mode::ALL[i]));
                let line = beside(false, label(g.label, about), Some(pick));
                rows.push(Item::Row(container(line).padding([0, 0, 0, theme::spacing().space_m]).into()));
            }
            rows.push(Item::Row(container(quiet("Add a folder\u{2026}", Some(Msg::PermAdd(a.id.clone())))).padding([0, 0, 0, theme::spacing().space_xs]).into()));
        }
        rows.push(Item::Row(small("New apps ask the first time they open. Apps that came with DiscoveryOS are not listed.").into()));
        rows
    }

    /// Settings › Mouse buttons: the mouse's picture, numbered, and a choice
    /// for each button (folded away, since most people never need it).
    fn mouse_rows(&self) -> Vec<Item<'_>> {
        let mu = &self.mouse;
        let n = self.narrow();
        let free = self.free() && !mu.busy;
        let mut rows = Vec::new();
        let models: Vec<MouseModel> = mouse::MODELS.into_iter().filter(|m| mu.connected(*m) || mu.conf.mice.contains_key(m)).collect();
        if models.len() > 1 {
            let names: Vec<String> = models.iter().map(|m| if mu.connected(*m) { m.name().to_string() } else { format!("{} (not connected)", m.name()) }).collect();
            let now = models.iter().position(|m| mu.sel == Some(*m));
            rows.push(self.item("Mouse", "", Some(choose("Mouse", names, now, move |i| Msg::MouseSel(models[i])))));
        }
        let Some(m) = mu.sel else {
            rows.push(Item::Row(small("Turn the mouse on, then open this again.").into()));
            return rows;
        };
        if m.solaar() && !mouse::solaar_installed() {
            rows.push(self.item("Solaar is needed", "The MX Master's extra buttons are changed through Solaar. Add it, then come back.", Some(plain("Add it", Some(Msg::Apps)))));
        }
        let picture = Path::new(MICE_PICTURES).join(format!("{}.png", m.id()));
        if picture.exists() {
            rows.push(Item::Row(container(image(image::Handle::from_path(picture)).height(220)).center_x(Length::Fill).into()));
        }
        // One choice list for a button (or one direction of its gestures).
        let picker = |title: String, id: &'static str, dir: Option<usize>, a: &MouseAction, gestures: bool| -> El<'_> {
            let mut opts = vec![MouseChoice::Default];
            opts.extend((0..mouse::PRESETS.len()).map(MouseChoice::Preset));
            opts.push(MouseChoice::Dictate);
            if m.solaar() && dir.is_none() {
                opts.push(MouseChoice::DictateHold);
            }
            if gestures && dir.is_none() {
                opts.push(MouseChoice::Gestures);
            }
            let cur = MouseChoice::of(a);
            if let MouseChoice::Keys(_) = cur {
                opts.push(cur.clone());
            }
            opts.push(MouseChoice::Other);
            let names: Vec<String> = opts.iter().map(|o| o.to_string()).collect();
            let now = opts.iter().position(|o| *o == cur);
            choose(title, names, now, move |i| Msg::MousePick(id, dir, opts[i].clone()))
        };
        let typing_box = |id: &'static str, dir: Option<usize>| -> Option<Item<'_>> {
            if mu.typing != Some((id, dir)) {
                return None;
            }
            let ok = mouse::normalize(&mu.combo).is_some();
            let field = text_input("For example Ctrl+Alt+T", mu.combo.as_str()).on_input(Msg::MouseCombo).on_submit(|_| Msg::MouseComboDone);
            Some(Item::Row(
                column![
                    row![field, plain("Use it", ok.then_some(Msg::MouseComboDone))].spacing(gap()).align_y(Alignment::Center),
                    small("Keys joined with +: Ctrl, Super, Shift, Alt, then one key such as T, Down, Enter or F5."),
                ]
                .spacing(gap())
                .into(),
            ))
        };
        for (i, b) in m.buttons().into_iter().enumerate() {
            let a = mu.conf.get(m, b.id);
            rows.push(self.item(format!("{}. {}", i + 1, b.name), "", Some(picker(b.name.to_string(), b.id, None, &a, b.gestures))));
            rows.extend(typing_box(b.id, None));
            if let MouseAction::Gestures(g) = &a {
                rows.push(Item::Row(small("Hold the button and move the mouse. A press without moving does nothing.").into()));
                for (d, name) in mouse::DIRECTIONS.iter().enumerate() {
                    let ga = g.get(d).cloned().unwrap_or(MouseAction::Default);
                    rows.push(item(n, format!("Move {}", name.to_lowercase()), "", Some(picker(format!("Move {}", name.to_lowercase()), b.id, Some(d), &ga, false))));
                    rows.extend(typing_box(b.id, Some(d)));
                }
            }
        }
        // The rest is behind one "i": what can't be changed, how it is kept,
        // and the ways out when a button doesn't do what was picked.
        let (name, say, cannot) = match m {
            MouseModel::Mx4 => ("Thumb wheel and panel", "Can't be changed yet", "The thumb wheel scrolls sideways. Solaar can't change what a press of the haptic panel does yet. "),
            MouseModel::Mx3 => ("Thumb wheel", "Can't be changed yet", "It scrolls sideways. "),
            MouseModel::Pebble => ("How this works", "", ""),
        };
        let how = if m.solaar() {
            "A choice is saved right away as a Solaar rule, so it works in every app. Solaar runs hidden in the background and starts over by itself after a dock, receiver or sleep. Reconnect mice does the same by hand."
        } else {
            "A choice is saved right away for keyd, which turns the click into keys for every app. Changing it asks for your password."
        };
        let mut acts = Vec::new();
        if home().map(|h| mouse::previous(&h).is_some()).unwrap_or(false) {
            acts.push(plain("Undo the last change", free.then_some(Msg::MouseUndo)));
        }
        if m.solaar() && mouse::solaar_installed() {
            acts.push(plain("Reconnect mice", free.then_some(Msg::MouseReconnect)));
        }
        let more = self.is_open(name).then(|| column![small(format!("{cannot}{how}"))].push_maybe((!acts.is_empty()).then(|| buttons(acts))).spacing(gap()));
        rows.push(Item::Row(column![line(n, name, say, Tone::Plain, vec![self.info(name, true)])].push_maybe(more).spacing(gap()).width(Length::Fill).into()));
        rows
    }

    // ---------------------------------------------------------------- android

    /// Android on and off, its switches, which of its apps are in the app
    /// list (none until picked), shared folders (5.28).
    fn android_page(&self) -> Col<'_> {
        let free = self.free();
        let a = &self.android;
        let v = |x: &[&str]| -> Vec<String> { x.iter().map(|s| s.to_string()).collect() };
        let reset = self.dots("android", vec![("Reset Android\u{2026}".into(), free.then_some(Msg::Ask(Sure::AndroidReset)))]);
        let (state, acts) = if a.running {
            ("Android is running", vec![plain("Open Android", free.then_some(Msg::AndroidUser("open", None))), plain("Stop", free.then_some(Msg::AndroidUser("stop", None))), reset])
        } else {
            ("Android is stopped", vec![plain("Start", free.then_some(Msg::AndroidUser("start", None))), reset])
        };
        let set = |title: &'static str, say: String, about: String, on: bool, word: &'static str, yes: &'static str, no: &'static str| {
            self.about_switch(title, say, about, on, free.then_some(move |v: bool| Msg::AndroidRun(["android", word, if v { yes } else { no }].map(String::from).to_vec())))
        };
        let mut switches = vec![
            set(
                "Apps made for phone chips",
                String::new(),
                match &a.arm {
                    Some(l) => format!("On ({l}). Lets phone-only apps and games install, such as Kilonotes."),
                    None => "Lets phone-only apps and games install, such as Kilonotes. Off now.".into(),
                },
                a.arm.is_some(),
                "arm",
                "on",
                "off",
            ),
            set("Copy and paste", String::new(), "Copy in an Android app and paste on the desktop, and the other way round.".into(), a.clipboard, "clipboard", "on", "off"),
            set("Stop by itself", format!("After {} minutes", discovery_core::android::AUTOSTOP_MINUTES), format!("Android stops {} minutes after its last app closes, to save battery and memory.", discovery_core::android::AUTOSTOP_MINUTES), a.autostop, "autostop", "on", "off"),
            set("Apps in their own windows", String::new(), "Each Android app opens in its own window, like your other apps. Off: inside Android's full screen.".into(), a.own_windows, "windows", "own", "full"),
        ];
        if a.arm.is_some() {
            switches.push(Item::Row(self.about_line(
                "An app says it isn't compatible?",
                "",
                "Some apps work with only one of the two translation layers. Fix swaps to the other one.",
                Some(plain("Fix", free.then(|| Msg::AndroidRun(v(&["android", "arm", "other"]))))),
            )));
        }

        let mut apps = Vec::new();
        if a.apps.is_empty() {
            apps.push(Item::Row(small("No Android apps yet. Open an .apk file, or an app store in Android, to add some.").into()));
        }
        for (file, name, shown) in &a.apps {
            let f = file.clone();
            let mut right = Vec::new();
            if let Some(pkg) = file.strip_prefix("waydroid.").and_then(|x| x.strip_suffix(".desktop")) {
                let what = if a.running { "Remove the app\u{2026}" } else { "Remove (start Android first)" };
                right.push(self.dots(file, vec![(what.into(), (free && a.running).then(|| Msg::Ask(Sure::AndroidApp(pkg.to_string(), name.clone()))))]));
            }
            right.push(flip(format!("{name} among your apps"), false, *shown, move |on| Msg::AndroidShow(f.clone(), on)));
            apps.push(Item::Row(line(self.narrow(), name.clone(), "", Tone::Plain, right)));
        }

        // Nothing is shared until a folder is added here (5.26).
        let me = std::env::var("USER").unwrap_or_default();
        let mut shares = vec![self.item(
            "Share a folder",
            "Android apps can't see your files unless you share a folder here. A shared folder shows in Android's Files app under Computer, and apps can open and save files in it.",
            Some(plain("Share a folder\u{2026}", free.then_some(Msg::AndroidPick))),
        )];
        let mut shared = Vec::new();
        for sh in discovery_core::android::load(Path::new("/")).into_iter().filter(|s| s.user == me) {
            let name = discovery_core::android::name_in_android(&sh.path);
            let shown = home().and_then(|h| sh.path.strip_prefix(&h).ok().map(|r| r.to_string_lossy().to_string())).unwrap_or_else(|| sh.path.to_string_lossy().to_string());
            shared.push(shown.clone());
            shares.push(self.item(shown, format!("In Android: Files \u{203a} {}/{name}", discovery_core::android::SHARE_DIR), Some(plain("Stop sharing", free.then(|| Msg::AndroidUnshare(sh.path.clone()))))));
        }

        let shared: Vec<&str> = shared.iter().map(String::as_str).collect();
        let say = if shared.is_empty() { "None".to_string() } else { name_list(&shared, 2) };
        let how = self.part("How it works", "", self.is_open("how"), Msg::Open("how".into()), || switches);
        let folders = self.part("Folders Android can see", say, self.is_open("folders"), Msg::Open("folders".into()), || shares);
        page("Android", "")
            .push(section("", vec![self.item(state, "", Some(buttons(acts)))]))
            .push(section("In your app list", apps))
            .extend(folds(vec![how, folders]))
    }

    // ---------------------------------------------------------------- personalization

    /// The unlock screen and the icons (they were on Settings before 5.14),
    /// and the way to COSMIC's own look settings.
    fn personal_page(&self) -> Col<'_> {
        let free = self.free();
        let s = &self.settings;
        // Duskfall has one palette and no theme picker (5.120). The line says
        // which look the desktop has, and a desktop that has another is
        // offered Duskfall back.
        let on_desk = home().map(|h| discovery_core::look::is_duskfall(&h)).unwrap_or(true);
        let mut parts = vec![(self.goes("Colors and windows", if on_desk { "Duskfall" } else { "Another look" }, Some(Msg::CosmicSettings("appearance"))), None)];
        if !on_desk {
            parts.push((Item::Row(self.about_line("Duskfall", "", "DiscoveryOS's own colors: quiet, soft and dark.", Some(plain("Use", Some(Msg::Palette("duskfall")))))), None));
        }
        parts.push((self.goes("Wallpaper", "", Some(Msg::CosmicSettings("wallpaper"))), None));
        if Path::new("/").join(discovery_core::icons::THEME_INDEX).exists() {
            parts.extend(self.icon_sets());
        }
        let mut page = page("Personalization", "").extend(folds(parts));

        if !s.designs.is_empty() {
            let mut picks = Vec::new();
            for name in &s.designs {
                let title = match *name {
                    "orbit" => "Orbit",
                    "horizon" => "Horizon",
                    "koi" => "Koi",
                    other => other,
                };
                // A still picture of each design (tools/make-unlock-previews.py), so it can be seen before picking.
                let picture = Path::new(PREVIEWS).join(format!("{name}.png"));
                let in_use = s.unlock == *name;
                let face: El<'_> = if picture.exists() { image(image::Handle::from_path(picture)).width(176).height(110).into() } else { container(widget::text::body(title)).center_x(176).center_y(110).into() };
                let b = button::custom_image_button(face, None::<Msg>).padding(0).selected(in_use).class(theme::Button::Image).name(title).on_press_maybe(free.then_some(Msg::UnlockDesign(name)));
                let play = button::icon(widget::icon::from_name("media-playback-start-symbolic")).name(format!("Play {title}")).on_press(Msg::UnlockPreview(name));
                let play = widget::tooltip(play, widget::text::body("See it full screen"), widget::tooltip::Position::Bottom);
                picks.push(column![b, row![widget::text::body(title), play].spacing(4).align_y(Alignment::Center)].spacing(2).align_x(Alignment::Center).into());
            }
            page = page.push(section("Unlock screen", vec![Item::Row(flex_row(picks).spacing(room()).into())]));
        }
        page
    }

    /// The icon sets, each a row with the same four apps so they can be
    /// compared, and the ways to add one.
    fn icon_sets(&self) -> Vec<(Item<'_>, Option<Vec<Item<'_>>>)> {
        use discovery_core::icons::{self, COSMIC, DISCOVERY, SETS};
        let free = self.free();
        const SAME_APPS: [&str; 4] = ["com.system76.CosmicFiles", "com.system76.CosmicTerm", "com.system76.CosmicEdit", "com.system76.CosmicStore"];
        let picture = |f: PathBuf| -> El<'_> {
            if f.extension().is_some_and(|x| x == "svg") {
                svg(svg::Handle::from_path(f)).width(32).height(32).into()
            } else {
                image(image::Handle::from_path(f)).width(32).height(32).into()
            }
        };
        let shared = Path::new("/usr/share/icons");
        // A set that inherits Starlight (Nebula) shows Starlight's picture where it has none.
        let preview = |dir: &Path, app: &str| icons::preview_icon(dir, app).or_else(|| dir.starts_with(shared).then(|| icons::preview_icon(&shared.join(DISCOVERY), app)).flatten());
        let pick = |theme: String, title: String, about: String, pictures: Vec<PathBuf>, own: bool| -> Item<'_> {
            let in_use = self.icons == theme;
            let shown = pictures.into_iter().fold(Row::new().spacing(gap()), |r, f| r.push(picture(f)));
            let mut right = Row::new().spacing(gap()).align_y(Alignment::Center).push(shown);
            if own {
                right = right.push(quiet("Remove", Some(Msg::Ask(Sure::Icons(theme.clone(), title.clone())))));
            }
            right = right.push(if in_use { container(small("In use").class(Tone::Good.class())).center_x(56).into() } else { plain("Use", Some(Msg::Icons(theme))) });
            self.item(title, about, Some(right.into()))
        };
        let mut rows = Vec::new();
        // What the folded line shows: the set in use, by its name and pictures.
        let mut now: (String, Vec<PathBuf>) = Default::default();
        for (theme, name, about) in SETS {
            let pictures: Vec<PathBuf> = if theme == COSMIC {
                SAME_APPS.iter().map(|a| Path::new(COSMIC_PREVIEWS).join(format!("{a}.png"))).filter(|f| f.exists()).collect()
            } else {
                let dir = shared.join(theme);
                if !dir.join("index.theme").exists() {
                    continue;
                }
                SAME_APPS.iter().filter_map(|a| preview(&dir, a)).collect()
            };
            if self.icons == theme {
                now = (name.to_string(), pictures.clone());
            }
            rows.push(pick(theme.to_string(), name.to_string(), about.to_string(), pictures, false));
        }
        for set in &self.icon_sets {
            let pictures: Vec<PathBuf> = SAME_APPS.iter().filter_map(|a| preview(&set.dir, a)).collect();
            if self.icons == set.id {
                now = (set.name.clone(), pictures.clone());
            }
            rows.push(pick(set.id.clone(), set.name.clone(), "Added by you.".into(), pictures, true));
        }
        rows.push(self.item("Find more icon sets", "Hundreds on the KDE Store, in your browser. Download one, come back here, and add it below.", Some(plain("Browse", Some(Msg::IconsFind)))));
        let mut found = Vec::new();
        // Archives just downloaded that look like icon sets: one click to add.
        for f in &self.icon_downloads {
            let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            found.push(self.item(name, "An icon set in your Downloads", Some(plain("Add", free.then(|| Msg::IconsAddPicked(Some(f.clone())))))));
        }
        rows.push(self.item(
            "Add an icon set",
            "One you downloaded (.tar.xz, .tar.gz or .zip) or a folder. It is added for you only.",
            Some(buttons(vec![plain("Choose a file", free.then_some(Msg::IconsAdd(false))), plain("A folder", free.then_some(Msg::IconsAdd(true)))])),
        ));
        let open = self.is_open("icons");
        let pictures = now.1.into_iter().fold(Row::new().spacing(gap()), |r, f| r.push(picture(f)));
        let mut right: Vec<El<'_>> = vec![arrow(open)];
        if !open && !self.narrow() {
            right.insert(0, pictures.into());
        }
        let head = Item::Press(widget::list::button(line(self.narrow(), "Icons", now.0, Tone::Plain, right)).on_press(Msg::Open("icons".into())));
        // One just downloaded is offered also while the rest is folded away.
        std::iter::once((head, open.then_some(rows))).chain(found.into_iter().map(|f| (f, None))).collect()
    }

    // ---------------------------------------------------------------- fix a problem

    /// Fix a problem: what is wrong first, then the usual fixes; the rare
    /// ones and every check are folded away (calmer since 5.14).
    fn tools_page(&self) -> Col<'_> {
        let free = self.free();
        let mut page = page("Fix a problem", "");
        let looks = self.needs_look();
        page = page.push(if !looks.is_empty() {
            section(self.look_title(), looks)
        } else {
            let (tone, title, about) = match &self.report {
                None => (Tone::Plain, "Not checked yet", "The check runs by itself a few minutes after the computer starts.".to_string()),
                Some(r) => (Tone::Good, "Nothing needs fixing", format!("Checked {}.", ago(r.when))),
            };
            card(row![mark(tone, 32), label(title, about)].spacing(room()).align_y(Alignment::Center))
        });
        let tool = |i: usize| {
            let (verb, name, about, _) = TOOL_LIST[i];
            self.opening(format!("tool:{i}"), name, "", Tone::Plain, || beside(self.narrow(), small(about).width(Length::Fill).into(), Some(plain(verb, free.then_some(Msg::Tool(i))))))
        };
        page = page.push(section("If something is wrong", [TOOL_BACK, TOOL_UNDO, TOOL_SETTINGS, TOOL_SPACE, TOOL_RECOVERY].into_iter().map(tool).collect()));
        let more = self.part("More fixes", "", self.more_fixes, Msg::Fold(0), || {
            let mut more: Vec<Item<'_>> = [TOOL_SLEEP, TOOL_STORE, TOOL_BOOT, TOOL_RESET].into_iter().map(tool).collect();
            if let Some(on) = self.settings.scheduler {
                more.push(switch(
                    "Responsive scheduler",
                    "Keeps the desktop smooth when the computer is busy. Turn it off only to see whether it is behind a game that stutters, and back on here.",
                    on,
                    free.then_some(|v| Msg::Set(Switch::Scheduler, v)),
                ));
            }
            more
        });

        // Every check, problems first, folded.
        let when = match &self.report {
            None => "Not checked yet".to_string(),
            Some(r) => {
                let good = r.checks.iter().filter(|c| c.level == Level::Good).count();
                if good == r.checks.len() { format!("{good} passed") } else { format!("{good} passed, {} to look at", r.checks.len() - good) }
            }
        };
        let every = self.part("Every check", when, self.all_checks, Msg::Fold(1), || {
            let mut sorted: Vec<_> = self.report.iter().flat_map(|r| &r.checks).collect();
            sorted.sort_by_key(|c| match c.level {
                Level::Problem => 0,
                Level::Note => 1,
                Level::Good => 2,
            });
            let again = plain(if self.checking { "Checking\u{2026}" } else { "Check again" }, (!self.checking).then_some(Msg::CheckAgain));
            let mut rows = vec![self.item("Check now", "It takes a few seconds.", Some(again))];
            let one = |c: &health::Check| {
                let about = if c.level == Level::Good { String::new() } else { c.detail.clone() };
                Item::Row(row![mark(level_tone(c.level), 16), label(c.title.clone(), about)].spacing(room()).align_y(Alignment::Center).into())
            };
            // What passed is one line, which opens (picked Dec 29 2026).
            let (good, look): (Vec<_>, Vec<_>) = sorted.into_iter().partition(|c| c.level == Level::Good);
            rows.extend(look.into_iter().map(one));
            if !good.is_empty() {
                let words = if good.len() == 1 { "1 check passed".into() } else { format!("{} checks passed", good.len()) };
                let arrow = symbol(if self.good_checks { "pan-up-symbolic" } else { "pan-down-symbolic" }, 16, Tone::Plain);
                rows.push(Item::Press(widget::list::button(row![mark(Tone::Good, 16), label(words, ""), arrow].spacing(room()).align_y(Alignment::Center)).on_press(Msg::Fold(10))));
                if self.good_checks {
                    rows.extend(good.into_iter().map(one));
                }
            }
            rows
        });
        page.extend(folds(vec![more, every]))
    }

    // ---------------------------------------------------------------- dev boxes

    fn boxes_page(&self) -> Col<'_> {
        let mut rows = Vec::new();
        for (name, cmd) in [("ubuntu", "ubuntu"), ("fedora", "fedora"), ("debian", "debian"), ("arch", "aur")] {
            let found = self.boxes.list.iter().find(|b| b.0 == name);
            let about = match found {
                Some((_, 0, true)) => "Used today".to_string(),
                Some((_, 1, true)) => "Used yesterday".to_string(),
                Some((_, d, true)) => format!("Used {d} days ago"),
                Some((_, _, false)) => "Cleared away, made again when needed".to_string(),
                None => "Not made yet".to_string(),
            };
            let mut b = Vec::new();
            if matches!(found, Some((_, _, true))) {
                b.push(self.dots(name, vec![("Remove this box\u{2026}".into(), self.free().then(|| Msg::Ask(Sure::Box(name.to_string()))))]));
            }
            b.push(plain(if self.narrow() { "Open" } else { "Open terminal" }, Some(Msg::BoxOpen(cmd))));
            rows.push(Item::Row(line(self.narrow(), box_title(name), about, Tone::Plain, b)));
        }
        let big = self.boxes.bytes > BOXES_BIG;
        let used = util::human_size(self.boxes.bytes);
        let space = if big {
            small(format!("{used}: that is a lot. Removing a box you no longer use frees it; its settings folder is kept.")).class(Tone::Warn.class())
        } else {
            small(format!("{used} used. Above {}, Ground Control suggests a clear-out.", util::human_size(BOXES_BIG)))
        };
        let space = || Item::Row(column![meter(self.boxes.bytes as f32 / BOXES_BIG as f32), space].spacing(gap()).into());
        let mut space = Some(space);
        // A lot of room used is said without being asked.
        if big {
            rows.extend(space.take().map(|f| f()));
        }
        let say = if self.boxes.bytes > 0 { format!("{used} used") } else { String::new() };
        let how = self.part("How to use them", say, self.is_open("how"), Msg::Open("how".into()), || {
            let mut how = vec![
                self.item("Commands made for other Linux systems", "They run in a box, without changing this computer. Boxes make, update and clear themselves away.", None),
                self.item(
                    "Paste an apt or dnf command into the terminal and it offers the right box",
                    "Or type ubuntu, fedora or debian in front of a command. For an app from the AUR, type aur install and the app's name: it shows up in your apps.",
                    None,
                ),
            ];
            how.extend(space.take().map(|f| f()));
            how
        });
        page("Dev boxes", "").push(section("", rows)).extend(folds(vec![how]))
    }

    // ---------------------------------------------------------------- AI helpers

    /// Apps still downloading in the background, or that could not be set
    /// up (5.42: what is happening now in one plain line, smallest first,
    /// failures grouped by their plain reason with one Try again button).
    fn setup_progress(&self) -> Option<El<'_>> {
        let waiting: Vec<&SetupJob> = self.jobs.iter().filter(|j| !j.done && !j.failed).collect();
        let failed: Vec<&SetupJob> = self.jobs.iter().filter(|j| j.failed).collect();
        if waiting.is_empty() && failed.is_empty() {
            return None;
        }
        let done = self.jobs.iter().filter(|j| j.done).count();
        let total = self.jobs.len().max(1);
        let mut rows = Vec::new();
        if !waiting.is_empty() {
            let now: Vec<&&SetupJob> = waiting.iter().filter(|j| j.now).collect();
            let line = match now.as_slice() {
                [j] if !j.detail.is_empty() => format!("Setting up {} ({}). {done} of {total} ready.", j.name, j.detail),
                [j] => format!("Setting up {}. {done} of {total} ready.", j.name),
                [] => format!("{done} of {total} ready. The rest set themselves up while the computer is online."),
                many => format!("Setting up {} smaller apps together. {done} of {total} ready.", many.len()),
            };
            let mut col = column![words(line), meter(done as f32 / total as f32)].spacing(gap());
            let next: Vec<&str> = waiting.iter().filter(|j| !j.now && !j.deferred).map(|j| j.name.as_str()).collect();
            if !next.is_empty() {
                col = col.push(small(format!("Up next: {}.", name_list(&next, 3))));
            }
            let later: Vec<&str> = waiting.iter().filter(|j| j.deferred).map(|j| j.name.as_str()).collect();
            if !later.is_empty() {
                col = col.push(small(format!("Big downloads wait for Wi-Fi that isn't a phone hotspot: {}.", name_list(&later, 3))));
            }
            rows.push(Item::Row(col.into()));
        }
        if !failed.is_empty() {
            // One line per plain reason, so a shared cause is said once.
            let mut reasons: Vec<(String, Vec<&str>)> = Vec::new();
            for j in &failed {
                let why = j.error.as_deref().map(discovery_core::setup::plain_error).unwrap_or_else(|| discovery_core::setup::GENERIC_ERROR.into());
                match reasons.iter_mut().find(|(r, _)| *r == why) {
                    Some((_, names)) => names.push(j.name.as_str()),
                    None => reasons.push((why, vec![j.name.as_str()])),
                }
            }
            let mut lines = column::with_capacity(reasons.len()).spacing(4);
            for (why, names) in reasons {
                lines = lines.push(toned(format!("{} couldn't be set up: {why}.", name_list(&names, 4)), Tone::Warn));
            }
            rows.push(Item::Row(beside(self.narrow(), lines.into(), Some(plain("Try again", self.free().then(|| Msg::Fix("apps".into())))))));
        }
        Some(section("Setting up apps", rows))
    }

    /// The chat: a bar (past chats, the model, copy and delete, New chat),
    /// the conversation in its own scrolling box, and the question under it.
    fn chat_card(&self) -> El<'_> {
        let c = &self.claude;
        let n = self.narrow();
        let height = if n { 340.0 } else { 420.0 };
        let names: Vec<String> = c.models.iter().map(|m| m.label.clone()).collect();
        let now = c.models.iter().position(|m| m.key == c.pick).or(if c.models.is_empty() { None } else { Some(0) });
        let models = c.models.clone();
        let picker = choose("Model", names, now, move |i| Msg::Pick(models[i].clone()));
        let title = if c.turns.is_empty() { "New chat".to_string() } else { claude::chat_title(&c.turns) };
        let tools = row![
            plain("New chat", (!c.asking).then_some(Msg::ChatNew)),
            self.dots(
                "chat",
                vec![
                    (if c.show_chats { "Hide past chats" } else { "Past chats" }.into(), Some(Msg::ChatsToggle)),
                    ("Copy this chat".into(), (!c.turns.is_empty()).then_some(Msg::ChatCopy)),
                    ("Delete this chat\u{2026}".into(), (!c.turns.is_empty() && !c.asking).then_some(Msg::Ask(Sure::Chat))),
                ]
            ),
        ]
        .spacing(gap())
        .align_y(Alignment::Center);
        let bar: El<'_> = if n {
            column![bold(title), row![container(picker).width(Length::Fill), tools].spacing(gap()).align_y(Alignment::Center)].spacing(gap()).into()
        } else {
            row![bold(title).width(Length::Fill), picker, tools].spacing(room()).align_y(Alignment::Center).into()
        };
        let mut all = column![bar].spacing(room()).width(Length::Fill);
        let mut past = column![widget::text::caption_heading("Past chats"), small(format!("Kept on this computer only, for {} days.", claude::CHAT_DAYS))].spacing(4);
        if c.show_chats {
            if c.chats.is_empty() {
                past = past.push(small("None yet."));
            }
            for ch in &c.chats {
                let on = c.chat_id.as_deref() == Some(ch.id.as_str());
                past = past.push(
                    button::custom(column![widget::text::body(ch.title.clone()), widget::text::caption(ago_words(ch.when))].spacing(2))
                        .width(Length::Fill)
                        .padding(gap())
                        .selected(on)
                        .class(theme::Button::MenuItem)
                        .on_press_maybe((!c.asking).then(|| Msg::ChatOpen(ch.id.clone()))),
                );
            }
        }
        let past = scrollable(past).height(height);
        let talk = scrollable(self.conversation()).height(height).width(Length::Fill).anchor_bottom();
        all = match (c.show_chats, n) {
            (true, true) => return card(all.push(past)),
            (true, false) => all.push(row![container(past).width(220), talk].spacing(room())),
            (false, _) => all.push(talk),
        };

        let can = !c.asking && !c.ask_input.trim().is_empty();
        let field = text_input(if c.turns.is_empty() { "Ask about this computer\u{2026}" } else { "Ask a follow-up\u{2026}" }, c.ask_input.as_str()).on_input(Msg::AskInput).on_submit(|_| Msg::AskSend);
        card(all.push(row![field, primary("Ask", can.then_some(Msg::AskSend))].spacing(gap()).align_y(Alignment::Center)))
    }

    fn conversation(&self) -> Col<'_> {
        let c = &self.claude;
        let mut talk = column::with_capacity(c.turns.len() + 2).spacing(room()).padding([0, room(), 0, 0]).width(Length::Fill);
        if c.turns.is_empty() && !c.asking {
            talk = talk.push(
                container(column![bold("Ask about this computer"), small("Or press Super and type ask, then your question.")].spacing(4).align_x(Alignment::Center))
                    .center_x(Length::Fill)
                    .padding([theme::spacing().space_xl, 0]),
            );
        }
        for (i, t) in c.turns.iter().enumerate() {
            if t.user {
                let bubble = container(ui::copyable(shown_question(&t.text))).padding([gap(), room()]).max_width(520).class(theme::Container::Secondary);
                talk = talk.push(container(bubble).align_right(Length::Fill));
                continue;
            }
            let mut ans = column::with_capacity(4).spacing(gap()).width(Length::Fill);
            for (j, (cmd, b)) in answer_blocks(&t.text).into_iter().enumerate() {
                if cmd {
                    let done = c.copied == Some((i, j));
                    let copy = button::icon(widget::icon::from_name(if done { "object-select-symbolic" } else { "edit-copy-symbolic" })).name(if done { "Copied" } else { "Copy" }).on_press(Msg::CopyCmd(i, j));
                    ans = ans.push(row![ui::command(b), widget::tooltip(copy, widget::text::body(if done { "Copied" } else { "Copy" }), widget::tooltip::Position::Top)].spacing(gap()).align_y(Alignment::Center));
                } else {
                    ans = ans.push(ui::copyable(b));
                }
            }
            if let Some(b) = c.bys.get(i).filter(|b| !b.is_empty()) {
                ans = ans.push(small(b.clone()));
            }
            talk = talk.push(ans);
        }
        if c.asking {
            talk = talk.push(row![progress_bar::indeterminate_circular().size(20.0), small("Thinking\u{2026}")].spacing(gap()).align_y(Alignment::Center));
        }
        if let Some(e) = &c.error {
            talk = talk.push(toned(e.clone(), Tone::Warn));
        }
        talk
    }

    fn ai_page(&self) -> Col<'_> {
        let c = &self.claude;
        let n = self.narrow();
        let why = |j: &SetupJob| j.error.as_deref().map(|e| format!(": {}", discovery_core::setup::plain_error(e))).unwrap_or_default();
        let mut page = page("AI helpers", "");

        let local = match (&self.ai, self.jobs.iter().find(|j| j.id == "ai/local")) {
            (Some(_), _) => Item::Row(line(n, "Local AI", "Free and private", Tone::Plain, vec![plain("Open", Some(Msg::AiOpen))])),
            (None, Some(j)) if j.failed => self.item("Local AI", format!("Could not be set up{}. Press Set up and add it again to try once more.", why(j)), Some(plain("Set up", Some(Msg::Apps)))),
            (None, Some(j)) if !j.done => self.item("Local AI", "Downloading in the background. It is a large download, so it can take a while; an Open button appears here when it is ready.", None),
            _ => self.item("Local AI", "Not set up. It comes with AI assistants.", Some(plain("Set up", Some(Msg::Apps)))),
        };
        let mut helpers = vec![local];
        if c.has_key {
            helpers.push(Item::Row(line(n, "Claude", c.spent.clone(), Tone::Plain, Vec::new())));
        } else if c.key_open {
            let input = secure_input("sk-ant-\u{2026}", c.key_input.as_str(), None, true).on_input(Msg::KeyInput).on_submit(|_| Msg::KeySave);
            let acts = row![primary("Save key", (!c.key_input.trim().is_empty()).then_some(Msg::KeySave)), plain("Cancel", Some(Msg::KeyOpen(false)))].spacing(gap());
            let field: El<'_> = if n { column![input, acts].spacing(gap()).into() } else { row![input, acts].spacing(gap()).align_y(Alignment::Center).into() };
            helpers.push(Item::Row(
                column![label("Your Claude key", "About 1\u{a2} a question. Make a key at console.anthropic.com under API keys. It stays on this computer, readable only by you."), field].spacing(gap()).into(),
            ));
        } else {
            helpers.push(self.item("Claude", "Smarter answers, about 1\u{a2} a question. Needs a key from the Claude Console.", Some(plain("Add key", Some(Msg::KeyOpen(true))))));
        }
        for (part, name, cmd) in ASSISTANTS {
            let Some(j) = self.jobs.iter().find(|j| j.id == part) else { continue };
            let open = || Some(plain("Open", Some(Msg::AssistantOpen(cmd))));
            helpers.push(if j.done {
                Item::Row(line(n, name, format!("In a terminal: {cmd}"), Tone::Plain, open().into_iter().collect()))
            } else if cmd == "claude" {
                // Open installs Claude Code itself when it isn't there yet.
                self.item(name, "Not downloaded yet: Open sets it up first, in a minute or two.", open())
            } else if j.failed {
                self.item(name, format!("Could not be set up{}.", why(j)), None)
            } else {
                self.item(name, "Downloading in the background; an Open button appears here when it is ready.", None)
            });
        }
        page = page.push(section("", helpers));
        if c.ready() {
            page = page.push(self.chat_card());
        }
        // Settings are folded away: the page is for asking, most days (5.15).
        if c.has_key || self.ai.is_some() {
            page = page.extend(folds(vec![self.part("Settings", "", self.claude_settings, Msg::Fold(3), || vec![self.who_row()])]));
            if self.claude_settings {
                if c.has_key {
                    page = page.push(section("Claude", self.claude_rows()));
                }
                if let Some(a) = &self.ai {
                    page = page.push(section("Local AI", self.local_rows(a)));
                }
            }
        }
        page
    }

    fn who_row(&self) -> Item<'_> {
        use claude::Who;
        const ALL: [Who; 3] = [Who::Claude, Who::Local, Who::Battery];
        let now = ALL.iter().position(|w| self.claude.who == Some(*w));
        let pick = choose("Who answers", ALL.map(|w| w.words().to_string()).to_vec(), now, |i| Msg::Who(ALL[i]));
        let about = "Local AI answers whenever Claude can't: no key, or this month's limit is reached.";
        // Its words are long: in a narrow window the list goes under the name.
        Item::Row(if self.narrow() {
            column![self.about_line("Who answers", "", about, None), pick].spacing(gap()).into()
        } else {
            self.about_line("Who answers", "", about, Some(pick))
        })
    }

    /// What Claude may spend, and its key.
    fn claude_rows(&self) -> Vec<Item<'_>> {
        let c = &self.claude;
        let open = self.is_open("limit");
        let mut rows = vec![opens(self.narrow(), "Monthly limit", c.spent.clone(), Tone::Plain, open, Msg::Open("limit".into()), None)];
        if open {
            let limit = row![
                widget::text::body("$"),
                text_input("10", c.limit_input.as_str()).on_input(Msg::LimitInput).on_submit(|_| Msg::LimitSave).width(96),
                plain("Save", Some(Msg::LimitSave))
            ]
            .spacing(gap())
            .align_y(Alignment::Center);
            let about = format!("{} this month. Claude stops answering at this amount and says so. Empty or 0 means no limit.", plural(c.asked as usize, "question", "questions"));
            rows.push(Item::Row(beside(self.narrow(), small(about).width(Length::Fill).into(), Some(limit.into()))));
        }
        let key = self.dots("key", vec![("Remove key\u{2026}".into(), Some(Msg::Ask(Sure::Key)))]);
        rows.push(Item::Row(self.about_line("Your key", "Saved", "Kept on this computer, readable only by you, and sent only to Anthropic.", Some(key))));
        rows
    }

    /// Local AI's folders, each with its own choice: only read, or read and
    /// edit (5.69; before, one choice for all of them), and its models.
    fn local_rows<'a>(&'a self, a: &'a discovery_core::ai::Settings) -> Vec<Item<'a>> {
        let n = self.narrow();
        let mut rows = Vec::new();
        for f in &a.folders {
            let name = f.clone();
            let modes = vec!["Only read".to_string(), "Read and edit".to_string()];
            let mode = choose(f.clone(), modes, Some(a.can_edit(f) as usize), move |i| Msg::AiEdit(name.clone(), i == 1));
            let more = self.dots(&format!("folder:{f}"), vec![("Stop sharing".into(), Some(Msg::AiFolder(f.clone(), false)))]);
            rows.push(Item::Row(line(n, f.clone(), "", Tone::Plain, vec![mode, more])));
        }
        for f in &a.never {
            let more = self.dots(&format!("never:{f}"), vec![("Take off this list".into(), Some(Msg::AiNever(f.clone())))]);
            rows.push(Item::Row(line(n, f.clone(), "Never looks in here", Tone::Plain, vec![more])));
        }
        let mut add: Vec<(String, Option<Msg>)> = AI_FOLDERS.iter().filter(|f| !a.folders.iter().any(|x| x == *f)).map(|f| (f.to_string(), Some(Msg::AiFolder(f.to_string(), true)))).collect();
        // The desktop's file chooser, instead of typing a path (5.15).
        add.push(("Another folder\u{2026}".into(), Some(Msg::AiPick(false))));
        add.push(("Never look in a folder\u{2026}".into(), Some(Msg::AiPick(true))));
        rows.push(Item::Row(self.about_line(
            "Add a folder",
            if a.folders.is_empty() { "None shared yet" } else { "" },
            "Local AI looks only in the folders here. For each one: only read, or read and edit. When it changes a file, the earlier copy is kept.",
            Some(self.menu("add-folder", "list-add-symbolic", "Add a folder", add)),
        )));
        rows.push(Item::Row(self.about_line(
            "Where models are kept",
            "",
            "Models are large (4 to 40 GB each). A folder on another drive keeps them through a reinstall.",
            Some(plain("Choose", self.free().then_some(Msg::ModelsPick))),
        )));
        rows
    }

    // ---------------------------------------------------------------- apps, backup, help, guide

    fn apps_page(&self) -> Col<'_> {
        let n = self.narrow();
        let first = vec![
            Item::Row(line(n, "Change your apps", "", Tone::Plain, vec![primary("Open", Some(Msg::Apps))])),
            self.goes("COSMIC Store", "Thousands more", Some(Msg::LaunchOpen("com.system76.CosmicStore".into()))),
        ];
        // Pages of their own, reached from here.
        let mut more = Vec::new();
        if android_installed() {
            more.push((link("Android", "smartphone-symbolic", if self.android.running { "Running".into() } else { String::new() }, Tone::Plain, Msg::Go(Page::Android)), None));
        }
        let names: Vec<&str> = self.boxes.list.iter().filter(|b| b.2).map(|b| box_title(&b.0)).collect();
        more.push((link("Dev boxes", "package-x-generic-symbolic", name_list(&names, 3), Tone::Plain, Msg::Go(Page::Boxes)), None));
        more.push(self.app_drives_part());
        page("Your apps", "").push(section("", first)).extend(folds(more))
    }

    /// Apps on a USB drive (`discovery app-drive`). Each button opens a panel
    /// that shows what happens.
    fn app_drives_part(&self) -> (Item<'_>, Option<Vec<Item<'_>>>) {
        use discovery_core::appdrive::age;
        let free = self.free();
        let go = |what, title, drive: &str| free.then(|| Msg::AppDrive(what, title, drive.to_string()));
        let name = "Apps on a USB drive";
        let ready = match self.app_drives.as_slice() {
            [] => String::new(),
            [d] => format!("{}, {} ready", d.name, plural(d.apps.len(), "app", "apps")),
            all => format!("{} drives ready", all.len()),
        };
        let open = self.is_open("drives");
        let head = row![symbol("drive-removable-media-symbolic", 20, Tone::Plain), line(self.narrow(), name, ready, Tone::Plain, vec![arrow(open)])].spacing(room()).align_y(Alignment::Center);
        let head = Item::Press(widget::list::button(head).on_press(Msg::Open("drives".into())));
        let rows = || {
            let mut rows = Vec::new();
            for d in &self.app_drives {
                let about = format!("{} free. Refresh brings its apps up to date while this computer is online.", util::human_size(d.free));
                let can = buttons(vec![
                    plain("Install from it", go("install", "Install from the drive", &d.uuid)),
                    plain("Choose apps", go("choose", name, &d.uuid)),
                    plain("Refresh", go("refresh", "Refresh the drive", &d.uuid)),
                ]);
                rows.push(Item::Row(column![ui::label(format!("{}: {} ready", d.name, plural(d.apps.len(), "app", "apps")), about), can].spacing(gap()).into()));
            }
            if self.app_drives.is_empty() {
                rows.push(self.item(
                    "Install apps without the internet",
                    "Put apps on a USB drive, and any DiscoveryOS computer can install them from it. Everything else on the drive stays as it is.",
                    Some(plain("Make a drive", go("choose", name, ""))),
                ));
                return rows;
            }
            if self.app_drive_more {
                rows.push(self.item("Another drive", "Apps can go on more than one.", Some(plain("Make a drive", go("choose", name, "")))));
            }
            rows.push(opens(self.narrow(), "What is on it", "", Tone::Plain, self.app_drive_open, Msg::Fold(9), None));
            if self.app_drive_open {
                for d in &self.app_drives {
                    if self.app_drives.len() > 1 {
                        rows.push(Item::Row(bold(d.name.clone()).into()));
                    }
                    rows.extend(d.apps.iter().map(|a| item(false, a.name.clone(), "", Some(small(age(a.when)).into()))));
                }
            }
            rows
        };
        (head, open.then(rows))
    }

    fn backup_page(&self) -> Col<'_> {
        let (title, about, tone) = if self.file_history {
            ("Hourly file history is on", "Kept for a week, on this drive.", Tone::Good)
        } else {
            ("File history is off", "Earlier copies of your files are not being kept right now.", Tone::Warn)
        };
        // Bring a file back: its own panel explains the rest.
        let back = vec![plain("Bring a file back", Some(Msg::RestorePick(false))), self.dots("history", vec![("Bring a folder back\u{2026}".into(), Some(Msg::RestorePick(true)))])];
        let history = self.marked(mark(tone, 20), title, about, back);
        let say = match (self.backup_pick.everything, self.backup_pick.folders.len()) {
            (true, _) => "Everything".to_string(),
            (_, 0) => "Nothing yet".into(),
            _ => name_list(&self.backup_pick.folders.iter().map(String::as_str).collect::<Vec<_>>(), 3),
        };
        let folders = self.part("What goes on the drive", say, self.is_open("folders"), Msg::Open("folders".into()), || self.backup_folders());
        page("Back up your files", "").extend(folds(vec![(self.backup_row(), None), (history, None), folders]))
    }

    /// A row with a sign for how it is, two lines, and its buttons.
    fn marked<'a>(&self, sign: El<'a>, title: impl Into<String>, about: impl Into<String>, right: Vec<El<'a>>) -> Item<'a> {
        Item::Row(row![sign, beside(self.narrow(), label(title, about), Some(buttons(right)))].spacing(room()).align_y(Alignment::Center).into())
    }

    /// The copy on a USB or second drive (`discovery backup`). Each button
    /// opens a panel that shows what happens.
    fn backup_row(&self) -> Item<'_> {
        use discovery_core::backup;
        let free = self.free();
        let now = util::now_unix();
        let l = Layout::from_env();
        let Some(c) = backup::load(&l) else {
            let choose = plain("Choose a drive", free.then_some(Msg::Tool(TOOL_BACKUP_CHOOSE)));
            let name = "No copy on another drive";
            let more = "Plug in a USB or second drive and pick it once: from then on the folders you choose below are copied there about once a day whenever it is plugged in. A drive with a password works too: it unlocks, backs up and locks again by itself.";
            let about = if self.is_open(name) { format!("File history is lost together with this drive. {more}") } else { "File history is lost together with this drive.".to_string() };
            return self.marked(symbol("drive-removable-media-symbolic", 20, Tone::Plain), name, about, vec![self.info(name, true), choose]);
        };
        let plugged = backup::plugged_in(&c);
        let locked = !c.luks_uuid.is_empty();
        let remembered = locked && backup::has_key(&l, &c.luks_uuid);
        let (title, good) = if c.last_ok == 0 {
            (format!("No backup on {} yet", c.name()), false)
        } else if now - c.last_ok > 14 * 86_400 {
            (format!("Last backup to {}: {}", c.name(), backup::ago(c.last_ok, now)), false)
        } else {
            (format!("Backed up to {} {}", c.name(), backup::ago(c.last_ok, now)), true)
        };
        let mut about = match (plugged, locked, remembered) {
            (true, true, false) if !backup::present(&c.uuid) => "Plugged in and locked. Back up now asks for its password, and can remember it.".to_string(),
            (true, true, true) => "Plugged in. It unlocks, backs up and locks again by itself, about once a day.".to_string(),
            (false, true, false) => "Plug it in and press Back up now to type its password.".to_string(),
            (true, _, _) => "Plugged in. Backs up by itself about once a day.".to_string(),
            (false, _, _) => "Plug it in and it backs up by itself, about once a day.".to_string(),
        };
        if !c.last_error.is_empty() && c.last_try > c.last_ok {
            about = format!("The last try did not work: {}. {about}", c.last_error);
        } else if !c.last_note.is_empty() {
            about = format!("{} {about}", c.last_note);
        }
        let acts = vec![
            plain("Back up now", (plugged && free).then_some(Msg::Tool(TOOL_BACKUP_NOW))),
            self.dots("drive", vec![("Use another drive".into(), free.then_some(Msg::Tool(TOOL_BACKUP_CHOOSE))), ("Stop backing up".into(), free.then_some(Msg::Tool(TOOL_BACKUP_OFF)))]),
        ];
        self.marked(mark(if good { Tone::Good } else { Tone::Warn }, 20), title, about, acts)
    }

    /// Which of this account's folders the backup drive gets (5.67). Kept
    /// in the account's own settings, so ticking needs no password.
    fn backup_folders(&self) -> Vec<Item<'_>> {
        use discovery_core::backup::QUICK_FOLDERS;
        let p = &self.backup_pick;
        let tick = |name: String, on: bool, set: Box<dyn Fn(bool) -> Msg>| {
            let press = set(!on);
            Item::Press(widget::list::button(row![checkbox(on).on_toggle(set), words(name).width(Length::Fill)].spacing(room()).align_y(Alignment::Center)).on_press(press))
        };
        let other = "Other drives are never copied, even when you see one in your home folder.";
        let mut rows = vec![tick("Everything in my home folder".into(), p.everything, Box::new(Msg::BackupEverything))];
        if p.everything {
            rows.push(Item::Row(self.about_line("What is left out", "", format!("Caches, the wastebasket and games that download again. {other}"), None)));
        } else {
            let one = |f: &String| {
                let name = f.clone();
                tick(f.clone(), p.folders.contains(f), Box::new(move |v| Msg::BackupFolder(name.clone(), v)))
            };
            rows.extend(p.folders.iter().map(one));
            let (say, tone) = if p.folders.is_empty() { ("Nothing of yours is copied yet", Tone::Warn) } else { ("", Tone::Plain) };
            let open = self.is_open("more-folders") || p.folders.is_empty();
            rows.push(opens(self.narrow(), "More folders", say, tone, open, Msg::Open("more-folders".into()), None));
            if open {
                rows.extend(QUICK_FOLDERS.iter().map(|f| f.to_string()).filter(|f| !p.folders.contains(f)).map(|f| one(&f)));
                rows.push(self.item("Another folder", format!("Only the folders picked here are copied. {other}"), Some(plain("Add a folder\u{2026}", Some(Msg::BackupPick)))));
            }
        }
        rows.push(Item::Row(self.about_line("Get a file from the drive", "", format!("Open the drive in Files and look in \u{201c}{}\u{201d}. Unplug it once the \u{201c}Backup finished\u{201d} note shows.", discovery_core::backup::FOLDER), None)));
        rows
    }

    fn help_page(&self) -> Col<'_> {
        let long = "Let a person you trust see and steer this computer while you watch, with RustDesk. It shows an ID and a one-time password to read to them. Nothing is shared until you do.";
        let open = primary(match (self.help_installed, self.narrow()) {
            (true, true) => "Open",
            (true, false) => "Open remote help",
            (false, true) => "Set up",
            (false, false) => "Set up remote help",
        }, (!self.help_busy).then_some(Msg::Help));
        let remote = Item::Row(self.about_line("Remote help", if self.narrow() { "" } else { "Someone you trust sees this screen" }, long, Some(open)));
        let mut remote = vec![remote];
        if !self.help_note.is_empty() {
            remote.push(Item::Row(small(self.help_note.clone()).into()));
        }
        let guide = section("", vec![link("Guide and what's new", "help-contents-symbolic", format!("Build {}", self.release.version), Tone::Plain, Msg::Go(Page::Guide))]);
        if self.bug.first {
            return self.bug_sections(page("Report a bug", ""), "").push(section("Get help from someone", remote)).push(guide);
        }
        let page = page("Help and guide", "").push(section("", remote));
        if self.bug.ai { self.bug_sections(page, "Report a bug") } else { page }.push(guide)
    }

    /// Report a bug: one sentence in, a cleaned and written-up report in Downloads.
    fn bug_sections<'a>(&'a self, page: Col<'a>, name: &'a str) -> Col<'a> {
        let b = &self.bug;
        let can = !b.busy && !b.input.trim().is_empty();
        let mut rows = Vec::new();
        if b.crash.is_some() || b.ai {
            let label = if b.busy { "Writing the report\u{2026}" } else { "Make the report" };
            let send = can.then_some(Msg::BugSend);
            let field = text_input("What went wrong, in one sentence", b.input.as_str()).on_input(Msg::BugInput).on_submit(|_| Msg::BugSend);
            let about = if b.crash.is_some() {
                "This is filled in already; add what you were doing if it helps. The report says which app and version it was, how it stopped and where in the program. No file names, nothing you typed and nothing that was open. It is saved in Downloads, in the folder discovery-reports."
            } else {
                "Discovery gathers the logs that match, removes your name, computer name, Wi-Fi names, addresses and serial numbers here on this computer, then the AI writes a short report. It is saved in Downloads, in the folder discovery-reports, ready to drop into the Discovery project."
            };
            rows.push(Item::Row(if b.first {
                // For a crash: what the report holds is said before it is made.
                let mut go = vec![primary(label, send)];
                if b.ai {
                    go.push(checkbox(!b.no_ai).label("Have the AI write it up").on_toggle(Msg::BugAi).into());
                }
                column![small(about), field, buttons(go)].spacing(room()).into()
            } else {
                let more = self.dots(
                    "bug",
                    vec![
                        (if self.is_open("bug") { "Hide what the report holds" } else { "What the report holds" }.into(), Some(Msg::Open("bug".into()))),
                        (if b.no_ai { "Have the AI write it up" } else { "Without the AI, logs only" }.into(), Some(Msg::BugAi(b.no_ai))),
                    ],
                );
                let ask: El<'_> = if self.narrow() { column![field, primary(label, send)].spacing(gap()).into() } else { row![field, primary(label, send)].spacing(gap()).align_y(Alignment::Center).into() };
                let who = if b.no_ai { "Without the AI: cleaned logs only. Your name and addresses are taken out first." } else { "Your name and addresses are taken out first." };
                let few = row![small(who).width(Length::Fill), more].spacing(gap()).align_y(Alignment::Center);
                column![ask, few].push_maybe(self.is_open("bug").then(|| small(about))).spacing(gap()).into()
            }));
        }
        match &b.made {
            Some(Ok((path, summary, by))) => {
                let mut done = column![toned(format!("Saved: {path}"), Tone::Good)].spacing(gap());
                if !summary.is_empty() {
                    done = done.push(ui::answer(summary));
                }
                if !by.is_empty() {
                    done = done.push(small(by.clone()));
                }
                rows.push(Item::Row(done.push(plain("Show the file", Some(Msg::BugOpen))).into()));
            }
            Some(Err(e)) => rows.push(Item::Row(toned(e.clone(), Tone::Warn).into())),
            None => {}
        }
        let page = if rows.is_empty() { page } else { page.push(section(name, rows)) };
        if b.list.is_empty() {
            return page;
        }
        let fixed = b.list.iter().filter(|r| r.3.is_some()).count();
        let say = match (b.list.len() - fixed, fixed) {
            (open, 0) => format!("{open} open"),
            (0, f) => format!("{f} fixed"),
            (open, f) => format!("{open} open, {f} fixed"),
        };
        let past = b.list.iter().take(8).map(|(n, title, when, fixed)| {
            let state = match fixed {
                Some(v) => small(format!("Fixed in {v}")).class(Tone::Good.class()),
                None => small("Open"),
            };
            self.item( format!("{n}. {title}"), when.clone(), Some(state.into()))
        });
        page.extend(folds(vec![self.part("Your reports", say, self.is_open("reports"), Msg::Open("reports".into()), || past.collect())]))
    }

    fn guide_page(&self) -> Col<'_> {
        let first = vec![self.goes("The owner's guide", "", Path::new(GUIDE).exists().then_some(Msg::Guide)), self.goes("The tour", "", Some(Msg::TourAgain))];
        let n = self.release.changes().iter().count();
        let open = self.is_open("new");
        let new = opens(self.narrow(), format!("New in {}", self.release.version), plural(n, "change", "changes"), Tone::Plain, open, Msg::Open("new".into()), None);
        let new = (new, open.then(|| vec![Item::Row(bullets(self.release.changes().iter()).into())]));
        let earlier = self.part("Earlier versions", "", self.is_open("earlier"), Msg::Open("earlier".into()), || self.earlier_rows());
        page("Guide and what's new", "").push(section("", first)).extend(folds(vec![new, earlier]))
    }

    fn earlier_rows(&self) -> Vec<Item<'_>> {
        let mut rows = Vec::new();
        for (i, b) in self.release.earlier().enumerate() {
            let open = self.build_open == Some(i);
            let head = row![
                widget::text::body(format!("Build {}", b.version)).width(Length::Fill),
                widget::text::caption(b.date.clone()),
                symbol(if open { "pan-up-symbolic" } else { "pan-down-symbolic" }, 16, Tone::Plain)
            ]
            .spacing(room())
            .align_y(Alignment::Center);
            rows.push(Item::Press(widget::list::button(head).on_press(Msg::Build(i))));
            if open {
                rows.push(Item::Row(bullets(b.changes.iter()).into()));
            }
        }
        rows
    }

    // ---------------------------------------------------------------- tour

    fn tour_view(&self, i: usize) -> El<'_> {
        let s = theme::spacing();
        let n = self.size.width < NARROW;
        let (head, body) = TOUR[i];
        let last = i + 1 == TOUR.len();
        // The drawing takes whatever height the words leave. A stack cuts off
        // at its edges all but what is at its bottom, so nothing is there.
        let art = tour_art::tour_layers(i).iter().fold(stack![Space::new().width(Length::Fill).height(Length::Fill)], |st, l| st.push(Canvas::new(TourArt { screen: i, since: self.tour_since, layer: *l }).width(Length::Fill).height(Length::Fill)));
        let art = container(art).width(Length::Fill).height(Length::Fill).clip(true);

        let mut dots = Row::new().align_y(Alignment::Center);
        for (j, (name, _)) in TOUR.iter().enumerate() {
            let on = j == i;
            let dot = container(Space::new().width(if on { 20 } else { 8 }).height(8)).class(theme::Container::custom(move |t: &Theme| {
                let c = t.cosmic();
                let color: Color = if on { c.accent_color().into() } else { c.background(false).component.divider.into() };
                container::Style { background: Some(color.into()), border: cosmic::iced::Border { radius: 4.0.into(), ..Default::default() }, ..Default::default() }
            }));
            dots = dots.push(button::custom(dot).padding(8).class(theme::Button::Transparent).name(*name).on_press(Msg::TourTo(j)));
        }
        let skip = (!last).then(|| quiet("Skip the tour", Some(Msg::TourEnd)));
        let back = plain("Back", (i > 0).then_some(Msg::TourBack));
        let next = primary(if last { "Done" } else { "Next" }, Some(if last { Msg::TourEnd } else { Msg::TourNext }));
        let mut turn = Vec::new();
        turn.extend(skip);
        turn.extend([back, next]);
        let nav: El<'_> = if n {
            column![container(dots).center_x(Length::Fill), container(buttons(turn)).center_x(Length::Fill)].spacing(s.space_xs).into()
        } else {
            row![container(dots).width(Length::Fill), buttons(turn)].align_y(Alignment::Center).into()
        };
        let text = column![small(format!("{} of {}", i + 1, TOUR.len())), widget::text::title2(head), words(body)].spacing(gap()).max_width(680);
        let side = if n { s.space_s } else { s.space_l };
        let all = column![art, container(text).padding([s.space_m, side, 0, side]).width(Length::Fill).height(if n { 210 } else { 170 }), container(nav).padding([s.space_xs, side, s.space_m, side])];
        container(all).width(Length::Fill).height(Length::Fill).class(theme::Container::WindowBackground).into()
    }
}
