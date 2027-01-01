//! What opens beside a chat: searching, the Today list and a project.

use super::*;
use cosmic::iced::widget::{column, row};

impl App {
    /// The panel beside the chat, with what is open in it.
    pub(super) fn drawer(&self) -> cosmic::widget::ContextDrawer<'_, Msg> {
        let (name, inside) = match &self.sheet {
            Sheet::Search => ("Search chats", self.search_sheet()),
            Sheet::Today => ("Today", self.today_sheet()),
            Sheet::Movies => ("Tidy movies", self.movies_sheet()),
            Sheet::Project(id) => ("Project", self.project_sheet(id)),
            Sheet::None | Sheet::Settings | Sheet::Models => return cosmic::widget::context_drawer_disabled(),
        };
        let d = cosmic::widget::context_drawer(inside, Msg::Sheet(Sheet::None)).title(name);
        if self.sheet == Sheet::Today && self.account.set_up() {
            return d.actions(btn(if self.checking { "Checking\u{2026}" } else { "Check now" }, (!self.checking).then_some(Msg::TodayCheck)));
        }
        match self.movies_foot().filter(|_| self.sheet == Sheet::Movies) {
            Some(f) => d.footer(f),
            None => d,
        }
    }

    fn search_sheet(&self) -> Element<'_, Msg> {
        let mut c = column![ui::named("search", field("Type a word", &self.search).on_input(Msg::SearchText))].spacing(12);
        let mut l = Column::new().spacing(2);
        for (info, snip) in self.found.iter().take(60) {
            l = l.push(ui::menu_item(label(info.title.clone(), snip.clone()), Some(Msg::OpenChat(info.id.clone()))));
        }
        if self.search_cancel.is_some() {
            l = l.push(body("Searching…"));
        } else if self.found.is_empty() {
            l = l.push(body("No chats mention that."));
        }
        c = c.push(cosmic::widget::id_container(l, Id::new(keys::MENU)));
        c.into()
    }

    /// The Today list (5.128): what needs you from your mail, replies ready
    /// for Send, Edit or Skip, your own to-dos, and the calendar.
    fn today_sheet(&self) -> Element<'_, Msg> {
        let t = &self.today;
        let mut c = Column::new().spacing(12);
        let mut status = util_day(self.now);
        if t.checked > 0 {
            status.push_str(&format!(" \u{00b7} mail and calendar looked at {}", discovery_core::util::fmt_time(t.checked, "%-I:%M %p", true)));
        }
        c = c.push(small(status));
        if let Some(n) = self.notice.as_ref().filter(|_| self.core.window.context_is_overlay) {
            c = c.push(body(n.clone()).tone(Tone::Warn));
        }
        if !t.error.is_empty() {
            c = c.push(body(t.error.clone()).tone(Tone::Warn));
        }
        if !self.account.set_up() {
            c = c.push(section("", vec![self.item("Let Local AI look at your mail and calendar", "It lists what needs you and writes replies. Nothing is sent without you.", Some(btn("Set up\u{2026}", Some(Msg::SettingsTab(Tab::Checkins)))))]));
        }
        // What needs you, from mail.
        let mail: Vec<&td::Item> = t.open().filter(|i| i.kind == "mail").collect();
        if !mail.is_empty() {
            c = c.push(bold("Needs you"));
            for i in mail {
                c = c.push(self.today_item(i));
            }
        } else if self.account.has_mail() && t.checked > 0 {
            c = c.push(body("Nothing in your mail needs you right now."));
        }
        if !t.quiet.is_empty() {
            c = c.push(small(t.quiet.clone()));
        }
        // Your own list.
        let mut l: Vec<Item<Msg>> = Vec::new();
        for i in t.open().filter(|i| i.kind == "todo") {
            let id = i.id.clone();
            l.push(ui::tick(i.title.clone(), false, move |_| Msg::TodayDone(id.clone(), true)));
        }
        let new = ui::named("today-new", field("Something to do", &self.today_new).on_input(Msg::TodayNew).on_submit(|_| Msg::TodayAdd));
        l.push(Item::Row(row![new, btn("Add", Some(Msg::TodayAdd))].spacing(8).align_y(Alignment::Center).into()));
        c = c.push(section("Your list", l));
        // The calendar.
        let coming: Vec<&td::CalEvent> = t.events.iter().filter(|e| e.all_day || e.end.max(e.start) > self.now).collect();
        if !coming.is_empty() {
            c = c.push(bold("Coming up"));
            for e in coming {
                let mut words = Column::new().spacing(2).width(Length::Fill).push(body(e.title.clone()));
                let mut when = td::when_words(e, self.now);
                if !e.place.is_empty() {
                    when.push_str(&format!(" \u{00b7} {}", e.place));
                }
                words = words.push(small(when));
                c = c.push(row![symbol("appointment-soon-symbolic", 16, Tone::Good), words].spacing(12).align_y(Alignment::Center).padding([4, 6]));
            }
        }
        // Done today, so a tick can be taken back.
        let done: Vec<&td::Item> = t.items.iter().filter(|i| i.done > 0).collect();
        if !done.is_empty() {
            c = c.push(bold("Done today"));
            for i in done {
                let what = if i.outcome.is_empty() { i.title.clone() } else { format!("{} \u{00b7} {}", i.title, i.outcome) };
                let mut r = row![symbol("object-select-symbolic", 16, Tone::Good), small(what).width(Length::Fill)].spacing(10).align_y(Alignment::Center);
                if i.outcome != "Sent" {
                    r = r.push(quiet("Undo", Some(Msg::TodayDone(i.id.clone(), false))));
                }
                c = c.push(container(r).padding([2, 6]));
            }
        }
        // Helpers and overnight work that finished.
        for h in self.helpers.iter().filter(|j| j.done) {
            c = c.push(body(format!("Finished: {}", if h.title.is_empty() { &h.task } else { &h.title })).tone(Tone::Good));
        }
        c.into()
    }

    /// A mail on one line; pressing it shows the reply, or why it is here.
    fn today_item<'a>(&'a self, i: &'a td::Item) -> Element<'a, Msg> {
        let editing = self.today_edit.as_ref().is_some_and(|e| e.0 == i.id);
        let open = editing || self.today_open.as_ref() == Some(&i.id);
        let more = i.draft.is_some() || !i.why.is_empty();
        let who = [i.from.as_str(), if i.draft.is_some() { "reply ready" } else { "" }].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" \u{b7} ");
        let mut head = row![label(i.title.clone(), who)].spacing(12).align_y(Alignment::Center);
        if more {
            head = head.push(symbol(if open { "pan-up-symbolic" } else { "pan-down-symbolic" }, 16, Tone::Plain));
        }
        let head = cosmic::widget::button::custom(head).class(ui::plain()).padding(0).width(Length::Fill).on_press_maybe((more && !editing).then(|| Msg::TodayOpen(i.id.clone())));
        let mut line = row![head].spacing(8).align_y(Alignment::Center);
        if i.draft.is_none() {
            line = line.push(icon_btn("object-select-symbolic", "Done", false, Some(Msg::TodayDone(i.id.clone(), true))));
        }
        let mut col = Column::new().spacing(8).push(line);
        if !open {
            return card(col).into();
        }
        if !i.why.is_empty() {
            col = col.push(small(i.why.clone()));
        }
        let sending = self.today_sending.as_deref() == Some(i.id.as_str());
        match (&i.draft, &self.today_edit) {
            (Some(_), Some((id, content))) if id == &i.id => {
                col = col.push(container(ui::lines(content).on_action(Msg::TodayEditAct).height(Length::Shrink)).max_height(260));
                col = col.push(row![fill(), btn("Cancel", Some(Msg::TodayEditCancel)), go("Keep", Some(Msg::TodayEditSave))].spacing(8));
            }
            (Some(d), _) => {
                col = col.push(small(format!("Draft to {}", td::name_of(&d.to))));
                col = col.push(ui::inset(body(d.body.clone())));
                col = col.push(row![
                    fill(),
                    quiet("Skip", (!sending).then(|| Msg::TodayDone(i.id.clone(), true))),
                    btn("Edit", self.can_edit_reply(&i.id).then(|| Msg::TodayEdit(i.id.clone()))),
                    go(if sending { "Sending\u{2026}" } else { "Send" }, (!sending && self.today_sending.is_none()).then(|| Msg::TodaySend(i.id.clone()))),
                ].spacing(8).align_y(Alignment::Center));
            }
            (None, _) => {}
        }
        card(col).into()
    }

    fn project_sheet(&self, id: &str) -> Element<'_, Msg> {
        let told = column![
            bold("Instructions"),
            small("Every chat in this project starts with these."),
            ui::lines(&self.proj_text).on_action(Msg::ProjText).placeholder("For example: I garden in zone 5b, raised beds, no pesticides.").height(140),
        ]
        .spacing(8);
        let mut files = column![bold("Files"), small("Every chat in this project can read them.")].spacing(8);
        for f in ai::project_files(&self.home, id) {
            let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let mut r = row![symbol("text-x-generic-symbolic", 16, Tone::Accent), body(name.clone()).width(Length::Fill)].spacing(8).align_y(Alignment::Center);
            if self.busy.is_none() {
                r = r.push(icon_btn("edit-delete-symbolic", "Remove", false, Some(sure(&format!("Remove {name} from the project?"), "This project's copy is deleted. The file you added it from stays.", "Remove", Msg::ProjRemoveFile(name.clone())))));
            }
            files = files.push(r);
        }
        files = files.push(row![btn("Add files\u{2026}", Some(Msg::ProjAddFile)), btn("Export\u{2026}", Some(Msg::ProjExport))].spacing(6));
        let mut c = column![ui::named("proj-name", field("Name", &self.proj_name).on_input(Msg::ProjName)), told, files].spacing(20);
        if let Some(n) = self.notice.as_ref().filter(|_| self.core.window.context_is_overlay) {
            c = c.push(body(n.clone()).tone(Tone::Warn));
        }
        if self.busy.is_some() {
            c = c.push(small("Stop the current answer to remove files or delete this project."));
        }
        let delete = ui::danger("Delete project", self.busy.is_none().then(|| sure(&format!("Delete the project \u{201c}{}\u{201d}?", self.proj_name), "Its instructions and files are gone for good. Its chats stay in the list.", "Delete", Msg::ProjDelete)));
        c = c.push(row![delete, fill(), go("Save", Some(Msg::ProjSave))].align_y(Alignment::Center));
        c.into()
    }
}
