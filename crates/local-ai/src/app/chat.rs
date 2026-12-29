//! The window itself: the chats down the side, the menus at the top, the
//! chat in the middle and the box to write in at the bottom.

use super::*;
use cosmic::iced::widget::{column, row};
use cosmic::widget::id_container;

impl App {
    // ------------------------------------------------------------ the side

    /// Chats and projects down the side, or Settings' parts while it is open.
    pub(super) fn side(&self) -> Element<'_, Msg> {
        let s = theme::spacing();
        let inside: Element<Msg> = if self.sheet == Sheet::Settings { self.settings_side() } else { self.chats_side() };
        container(inside).padding(s.space_xxs).width(280).height(Length::Fill).class(theme::Container::custom(cosmic::widget::nav_bar::nav_bar_style)).into()
    }

    fn settings_side(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(4);
        if idea(4) {
            for (name, i, tabs) in GROUPS {
                c = c.push(ui::nav_item(side_row(i, name), tabs.contains(&self.tab), Msg::SettingsTab(tabs[0])));
            }
        } else {
        for (t, name, i) in TABS {
            c = c.push(ui::nav_item(side_row(i, name), self.tab == t, Msg::SettingsTab(t)));
        }
        }
        // Eleven parts are more than a low window holds: the list scrolls.
        column![ui::nav_item(side_row("go-previous-symbolic", "Back to chats"), false, Msg::Sheet(Sheet::None)), ui::rule(), scrollable(c).spacing(4).height(Length::Fill)].spacing(8).into()
    }

    fn chats_side(&self) -> Element<'_, Msg> {
        let mut top = Column::new().spacing(4);
        if ideal('s') {
            top = top.push(row![ui::nav_item(side_row("list-add-symbolic", "New chat"), false, Msg::NewChat), icon_btn("security-high-symbolic", "Private chat", self.chat.temporary, Some(Msg::TempChat)), icon_btn("edit-find-symbolic", "Search chats", false, Some(Msg::Sheet(Sheet::Search)))].spacing(2).align_y(Alignment::Center));
        } else {
        top = top.push(ui::nav_item(side_row("list-add-symbolic", "New chat"), false, Msg::NewChat));
        top = top.push(ui::nav_item(side_row("security-high-symbolic", "Private chat"), self.chat.temporary, Msg::TempChat));
        top = top.push(ui::nav_item(side_row("edit-find-symbolic", "Search chats"), self.sheet == Sheet::Search, Msg::Sheet(Sheet::Search)));
        }
        let waiting = self.today.waiting();
        let today = if waiting > 0 { format!("Today \u{00b7} {waiting}") } else { "Today".to_string() };
        top = top.push(ui::nav_item(side_row("task-due-symbolic", today), self.sheet == Sheet::Today, Msg::Sheet(Sheet::Today)));

        let mut p = Column::new().spacing(4);
        for x in &self.projects {
            let on = self.in_project.as_deref() == Some(x.id.as_str()) || (self.chat.project == x.id && !self.chat.msgs.is_empty());
            let r = row![container(project_dot(x.color, 10.0)).center_x(16), ui::one_line(body(x.name.clone())).width(Length::Fill)].spacing(12).align_y(Alignment::Center);
            p = p.push(ui::nav_item(r, on, Msg::OpenProject(x.id.clone())));
        }
        p = p.push(ui::nav_item(side_row("folder-new-symbolic", "New project"), false, Msg::NewProject));
        // Many projects scroll by themselves, so the chats stay in sight.
        let p: Element<Msg> = if self.projects.len() > 5 && self.window_height >= 760.0 { scrollable(p).spacing(4).height(ui::px(20.0) * 6.0 + 100.0).into() } else { p.into() };

        let mut list = Column::new().spacing(4);
        let mut last = "";
        for ch in self.chats.iter().take(200) {
            if idea(5) {
                let g = if ch.pinned { "Pinned" } else { match ch.updated { 3 => "Today", 2 => "Yesterday", _ => "Earlier" } };
                if g != last { list = list.push(container(small(g)).padding(ui::sides(10.0, 12.0, 2.0, 12.0))); last = g; }
            }
            list = list.push(self.chat_row(ch));
        }
        if self.chats.is_empty() {
            list = list.push(container(small("Your chats will be here.")).padding([6, 12]));
        }
        // In a low window there is no room for the chats by themselves: then
        // everything above Settings scrolls as one.
        let low = self.window_height < 560.0 + ui::px(20.0) * 2.0 * self.projects.len().min(5) as f32;
        let chats: Element<Msg> = if low {
            scrollable(column![top, heading("Projects"), p, heading("Chats"), list].spacing(4)).spacing(4).height(Length::Fill).into()
        } else {
            column![top, heading("Projects"), p, if idea(5) { Element::from(Space::new()) } else { heading("Chats") }, scrollable(list).spacing(4).height(Length::Fill)].spacing(4).height(Length::Fill).into()
        };
        column![chats, ui::rule(), ui::nav_item(side_row("emblem-system-symbolic", "Settings"), false, Msg::Sheet(Sheet::Settings))].spacing(4).into()
    }

    /// One chat in the list: its name, a ⋯ button on the one pointed at
    /// (always on a narrow window), and its menu when open.
    fn chat_row<'a>(&'a self, ch: &'a ChatInfo) -> Element<'a, Msg> {
        let on = ch.id == self.chat.id;
        let menu = self.chat_menu.as_ref().filter(|m| m.0 == ch.id).map(|m| m.1);
        if let Some((id, t)) = &self.renaming {
            if *id == ch.id {
                return ui::named("rename", field("Chat name", t).on_input(Msg::RenameText).on_submit(|_| Msg::RenameDone));
            }
        }
        let mut r = Row::new().spacing(8).align_y(Alignment::Center);
        if ch.pinned {
            r = r.push(symbol("pin-symbolic", 14, Tone::Plain));
        }
        if let Some(p) = self.projects.iter().find(|p| p.id == ch.project) {
            r = r.push(project_dot(p.color, 8.0));
        }
        r = r.push(ui::one_line(body(if ch.title.is_empty() { "Chat".to_string() } else { ch.title.clone() })).width(Length::Fill));
        let show_more = on || menu.is_some() || self.core.is_condensed() || self.hover_chat.as_deref() == Some(ch.id.as_str());
        let more: Element<Msg> = if show_more { icon_btn("view-more-horizontal-symbolic", "Rename, move, delete", menu.is_some(), Some(Msg::ChatMenu(Some(ch.id.clone())))) } else { Space::new().width(32).height(32).into() };
        let line = row![ui::nav_item(r, on, Msg::OpenChat(ch.id.clone())), more].align_y(Alignment::Center);
        let line = mouse_area(line).on_enter(Msg::HoverChat(Some(ch.id.clone()))).on_exit(Msg::HoverChat(None)).on_right_press(Msg::ChatMenu(Some(ch.id.clone())));
        let mut pop = popover(line).position(popover::Position::Bottom).on_close(Msg::ChatMenu(None));
        if let Some(part) = menu {
            pop = pop.popup(ui::floating(id_container(self.chat_menu_view(ch, part), Id::new(keys::MENU))).width(264));
        }
        pop.into()
    }

    fn chat_menu_view<'a>(&'a self, ch: &'a ChatInfo, part: MenuPart) -> Element<'a, Msg> {
        let item = |i: &'static str, t: &str, m: Msg| ui::menu_item(side_row(i, t), Some(m));
        let id = ch.id.clone();
        let mut m = Column::new().spacing(2);
        match part {
            MenuPart::Main => {
                m = m.push(item("edit-symbolic", "Rename", Msg::RenameStart(id.clone())));
                m = m.push(item("pin-symbolic", if ch.pinned { "Unpin" } else { "Pin" }, Msg::PinChatId(id.clone())));
                m = m.push(ui::menu_item(row![side_row("folder-symbolic", "Move to project"), fill(), symbol("go-next-symbolic", 16, Tone::Plain)].align_y(Alignment::Center), Some(Msg::MenuPart(MenuPart::Move))));
                m = m.push(item("document-save-symbolic", "Export as Markdown", Msg::ExportChatId(id.clone())));
                m = m.push(ui::rule());
                m = m.push(ui::menu_item(ui::said("edit-delete-symbolic", Tone::Bad, body("Delete")), Some(Msg::MenuPart(MenuPart::Delete))));
            }
            MenuPart::Move => {
                m = m.push(item("go-previous-symbolic", "Move to project", Msg::MenuPart(MenuPart::Main)));
                m = m.push(ui::rule());
                for p in &self.projects {
                    let mut r = row![project_dot(p.color, 10.0), body(p.name.clone()).width(Length::Fill)].spacing(12).align_y(Alignment::Center);
                    if p.id == ch.project {
                        r = r.push(symbol("object-select-symbolic", 16, Tone::Accent));
                    }
                    m = m.push(ui::menu_item(r, Some(Msg::MoveChat(id.clone(), p.id.clone()))));
                }
                if self.projects.is_empty() {
                    m = m.push(container(small("No projects yet. Make one with New project.")).padding([6, 12]));
                }
                if !ch.project.is_empty() {
                    m = m.push(item("window-close-symbolic", "Out of its project", Msg::MoveChat(id.clone(), String::new())));
                }
            }
            MenuPart::Delete => {
                m = m.push(container(body("Delete this chat? It can't be brought back.")).padding([6, 12]));
                m = m.push(container(ui::buttons(vec![ui::danger("Delete", Some(Msg::DeleteChatId(id.clone()))), quiet("Keep it", Some(Msg::ChatMenu(None)))])).padding([4, 8]));
            }
        }
        m.into()
    }

    // ------------------------------------------------------------ the top

    /// The model and how hard it thinks: at the start of the window's bar,
    /// or under it when there is no room there.
    pub(super) fn model_bar(&self) -> Vec<Element<'_, Msg>> {
        if self.models.is_empty() {
            return vec![body(if self.loaded { "No models yet" } else { "Looking for models\u{2026}" }).into()];
        }
        // Just a mark and the name (5.91): what each model is for is in the menu.
        let (mark, tone, name) = if self.auto() {
            ("chat-symbolic", Tone::Plain, "Auto".to_string())
        } else {
            match self.model() {
                Some(m) if m.online => ("web-browser-symbolic", Tone::Warn, m.label()),
                Some(m) => ("computer-symbolic", Tone::Plain, m.label()),
                None => ("computer-symbolic", Tone::Plain, "Choose model".into()),
            }
        };
        let face = row![symbol(mark, 16, tone), container(ui::one_line(bold(name))).max_width(self.name_room()), symbol("pan-down-symbolic", 16, Tone::Plain)].spacing(8).align_y(Alignment::Center);
        let face = if ideal('m') { row![symbol(mark, 16, tone), bold(self.model().map(|m| m.label()).unwrap_or_default()), small(EFFORTS[self.chat.effort.min(2) as usize]), symbol("pan-down-symbolic", 16, Tone::Plain)].spacing(8).align_y(Alignment::Center) } else { face };
        let mut out = vec![self.menu_button(Popup::Model, face, 380.0)];
        if ideal('m') { return out; }
        if self.auto() || self.model().map(|m| m.think).unwrap_or(false) {
            let face = row![body(EFFORTS[self.chat.effort.min(2) as usize]), symbol("pan-down-symbolic", 16, Tone::Plain)].spacing(4).align_y(Alignment::Center);
            out.push(self.menu_button(Popup::Effort, face, 320.0));
        }
        out
    }

    /// How wide the model's name may be, so that what stands beside it keeps
    /// its place: a long name is cut off, the rest never is.
    fn name_room(&self) -> f32 {
        let side = if self.core.nav_bar_active() && !self.core.is_condensed() { 296.0 } else { 0.0 };
        (self.width - side - if self.narrow() { 190.0 + ui::px(90.0) } else { 420.0 + ui::px(160.0) }).clamp(60.0, 320.0)
    }

    /// Where the answers come from, and the tools of this chat.
    pub(super) fn tools_bar(&self) -> Vec<Element<'_, Msg>> {
        // Online or not, at a glance.
        let online = !self.auto() && self.model().map(|m| m.online).unwrap_or(false);
        let (words, tone) = if online { ("Online", Tone::Warn) } else if !self.auto() && self.model().is_none() { ("No selection", Tone::Plain) } else { ("On this computer", Tone::Good) };
        let mark = ui::dot(8.0, move |t| tone.color(t).unwrap_or(t.cosmic().palette.neutral_6.into()));
        let mut out: Vec<Element<Msg>> = Vec::new();
        if ideal('r') {
            let odd = ideal('R');
            if odd {
                let mark = ui::dot(8.0, move |t| Tone::Warn.color(t).unwrap_or_default());
                out.push(container(row![mark, small("Online")].spacing(8).align_y(Alignment::Center)).padding([4, 8]).into());
            }
            let mut face = Row::new().spacing(8).align_y(Alignment::Center).push(symbol("preferences-other-symbolic", 16, Tone::Plain));
            if odd {
                face = face.push(body("2 tools off").tone(Tone::Accent));
            }
            out.push(self.menu_button(Popup::Tools, face, 380.0));
            return out;
        }
        if self.narrow() {
            out.push(cosmic::widget::tooltip(container(mark).padding(6), small(words), cosmic::widget::tooltip::Position::Bottom).into());
        } else {
            if ideal('p') {
                let on = self.prefs.offline;
                out.push(container(row![symbol(if on { "airplane-mode-symbolic" } else { "airplane-mode-disabled-symbolic" }, 16, if on { Tone::Accent } else { Tone::Plain }), body("Offline"), ui::flip(on, Msg::PrefOffline)].spacing(10).align_y(Alignment::Center)).padding([4, 12]).into());
            } else {
            out.push(container(row![mark, small(words)].spacing(8).align_y(Alignment::Center)).padding([4, 8]).into());
            }
        }
        if self.chat.temporary {
            out.push(body("Private").tone(Tone::Warn).into());
        }
        let mut face = Row::new().spacing(8).align_y(Alignment::Center).push(symbol("preferences-other-symbolic", 16, Tone::Plain));
        if !self.narrow() {
            face = face.push(body("Tools"));
        }
        out.push(self.menu_button(Popup::Tools, face.push(ui::one_line(body(self.tools_on().to_string())).tone(Tone::Accent)), 380.0));
        out
    }

    /// A button that opens one of the menus under it.
    fn menu_button<'a>(&'a self, p: Popup, face: impl Into<Element<'a, Msg>>, width: f32) -> Element<'a, Msg> {
        let open = self.popup == p && self.sheet == Sheet::None;
        let b = cosmic::widget::button::custom(face).class(theme::Button::Text).selected(open).padding([6, 12]).on_press(Msg::Popup(p));
        let mut pop = popover(b).position(popover::Position::Bottom).on_close(Msg::Popup(Popup::None));
        if open {
            // Never higher or wider than the window has room for.
            let room = (self.window_height - 120.0).clamp(200.0, 620.0);
            let menu = container(id_container(scrollable(self.menu(p)), Id::new(keys::MENU))).max_height(room);
            pop = pop.popup(ui::floating(menu).width(width.min(self.width - 16.0)));
        }
        pop.into()
    }

    /// What is in the menus: models, effort, tools, and who else to ask.
    fn menu(&self, p: Popup) -> Element<'_, Msg> {
        let line = |sel: bool, name: Element<'static, Msg>, what: String, m: Msg| -> Element<'static, Msg> {
            let mut r = row![column![name, small(what)].spacing(2).width(Length::Fill)].spacing(12).align_y(Alignment::Center);
            if sel {
                r = r.push(symbol("object-select-symbolic", 16, Tone::Accent));
            }
            ui::menu_item(r, Some(m))
        };
        let head = |t: &'static str| container(bold(t)).padding(ui::sides(8.0, 12.0, 2.0, 12.0));
        let about = |t: &'static str, what: &'static str| container(column![bold(t), small(what)].spacing(2)).padding(ui::sides(8.0, 12.0, 4.0, 12.0));
        let more = |t: &'static str, m: Msg| ui::menu_item(body(t).tone(Tone::Accent), Some(m));
        let mut c = Column::new().spacing(2);
        match p {
            Popup::Model => {
                if ideal('m') {
                    c = c.push(head("How hard it thinks"));
                    let e = self.chat.effort.min(2) as usize;
                    let picks: Vec<Element<Msg>> = EFFORTS.iter().enumerate().map(|(i, n)| ui::pick(*n, i == e, Some(Msg::PickEffort(n)))).collect();
                    c = c.push(container(Row::with_children(picks).spacing(6)).padding(ui::sides(4.0, 12.0, 2.0, 12.0)));
                    c = c.push(container(small("Thinks briefly when it helps. Right for most things")).padding(ui::sides(0.0, 12.0, 8.0, 12.0)));
                    c = c.push(ui::rule());
                }
                let locals: Vec<&Model> = self.models.iter().filter(|m| !m.online).collect();
                if locals.len() >= 2 {
                    c = c.push(head("Let Local AI choose"));
                    c = c.push(line(self.auto(), body("Auto").into(), "Quick questions go to the quick model, hard ones to the most capable".into(), Msg::PickModel(Pick { id: "auto".into(), label: "Auto".into() })));
                }
                let cur = if self.auto() { String::new() } else { self.model().map(|m| m.id.clone()).unwrap_or_default() };
                let named = |m: &Model| -> Element<'static, Msg> {
                    let mut n = Row::new().spacing(8).align_y(Alignment::Center).push(body(m.label()));
                    if m.online {
                        n = n.push(small("Online").tone(Tone::Warn));
                    }
                    n.wrap().into()
                };
                if !locals.is_empty() {
                    c = c.push(head("On this computer"));
                    for m in &locals {
                        let mut what = if m.bytes > 0 { format!("{} \u{00b7} {}", m.about(), gb(m.bytes)) } else { m.about() };
                        if self.too_big(m) {
                            what.push_str(" \u{00b7} May not fit in this computer's memory");
                        } else if m.bytes >= ai::BIG_BRAIN {
                            what.push_str(" \u{00b7} Big brain: slow, for hard questions");
                        }
                        c = c.push(line(cur == m.id, named(m), what, Msg::PickModel(Pick { id: m.id.clone(), label: m.label() })));
                    }
                }
                let online: Vec<&Model> = self.models.iter().filter(|m| m.online).collect();
                if !online.is_empty() {
                    c = c.push(head("Online \u{00b7} uses your own keys"));
                    for m in online {
                        c = c.push(line(cur == m.id, named(m), m.about(), Msg::PickModel(Pick { id: m.id.clone(), label: m.label() })));
                    }
                }
                c = c.push(ui::rule()).push(more("Get or remove models\u{2026}", Msg::Sheet(Sheet::Models)));
            }
            Popup::Effort => {
                const WHAT: [&str; 3] = ["Answers straight away, without thinking first", "Thinks briefly when it helps. Right for most things", "Works it through before answering. Slower, more careful"];
                for (i, e) in EFFORTS.iter().enumerate() {
                    c = c.push(line(self.chat.effort.min(2) as usize == i, body(*e).into(), WHAT[i].into(), Msg::PickEffort(e)));
                }
            }
            Popup::Tools => {
                c = c.push(about("Tools for this chat", "All on unless you switch one off here"));
                for (k, name, what) in discovery_core::localai_tools::SWITCHES {
                    let (on, why) = self.tool_state(k);
                    let press = why.is_none().then_some(Msg::ChatTool(k, !on));
                    let tg = toggler(on).on_toggle_maybe(why.is_none().then_some(move |v| Msg::ChatTool(k, v)));
                    c = c.push(ui::menu_item(row![symbol(tool_icon(k), 16, Tone::Plain), label(name, why.unwrap_or(what)), tg].spacing(12).align_y(Alignment::Center), press));
                }
                c = c.push(ui::rule());
                let offline = row![symbol("airplane-mode-symbolic", 16, Tone::Plain), label("Offline only", "Nothing leaves this computer: web search, weather and online models pause"), toggler(self.prefs.offline).on_toggle(Msg::PrefOffline)];
                c = c.push(ui::menu_item(offline.spacing(12).align_y(Alignment::Center), Some(Msg::PrefOffline(!self.prefs.offline))));
                c = c.push(more("Choose library books, folders and more\u{2026}", Msg::OpenSettingsAt(Tab::Tools)));
            }
            Popup::AskOther => {
                c = c.push(about("Ask another model", "Asks your last question again. This chat goes over the internet to the one you pick."));
                for m in self.models.iter().filter(|m| m.online) {
                    c = c.push(line(false, body(m.label()).into(), m.about(), Msg::AskWith(m.id.clone())));
                }
                c = c.push(ui::rule()).push(more("Add ChatGPT, DeepSeek and others\u{2026}", Msg::AddOnline));
            }
            // A question in the middle of the window (dialog_view).
            Popup::ConfirmOnline | Popup::Sure | Popup::None => {}
        }
        c.into()
    }

    pub(super) fn dialog_view(&self) -> Option<Element<'_, Msg>> {
        if let Some(s) = self.sure.as_ref().filter(|_| self.popup == Popup::Sure) {
            let d = cosmic::widget::dialog()
                .title(s.title.clone())
                .control(body(s.what.clone()))
                .primary_action(ui::danger(s.yes, Some(Msg::SureYes)))
                .secondary_action(btn("Cancel", Some(Msg::Popup(Popup::None))));
            return Some(d.into());
        }
        if let Some(d) = self.pull_dialog() {
            return Some(d);
        }
        let p = self.online_choice.as_ref().filter(|_| self.popup == Popup::ConfirmOnline)?;
        let d = cosmic::widget::dialog()
            .title("Switch to an online model?")
            .control(body(format!("Sending a message to {} can share this conversation and attachments over the internet.", p.label)))
            .primary_action(go("Use online model", Some(Msg::ConfirmOnline(self.chat.id.clone(), p.id.clone()))))
            .secondary_action(btn("Cancel", Some(Msg::Popup(Popup::None))));
        Some(d.into())
    }

    // ------------------------------------------------------------ the chat

    pub fn page(&self) -> Element<'_, Msg> {
        if self.sheet == Sheet::Settings {
            return self.settings_page();
        }
        // Every part has its place, also while there is nothing in it: a part
        // that moves up or down starts anew, so the chat would lose its place
        // and the box the keyboard.
        fn slot<'a>(e: Option<Element<'a, Msg>>) -> Element<'a, Msg> {
            container(e.unwrap_or_else(|| Space::new().into())).into()
        }
        let bar = self.narrow().then(|| {
            let r = Row::with_children(self.model_bar()).push(fill());
            self.tools_bar().into_iter().fold(r, |r, e| r.push(e)).spacing(4).align_y(Alignment::Center).padding([4, 4]).into()
        });
        let jump = (!self.follow_reply && !self.chat.msgs.is_empty()).then(|| container(btn("Jump to latest", Some(Msg::JumpLatest))).center_x(Length::Fill).padding([4, 0]).into());
        let note = self.note();
        let timers = self.timers_row().map(|t| container(t).center_x(Length::Fill).into());
        // Each in a named box of its own: a part that scrolls takes over the
        // name of the one that was in its place, and then nothing finds the
        // chat to follow an answer down. (A plain container around it would go
        // by the same name, and one of the two would lose its state.)
        let chat = if self.chat.msgs.is_empty() { id_container(self.empty_view(), Id::new("empty-page")) } else { id_container(self.messages_view(), Id::new("chat-page")) };
        column![slot(bar), Element::from(chat), slot(jump), slot(note), slot(timers), slot(self.recording_bar()), self.composer()].width(Length::Fill).height(Length::Fill).into()
    }

    /// A small note at the foot of the page, wherever that is scrolled to.
    fn note(&self) -> Option<Element<'_, Msg>> {
        let n = self.notice.as_ref()?;
        // Long words take the width there is, after the button beside them.
        let words = body(n.clone());
        let words = if n.chars().count() > 30 { words.width(Length::Fill) } else { words };
        let note = row![words, icon_btn("window-close-symbolic", "Close", false, Some(Msg::Note(String::new())))].spacing(8).align_y(Alignment::Center);
        Some(container(ui::floating(note).padding(ui::sides(4.0, 4.0, 4.0, 16.0)).max_width(640)).center_x(Length::Fill).padding([4, 14]).into())
    }

    fn empty_view(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(12).align_x(Alignment::Center).max_width(560);
        let line = |s: String| body(s).align_x(Alignment::Center).width(Length::Fill);
        if let Some(p) = self.in_project.as_ref().and_then(|id| self.projects.iter().find(|p| &p.id == id)) {
            c = c.push(project_dot(p.color, 16.0));
            c = c.push(title(p.name.clone()).align_x(Alignment::Center));
            let n = ai::project_files(&self.home, &p.id).len();
            c = c.push(line(format!("Chats here follow this project's instructions{}.", if n > 0 { format!(" and can read its {n} file{}", if n == 1 { "" } else { "s" }) } else { String::new() })));
            let mut chips = vec![btn("Instructions and files", Some(Msg::Sheet(Sheet::Project(p.id.clone()))))];
            for ch in self.chats.iter().filter(|c| c.project == p.id).take(4) {
                chips.push(btn(ch.title.clone(), Some(Msg::OpenChat(ch.id.clone()))));
            }
            c = c.push(ui::buttons(chips));
        } else if self.loaded && self.models.is_empty() {
            c = c.push(title("No models yet"));
            c = c.push(line(if ai::ollama_up() { "Download one to start chatting. It stays on this computer." } else { "Local AI is still starting up. If this stays, restart the computer." }.into()));
            c = c.push(go("Get a model", Some(Msg::Sheet(Sheet::Models))));
        } else {
            if !self.chat.temporary {
                if let Some(b) = self.brief_card() {
                    c = c.push(b);
                }
            }
            c = c.push(title(if self.chat.temporary { "A private chat" } else { "What can I help with?" }).align_x(Alignment::Center));
            if ideal('c') {
                let tile = |i: &'static str, t: &'static str, w: &'static str| -> Element<'_, Msg> {
                    let inside = row![symbol(i, 24, Tone::Accent), column![bold(t), small(w)].spacing(2).width(Length::Fill)].spacing(14).align_y(Alignment::Center);
                    cosmic::widget::button::custom(inside).class(theme::Button::ListItem([12.0; 4])).padding([14, 16]).width(Length::Fill).on_press(Msg::NewChat).into()
                };
                let g = column![
                    row![tile("input-mouse-symbolic", "Do it on my computer", "It clicks and types for you"), tile("text-x-generic-symbolic", "Ask about a file", "Pick one, then ask")].spacing(10),
                    row![tile("media-record-symbolic", "Record a meeting", "Notes and to-dos after"), tile("system-search-symbolic", "Research a topic", "Reads the web, with sources")].spacing(10),
                    row![tile("edit-symbolic", "Fix my writing", "Paste it in"), tile("office-calendar-symbolic", "Do it every day", "A job at a time you set")].spacing(10),
                ].spacing(10);
                c = c.push(container(card(g).padding(8)).padding([8, 0]));
            }
            c = c.push(line(if self.chat.temporary {
                "Nothing here is saved or remembered, and it's gone when you leave it.".to_string()
            } else if self.auto() {
                "Auto picks the quick model for quick questions and the most capable one for hard ones, all on this computer.".to_string()
            } else {
                match self.model() {
                    Some(m) if m.online => format!("Answers come from {} over the internet.", m.label()),
                    Some(m) => format!("Answers come from {} on this computer.", m.label()),
                    None => String::new(),
                }
            }));
        }
        // A low window scrolls rather than cutting the brief off.
        let c = container(c).center_x(Length::Fill).padding(20);
        container(scrollable(c)).center_y(Length::Fill).width(Length::Fill).into()
    }

    pub(super) fn messages_view(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(18).padding(ui::sides(16.0, 18.0, 20.0, 18.0)).max_width(col_w());
        let n = self.chat.msgs.len();
        // Measure wrapped rows once. Keep exact space for distant messages so
        // scrolling and text selection near the viewport remain stable.
        let mut top = 16.0;
        let mut heights = self.row_heights.borrow_mut();
        heights.resize(n, 0.0);
        let total = heights.iter().sum::<f32>() + n.saturating_sub(1) as f32 * 18.0 + 36.0;
        let bottom = if self.follow_reply { total } else { self.chat_offset + self.window_height };
        for (i, m) in self.chat.msgs.iter().enumerate() {
            let h = heights[i];
            let editing = self.editing.as_ref().is_some_and(|(index, _)| *index == i);
            if n > 24 && !editing && i + 2 < n && outside_chat(top, h, bottom, self.window_height) {
                c = c.push(Space::new().width(Length::Fill).height(h));
            } else {
                let row = if m.user { self.user_view(i, m) } else { self.answer_view(i, m, i + 1 == n) };
                if n > 24 {
                    let marker: Element<'_, Msg> = Element::new(RowMeasure(i, &self.row_heights));
                    c = c.push(stack![row, marker]);
                } else {
                    c = c.push(row);
                }
            }
            top += h + 18.0;
        }
        drop(heights);
        for card in [self.helpers_card(), self.plan_card(), self.computer_card(), self.offer_card(), self.skill_card()].into_iter().flatten() {
            c = c.push(card);
        }
        scrollable(container(c).center_x(Length::Fill)).id(Id::new("chat")).height(Length::Fill)
            .on_scroll(|v| {
                let y = v.absolute_offset().y;
                Msg::ChatScrolled(y, v.content_bounds().height - v.bounds().height - y)
            }).into()
    }

    fn user_view<'a>(&'a self, i: usize, m: &'a Turn) -> Element<'a, Msg> {
        if let Some((e, t)) = &self.editing {
            if *e == i {
                return column![
                    ui::named("edit", field("Your message", t).on_input(Msg::EditText).on_submit(|_| Msg::EditSend)),
                    ui::ending(vec![btn("Cancel", Some(Msg::EditCancel)), go("Send", Some(Msg::EditSend))])
                ]
                .spacing(8)
                .into();
            }
        }
        let mut b = Column::new().spacing(8);
        for a in &m.attachments {
            if sound::is_sound(Path::new(&a.path)) {
                // To listen back to it.
                b = b.push(with_icon("audio-volume-high-symbolic", a.name.clone(), false, Some(Msg::OpenFile(a.path.clone()))));
                continue;
            }
            b = b.push(ui::said(if a.image { "image-x-generic-symbolic" } else { "text-x-generic-symbolic" }, Tone::Plain, body(a.name.clone())));
        }
        if !m.text.is_empty() {
            match self.md.get(i) {
                Some(items) if !items.is_empty() => b = b.push(md_view(items, i, self.copied)),
                _ => b = b.push(rich::rich::<String, Msg>(vec![cosmic::iced::advanced::text::Span::new(m.text.clone())]).size(ui::px(READ))),
            }
        }
        let bubble = container(b).padding([10, 14]).max_width(560).class(theme::Container::Card);
        let acts = ui::ending(vec![quiet(if self.copied == Some(i) { "Copied" } else { "Copy" }, Some(Msg::CopyTurn(i))), quiet("Edit", self.busy.is_none().then_some(Msg::EditStart(i)))]);
        let acts = if ideal('l') && i == 0 { ui::ending(vec![quiet("Copy", Some(Msg::CopyTurn(i))), quiet("Edit", Some(Msg::EditStart(i))), quiet(if ideal('L') { "Remembered" } else { "Remember" }, Some(Msg::CopyTurn(i)))]) } else { acts };
        let acts: Element<Msg> = if ideal('h') && hover() != Some(i) { Space::new().height(32).into() } else { acts.into() };
        column![container(bubble).width(Length::Fill).align_x(Alignment::End), acts].spacing(2).into()
    }

    fn answer_view<'a>(&'a self, i: usize, m: &'a Turn, last: bool) -> Element<'a, Msg> {
        let mut c = Column::new().spacing(8).width(Length::Fill);
        let busy_here = last && self.busy.is_some();
        if !m.thinking.is_empty() {
            let open = self.think_open.contains(&i);
            let words = if busy_here && m.text.is_empty() { "Thinking\u{2026}" } else if open { "Hide thinking" } else { "Show thinking" };
            c = c.push(with_icon(if open { "pan-up-symbolic" } else { "pan-down-symbolic" }, words, false, Some(Msg::ThinkToggle(i))));
            if open {
                c = c.push(ui::inset(small(m.thinking.trim().to_string())));
            }
        }
        // What it used, as one quiet line each; a made file shows as its card below instead.
        for t in m.tools.iter().filter(|t| !(matches!(t.name.as_str(), "save_file" | "edit_file") && !m.files.is_empty())) {
            c = c.push(row![symbol("object-select-symbolic", 16, Tone::Good), small(t.words.clone())].spacing(8).align_y(Alignment::Center));
        }
        if let Some(items) = self.md.get(i) {
            if !items.is_empty() {
                c = c.push(md_view(items, i, self.copied));
            }
        }
        if busy_here && !self.status.is_empty() {
            let drawing = ["draw", "picture"].iter().any(|w| self.status.to_lowercase().contains(w));
            c = c.push(ui::said(if drawing { "image-x-generic-symbolic" } else { "chat-symbolic" }, Tone::Accent, body(self.status.clone())));
        } else if busy_here && m.text.is_empty() && m.thinking.is_empty() {
            c = c.push(body(if m.tools.is_empty() { "\u{2026}" } else { "Working\u{2026}" }));
        }
        for f in &m.files {
            c = c.push(self.file_card(f));
        }
        if !m.sources.is_empty() {
            c = c.push(column![small("From your files"), ui::buttons(m.sources.iter().map(|s| self.source_card(s)).collect())].spacing(4));
        }
        if !m.error.is_empty() {
            c = c.push(body(m.error.clone()).tone(Tone::Bad));
        }
        if m.stopped {
            c = c.push(small("Stopped."));
        }
        // Notes on a recording: what was promised can go on the Today list.
        let recording = !busy_here && i > 0 && self.chat.msgs[i - 1].attachments.iter().any(|a| sound::is_sound(Path::new(&a.path)));
        let todos = if recording { sound::to_dos(&m.text).len() } else { 0 };
        if todos > 0 {
            c = c.push(if self.todos_added.contains(&(self.chat.id.clone(), i)) {
                ui::said("object-select-symbolic", Tone::Good, body("On your Today list"))
            } else {
                btn(if todos == 1 { "Add the to-do to Today".to_string() } else { format!("Add {todos} to-dos to Today") }, Some(Msg::TodosToToday(i)))
            });
        }
        if !busy_here {
            let mut acts: Vec<Element<Msg>> = Vec::new();
            if !m.text.trim().is_empty() {
                acts.push(quiet(if self.copied == Some(i) { "Copied" } else { "Copy" }, Some(Msg::CopyTurn(i))));
                if ideal('a') {
                    acts.push(if ideal('A') && last { with_icon("media-playback-stop-symbolic", "Stop reading", true, Some(Msg::CopyTurn(i))) } else { with_icon("audio-volume-high-symbolic", "Listen", false, Some(Msg::CopyTurn(i))) });
                }
            }
            if last {
                if self.can_retry() {
                    if ideal('d') {
                        let face = row![body("Try again"), symbol("pan-down-symbolic", 16, Tone::Plain)].spacing(6).align_y(Alignment::Center);
                        let b = cosmic::widget::button::custom(face).class(theme::Button::Text).selected(ideal('D')).padding([6, 12]).on_press(Msg::Retry);
                        let line = |t: &'static str, w: &'static str| ui::menu_item(column![body(t), small(w)].spacing(2).width(Length::Fill), Some(Msg::Retry));
                        let menu = column![line("Try again", "A fresh answer"), line("Shorter", "The same, in fewer words"), line("More detail", "Goes deeper"), line("Simpler", "Plain words, no jargon")].spacing(2);
                        let pp = (popover(b).position(popover::Position::Point(cosmic::iced::Point::new(0.0, 40.0)))).on_close(Msg::Retry); let pp = if ideal('D') { pp.popup(ui::floating(menu).width(260)) } else { pp }; acts.push(pp.into());
                    } else {
                    acts.push(quiet("Try again", Some(Msg::Retry)));
                    }
                }
                if self.can_retry() && !self.prefs.offline && self.models.iter().any(|m| m.online) {
                    acts.push(self.menu_button(Popup::AskOther, body("Ask another model"), 380.0));
                }
                if self.cut_short || m.stopped {
                    acts.push(quiet("Continue", Some(Msg::Continue)));
                }
            }
            if !m.text.is_empty() && !self.chat.temporary {
                acts.push(thumb(true, m.liked == Some(true), Msg::Rate(i, Some(true))));
                acts.push(thumb(false, m.liked == Some(false), Msg::Rate(i, Some(false))));
            }
            if !m.by.is_empty() {
                acts.push(container(small(m.by.clone())).padding([0, 8]).into());
            }
            if ideal('h') && hover() != Some(i) {
                c = c.push(Space::new().height(32));
            } else if !acts.is_empty() {
                c = c.push(ui::buttons(acts));
            }
        }
        c.into()
    }

    // ------------------------------------------------------------ cards

    /// After a hard job (5.151): keep how it was done as a skill? Nothing is
    /// written until the person asks, and nothing saved until they press Save.
    pub(super) fn skill_card(&self) -> Option<Element<'_, Msg>> {
        if !self.chat.skill_offer || self.prefs.skill_offers_off || self.busy.is_some() || self.plan.is_some() || self.computer.is_some() {
            return None;
        }
        let writing = self.skill_writing.as_deref() == Some(self.chat.id.as_str());
        let ready = self.skill_draft.as_ref().is_some_and(|d| d.0 == self.chat.id);
        let what = if ready { "The steps are written down. Look them over; they're kept only when you press Save." } else { "Local AI writes the steps down as a skill, so next time goes quicker. You see them first, and nothing is saved without your OK." };
        let yes = if ready { go("Look it over", Some(Msg::SkillLook)) } else { go(if writing { "Writing it down\u{2026}" } else { "Write it down" }, self.skill_writing.is_none().then_some(Msg::SkillWrite)) };
        let col = column![bold("Remember how this was done?"), small(what), ui::ending(vec![quiet("Not now", (!writing).then_some(Msg::SkillNotNow)), yes])].spacing(8);
        Some(card(col).max_width(620).into())
    }

    /// A plan waiting for one OK (5.131): its steps in plain words, Do it and Not now.
    fn plan_card(&self) -> Option<Element<'_, Msg>> {
        let p = self.plan.as_ref()?;
        if self.busy.is_some() {
            return None;
        }
        let mut col = Column::new().spacing(8);
        col = col.push(bold(if p.summary.is_empty() { "The plan".to_string() } else { p.summary.clone() }));
        col = col.push(small(format!("{} step{}, done only when you press Do it:", p.steps.len(), if p.steps.len() == 1 { "" } else { "s" })));
        for (i, s) in p.steps.iter().enumerate() {
            col = col.push(row![body(format!("{}.", i + 1)).width(ui::px(22.0)), body(act::words(s)).width(Length::Fill)].spacing(6));
            if s.action == "send_email" {
                col = col.push(ui::inset(body(s.text.clone())));
            }
        }
        let free = !self.plan_running;
        col = col.push(ui::ending(vec![quiet("Not now", free.then_some(Msg::PlanSkip)), go(if free { "Do it" } else { "Doing it\u{2026}" }, free.then_some(Msg::PlanDo))]));
        Some(card(col).max_width(620).into())
    }

    /// A computer job waiting for the person: to start (outside text was
    /// read in this chat) or before a step that can't be undone.
    fn computer_card(&self) -> Option<Element<'_, Msg>> {
        let s = self.computer.as_ref()?;
        if self.busy.is_some() {
            return None;
        }
        let mut col = Column::new().spacing(8);
        col = col.push(bold(s.task.clone()));
        if s.paused {
            col = col.push(small("Paused, because you took the mouse or called this window up. Go ahead carries on from where things are now."));
        } else if s.to_start {
            col = col.push(small("Local AI wants to use your computer for this. Something from a web page, mail or file was read in this chat, so it waits for you to start it."));
        } else if let Some(st) = &s.waiting {
            if !s.done.is_empty() {
                col = col.push(small(format!("Done so far: {}", s.done.join(" \u{00b7} "))));
            }
            col = col.push(small(if self.prefs.check_every_step { "Next:" } else { "Next, and it may not be possible to undo:" }));
            col = col.push(ui::inset(body(pc::words(st))));
        }
        let free = !self.computer_running;
        col = col.push(small("Super + Escape stops it any time"));
        col = col.push(ui::ending(vec![quiet("Stop", free.then_some(Msg::Computer(false))), go(if free { "Go ahead" } else { "Working\u{2026}" }, free.then_some(Msg::Computer(true)))]));
        Some(card(col).max_width(620).into())
    }

    /// Asked for something in an app while using the computer is off.
    pub(super) fn offer_card(&self) -> Option<Element<'_, Msg>> {
        if !self.offer_computer || self.busy.is_some() || self.prefs.computer {
            return None;
        }
        let col = column![
            bold("Let Local AI use the computer?"),
            small("It looks at your screen and clicks and types in your apps when you ask. It checks with you before anything that can't be undone."),
            ui::ending(vec![go("Turn it on", Some(Msg::ComputerOn))]),
        ].spacing(8);
        Some(card(col).max_width(620).into())
    }

    /// The helper threads this chat handed out: name, where each stands, Open.
    fn helpers_card(&self) -> Option<Element<'_, Msg>> {
        let mine: Vec<&extras::Job> = self.helpers.iter().filter(|j| !j.wrap).collect();
        if mine.is_empty() {
            return None;
        }
        let left = mine.iter().filter(|j| !j.done).count();
        let head = if left == 0 { "Helpers \u{00b7} all done".to_string() } else { format!("Helpers \u{00b7} {left} still to do, one at a time") };
        let mut top = row![bold(head).width(Length::Fill)].align_y(Alignment::Center);
        if mine.iter().any(|j| !j.done && j.started == 0) && !mine.iter().any(|j| !j.done && j.started > 0) {
            top = top.push(btn("Start now", Some(Msg::RunJobsNow)));
        }
        let mut col = column![top].spacing(4);
        for j in mine {
            let state = extras::job_state(j);
            let tone = match state { "Done" => Tone::Good, "Working" => Tone::Accent, "Didn't finish" => Tone::Warn, _ => Tone::Plain };
            col = col.push(row![body(j.title.clone()).width(Length::Fill), small(state).tone(tone), quiet("Open", Some(Msg::OpenChat(j.chat.clone())))].spacing(10).align_y(Alignment::Center));
        }
        Some(card(col).max_width(620).into())
    }

    /// The person's own files an answer came from (5.122): name, page, Open.
    fn source_card<'a>(&'a self, src: &'a ai::Source) -> Element<'a, Msg> {
        let path = Path::new(&src.path);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let place = path.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let under = if src.page > 0 { format!("Page {} \u{00b7} {place}", src.page) } else { place };
        let r = row![symbol("text-x-generic-symbolic", 16, Tone::Plain), column![body(name), small(under)]].spacing(10).align_y(Alignment::Center);
        cosmic::widget::button::custom(r).padding([6, 14]).class(theme::Button::Standard).on_press(Msg::OpenFile(src.path.clone())).into()
    }

    /// A file it made, like Claude's (5.91): what it is, Open first, then
    /// Download (straight into Downloads) or Save as, and where it went.
    fn file_card<'a>(&'a self, f: &'a str) -> Element<'a, Msg> {
        let path = Path::new(f);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let (kind, mark) = match ext.as_str() {
            "html" | "htm" => ("App or web page", "web-browser-symbolic"),
            "md" => ("Markdown", "text-x-generic-symbolic"),
            "csv" => ("Spreadsheet (CSV)", "x-office-spreadsheet-symbolic"),
            "xlsx" | "ods" => ("Spreadsheet", "x-office-spreadsheet-symbolic"),
            "docx" | "odt" => ("Document", "x-office-document-symbolic"),
            "pptx" | "odp" => ("Slide deck", "x-office-presentation-symbolic"),
            "apk" => ("Android app", "smartphone-symbolic"),
            "pdf" => ("PDF", "x-office-document-symbolic"),
            "txt" => ("Text", "text-x-generic-symbolic"),
            "svg" => ("Drawing", "x-office-drawing-symbolic"),
            "json" => ("Data", "text-x-generic-symbolic"),
            "png" | "jpg" | "jpeg" | "webp" => ("Picture", "image-x-generic-symbolic"),
            "mp3" | "ogg" | "m4a" | "wav" | "flac" => ("Sound", "audio-x-generic-symbolic"),
            "py" | "rs" | "js" | "sh" | "css" => ("Code", "text-html-symbolic"),
            _ => ("File", "text-x-generic-symbolic"),
        };
        let size = std::fs::metadata(path).map(|m| m.len()).map(|n| if n < 1_000_000 { format!("{} KB", n.div_ceil(1000)) } else { format!("{:.1} MB", n as f64 / 1e6) }).unwrap_or_default();
        let saved = self.saved.get(f);
        let mut col = Column::new().spacing(10);
        if ai::is_image(path) {
            col = col.push(container(cosmic::widget::image(f).content_fit(cosmic::iced::ContentFit::Contain)).max_width(520).max_height(520));
        } else {
            col = col.push(row![symbol(mark, 32, Tone::Plain), column![bold(name), small(format!("{kind} \u{00b7} {size}"))].spacing(2)].spacing(12).align_y(Alignment::Center));
        }
        let mut b = vec![
            go("Open", Some(Msg::OpenFile(f.to_string()))),
            btn(if saved.is_some() { "Downloaded" } else { "Download" }, Some(Msg::DownloadFile(f.to_string()))),
            quiet("Save as\u{2026}", Some(Msg::SaveFileAs(f.to_string()))),
        ];
        if ext == "html" || ext == "htm" {
            b.push(if extras::is_app(&self.home, path) { ui::said("object-select-symbolic", Tone::Good, body("In your apps")) } else { quiet("Add to apps", Some(Msg::AddApp(f.to_string()))) });
            // An app already made from this very page is right below it.
            let when = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
            if self.android_making.as_deref() == Some(f) {
                b.push(quiet("Making the app\u{2026}", None));
            } else if when(&path.with_extension("apk")).is_none_or(|a| when(path).is_some_and(|p| p > a)) {
                b.push(quiet("Make Android app", self.busy.is_none().then(|| Msg::MakeAndroid(f.to_string()))));
            }
        }
        col = col.push(ui::buttons(b));
        if let Some(to) = saved {
            let place = Path::new(to).parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            col = col.push(ui::buttons(vec![ui::said("object-select-symbolic", Tone::Good, body(format!("In {place}"))), quiet("Show in folder", Some(Msg::ShowFile(to.clone())))]));
        }
        card(col).max_width(640).into()
    }

    /// The morning brief: the day, the weather, what finished overnight.
    fn brief_card(&self) -> Option<Element<'_, Msg>> {
        let b = self.brief.as_ref()?;
        let mut c = Column::new().spacing(6);
        c = c.push(row![symbol("weather-clear-symbolic", 24, Tone::Plain), bold(format!("{}. It's {}.", b.hello, b.day)).width(Length::Fill), icon_btn("window-close-symbolic", "Close", false, Some(Msg::BriefClose))].spacing(12).align_y(Alignment::Center));
        if let Some(w) = &b.weather {
            c = c.push(body(format!("{}: {} now.", w.place, w.now)));
            for d in &w.days {
                c = c.push(small(d.clone()));
            }
        } else if self.prefs.place.is_none() {
            c = c.push(small("Set your town in Settings \u{203a} General to see the weather here."));
        }
        for (what, title, chat) in b.done.iter().map(|x| ("Done overnight", x)).chain(b.ready.iter().map(|x| ("Ready", x))).map(|(w, x)| (w, &x.0, &x.1)) {
            c = c.push(with_icon("object-select-symbolic", format!("{what}: {title}"), false, Some(Msg::OpenChat(chat.clone()))));
        }
        for t in &b.timers {
            c = c.push(small(format!("Timer running: {t}")));
        }
        for e in &b.events {
            c = c.push(body(e.clone()));
        }
        if b.today > 0 {
            c = c.push(with_icon("task-due-symbolic", format!("{} thing{} on your Today list", b.today, if b.today == 1 { "" } else { "s" }), false, Some(Msg::Sheet(Sheet::Today))));
        }
        Some(card(c).into())
    }

    // ------------------------------------------------------------ the bottom

    /// A bar over the question box, as wide as it.
    fn bar<'a>(&self, inside: impl Into<Element<'a, Msg>>, below: f32) -> Element<'a, Msg> {
        container(card(inside).max_width(col_w())).center_x(Length::Fill).padding(ui::sides(4.0, 14.0, below, 14.0)).into()
    }

    /// Voice mode: a disc that grows with the sound, what it is doing, and End.
    fn voice_panel(&self) -> Element<'_, Msg> {
        let phase = self.voice.as_ref().map(|v| v.phase).unwrap_or(Phase::Listening);
        let words = match phase {
            Phase::Listening => "Listening",
            Phase::Hearing => "Got it\u{2026}",
            Phase::Thinking => "Thinking\u{2026}",
            Phase::Speaking => "Speaking \u{00b7} talk any time to cut in",
        };
        let grow = if phase == Phase::Listening { self.level } else { 0.25 };
        let size = 46.0 + 30.0 * grow.clamp(0.0, 1.0);
        let speaking = phase == Phase::Speaking;
        let disc = container(symbol("audio-input-microphone-symbolic", 24, Tone::Plain)).center(size).class(theme::Container::custom(move |t| {
            let c = t.cosmic();
            let c = if speaking { &c.success } else { &c.accent };
            container::Style { background: Some(Color::from(c.base).into()), icon_color: Some(c.on.into()), text_color: Some(c.on.into()), border: cosmic::iced::border::rounded(size / 2.0), ..Default::default() }
        }));
        let r = row![container(disc).center(84), column![bold(words), small("Voice mode: just talk. It answers when you stop.")].spacing(4).width(Length::Fill), btn("End", Some(Msg::VoiceMode))];
        self.bar(r.spacing(16).align_y(Alignment::Center), 14.0)
    }

    /// Running timers and the stopwatch, as little buttons over the box.
    fn timers_row(&self) -> Option<Element<'_, Msg>> {
        let mut r = Vec::new();
        for t in &self.timers {
            let words = if t.id == "stopwatch" {
                format!("Stopwatch {}", extras::mmss(t.banked + if t.started > 0 { self.now - t.started } else { 0 }))
            } else if t.ends > self.now {
                format!("{} {}", t.label, extras::mmss(t.ends - self.now))
            } else {
                format!("{}: done", t.label)
            };
            r.push(ui::closable("appointment-soon-symbolic", words, Msg::CancelTimer(t.id.clone())));
        }
        (!r.is_empty()).then(|| container(ui::buttons(r)).width(Length::Fill).max_width(col_w()).padding([4, 18]).into())
    }

    /// What is being recorded, for how long, and that it is heard.
    fn recording_bar(&self) -> Option<Element<'_, Msg>> {
        let inside: Element<Msg> = if let Some(r) = &self.recording {
            // Its notes are a chat of their own, whatever answers this one.
            let notes_by = self.recording_model();
            let loud = (r.level() * 2.0).clamp(0.04, 1.0);
            let head = row![ui::dot(10.0, |t| Tone::Bad.color(t).unwrap_or_default()), bold(format!("Recording {}", sound::clock(r.secs()))), container(ui::meter(loud)).width(56)].spacing(10).align_y(Alignment::Center);
            let (words, tone) = match (&self.recording_trouble, sound::leaves(self.models.iter().find(|m| m.id == notes_by))) {
                (Some(t), _) => (t.clone(), Tone::Warn),
                (None, Some(w)) => (w, Tone::Plain),
                (None, None) => ("Your microphone and what this computer plays. It all stays on this computer.".to_string(), Tone::Plain),
            };
            let acts = if self.recording_sure {
                vec![body("Throw it away?").into(), btn("Keep recording", Some(Msg::RecordKeep)), ui::danger("Throw away", Some(Msg::RecordDrop))]
            } else {
                vec![quiet("Discard", Some(Msg::RecordDrop)), go("Finish", Some(Msg::RecordFinish))]
            };
            ui::beside(self.narrow(), column![head, small(words).tone(tone)].spacing(4).into(), Some(ui::buttons(acts)))
        } else if self.recording_kept || self.recorded.is_some() {
            body(if self.recording_kept { "Putting the recording together\u{2026}" } else { "The recording is kept. Its notes come after this answer." }).into()
        } else {
            return None;
        };
        Some(self.bar(inside, 4.0))
    }

    fn composer(&self) -> Element<'_, Msg> {
        if self.voice.as_ref().map(|v| v.live).unwrap_or(false) {
            return self.voice_panel();
        }
        let mut c = Column::new().spacing(6);
        let copying = self.copying == Some(self.attachment_epoch) || !self.copy_queue.is_empty();
        if copying || self.copying_project {
            c = c.push(small("Adding files\u{2026}"));
        }
        let heard = self.pending.iter().any(|a| sound::is_sound(Path::new(&a.path)));
        if !self.pending.is_empty() {
            c = c.push(ui::buttons(self.pending.iter().enumerate().map(|(i, a)| ui::closable(if a.image { "image-x-generic-symbolic" } else { "text-x-generic-symbolic" }, a.name.clone(), Msg::Unattach(i))).collect()));
            // What can be done with it, until something is typed.
            if self.draft.text().trim().is_empty() && self.busy.is_none() && !copying && self.pending.iter().any(|a| !a.image) {
                let (words, ask) = if heard { ("Write notes", sound::SUM_UP) } else { ("Sum it up", "Sum this up") };
                c = c.push(row![btn(words, Some(Msg::SendThis(ask)))]);
            }
        }
        let editor = text_editor(&self.draft)
            .placeholder(if heard { "Ask about it, or send it as it is for notes" } else if self.chat.msgs.is_empty() { "Ask anything" } else { "Reply" })
            .on_action(Msg::Draft)
            .size(ui::px(READ))
            .padding(6)
            .height(Length::Shrink)
            .key_binding(composer_keys)
            // The card around it is its frame.
            .style(|t: &Theme, _| {
                let c = t.cosmic();
                let on = Color::from(c.primary(false).component.on);
                text_editor::Style { background: Color::TRANSPARENT.into(), border: Default::default(), placeholder: on.scale_alpha(0.7), value: on, selection: Color::from(c.accent.base).scale_alpha(0.4) }
            });
        if ideal('b') {
            c = c.push(row![small("Next").width(Length::Shrink), ui::closable("go-next-symbolic", "And how do I check the battery's health?", Msg::Unattach(0))].spacing(10).align_y(Alignment::Center));
        }
        c = c.push(ui::still(id_container(container(editor).max_height(200), Id::new(ASK))));
        let mut r = Row::new().spacing(4).align_y(Alignment::Center);
        if ideal('q') {
            let open = ideal('Q');
            let plus = icon_btn("list-add-symbolic", "Add", open, Some(Msg::Attach));
            let mut pop = popover(plus).position(popover::Position::Top).on_close(Msg::Attach);
            if open {
                let line = |i: &'static str, t: &'static str, w: &'static str| ui::menu_item(row![symbol(i, 16, Tone::Plain), column![body(t), small(w)].spacing(2).width(Length::Fill)].spacing(12).align_y(Alignment::Center), Some(Msg::Attach));
                let menu = column![
                    line("mail-attachment-symbolic", "Add files", "Documents, pictures, sound"),
                    line("camera-photo-symbolic", "Show part of the screen", "Drag over what it should see"),
                    line("system-search-symbolic", "Research", "Reads the web, with sources"),
                ].spacing(2);
                pop = pop.popup(ui::floating(menu).width(300));
            }
            r = r.push(pop);
        } else {
        r = r.push(icon_btn("mail-attachment-symbolic", "Add files", false, Some(Msg::Attach)));
        r = r.push(icon_btn("camera-photo-symbolic", "Show part of the screen", false, Some(Msg::Snap)));
        }
        let small_window = self.narrow();
        if !ideal('q') && !self.prefs.offline && self.prefs.tool_on("search") {
            r = r.push(if small_window { icon_btn("system-search-symbolic", "Research", self.chat.research, Some(Msg::Research)) } else { with_icon("system-search-symbolic", "Research", self.chat.research, Some(Msg::Research)) });
        }
        if idea(3) {
            r = r.push(Space::new().width(Length::Fill));
            let open = idea(9);
            let mic = icon_btn("audio-input-microphone-symbolic", "Speak the question", false, Some(Msg::Mic));
            let arrow = cosmic::widget::button::custom(symbol("pan-up-symbolic", 16, Tone::Plain)).class(theme::Button::Icon).selected(open).padding([8, 2]).on_press(Msg::Mic);
            let mut pop = popover(row![mic, arrow].align_y(Alignment::Center)).position(popover::Position::Top).on_close(Msg::Mic);
            if open {
                let line = |i: &'static str, t: &'static str, w: &'static str, sel: bool| {
                    let mut r = row![symbol(i, 16, Tone::Plain), column![body(t), small(w)].spacing(2).width(Length::Fill)].spacing(12).align_y(Alignment::Center);
                    if sel { r = r.push(symbol("object-select-symbolic", 16, Tone::Accent)); }
                    ui::menu_item(r, Some(Msg::Mic))
                };
                let menu = column![
                    line("audio-input-microphone-symbolic", "Speak the question", "Your words go into the box", true),
                    line("audio-headset-symbolic", "Talk back and forth", "A conversation out loud", false),
                    line("media-record-symbolic", "Record a meeting", "Notes and to-dos after", false),
                ].spacing(2);
                pop = pop.popup(ui::floating(menu).width(300));
            }
            r = r.push(pop);
        } else {
        let on = self.recording.is_some();
        r = r.push(if small_window { icon_btn("media-record-symbolic", "Record", on, Some(Msg::Record)) } else { with_icon("media-record-symbolic", "Record", on, Some(Msg::Record)) });
        let listening = self.voice.as_ref().map(|v| !v.live).unwrap_or(false);
        let hint = match self.voice.as_ref().map(|v| v.phase) {
            _ if !listening => "",
            Some(Phase::Hearing) => "Writing it down\u{2026}",
            _ if small_window => "Listening\u{2026}",
            _ => "Listening\u{2026} stop talking when you're done",
        };
        r = r.push(small(hint).width(Length::Fill).align_x(Alignment::End));
        r = r.push(icon_btn("audio-input-microphone-symbolic", "Speak the question", listening, Some(Msg::Mic)));
        r = r.push(icon_btn("audio-headset-symbolic", "Voice mode", false, Some(Msg::VoiceMode)));
        }
        let (mark, what, send) = if self.busy.is_some() {
            ("media-playback-stop-symbolic", "Stop", Some(Msg::Stop))
        } else {
            let ready = !copying && !self.copying_project && (!self.draft.text().trim().is_empty() || !self.pending.is_empty());
            ("go-up-symbolic", "Send", ready.then_some(Msg::Send))
        };
        r = r.push(ui::round(mark, what, send));
        self.bar(c.push(r), 14.0)
    }

    // ------------------------------------------------------------ settings

    fn settings_page(&self) -> Element<'_, Msg> {
        let c = container(self.settings_part()).max_width(720).padding(ui::sides(8.0, 20.0, 40.0, 20.0));
        let page = scrollable(container(c).center_x(Length::Fill)).id(Id::new("settings")).height(Length::Fill);
        column![page, container(self.note().unwrap_or_else(|| Space::new().into()))].into()
    }
}

fn side_row<'a>(icon: &'static str, words: impl Into<String>) -> Element<'a, Msg> {
    row![symbol(icon, 16, Tone::Plain), body(words)].spacing(12).align_y(Alignment::Center).into()
}

fn heading<'a>(words: &'static str) -> Element<'a, Msg> {
    container(bold(words)).padding(ui::sides(12.0, 12.0, 4.0, 12.0)).into()
}

pub(super) fn idea(n: u8) -> bool {
    std::env::var("IDEA").map(|v| v.contains(&n.to_string())).unwrap_or(false)
}
fn col_w() -> f32 {
    if idea(2) { 680.0 } else { 820.0 }
}
pub(super) const GROUPS: [(&str, &str, &[Tab]); 5] = [
    ("General", "emblem-system-symbolic", &[Tab::General]),
    ("Models", "package-x-generic-symbolic", &[Tab::Models, Tab::Voice, Tab::Pictures]),
    ("Tools and skills", "applications-utilities-symbolic", &[Tab::Tools, Tab::Skills]),
    ("On its own", "office-calendar-symbolic", &[Tab::Schedules, Tab::Checkins, Tab::Phone]),
    ("Memory and privacy", "security-high-symbolic", &[Tab::Memory, Tab::Data]),
];

pub(super) fn ideal(c: char) -> bool {
    std::env::var("IDEA").map(|v| v.contains(c)).unwrap_or(false)
}

fn hover() -> Option<usize> {
    std::env::var("HOVER").ok().and_then(|v| v.parse().ok())
}
