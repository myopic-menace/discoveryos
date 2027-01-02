//! The window itself: the chats down the side, the menus at the top, the
//! chat in the middle and the box to write in at the bottom.

use super::*;
use crate::near::near;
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
        for (t, name, i) in TABS {
            c = c.push(ui::nav_item(side_row(i, name), self.tab == t, Msg::SettingsTab(t)));
        }
        // That many parts are more than a low window holds: the list scrolls.
        column![ui::nav_item(side_row("go-previous-symbolic", "Back to chats"), false, Msg::Sheet(Sheet::None)), ui::rule(), scrollable(c).spacing(4).height(Length::Fill)].spacing(8).into()
    }

    fn chats_side(&self) -> Element<'_, Msg> {
        let mut top = Column::new().spacing(4);
        top = top.push(row![
            ui::nav_item(side_row("list-add-symbolic", "New chat"), false, Msg::NewChat),
            icon_btn("security-high-symbolic", "Private chat", self.chat.temporary, Some(Msg::TempChat)),
            icon_btn("edit-find-symbolic", "Search chats", self.sheet == Sheet::Search, Some(Msg::Sheet(Sheet::Search))),
        ].spacing(2).align_y(Alignment::Center));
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
        for ch in self.chats.iter().take(200) {
            list = list.push(self.chat_row(ch));
        }
        if self.chats.is_empty() {
            list = list.push(container(small("Your chats will be here.")).padding([6, 12]));
        }
        // In a low window there is no room for the chats by themselves: then
        // everything above Settings scrolls as one.
        // What scrolls no longer knows of the pointer once that is outside, so
        // a row can't say that it was left: this around it does.
        fn left(l: Element<'_, Msg>) -> Element<'_, Msg> { mouse_area(l).on_exit(Msg::HoverChat(None)).into() }
        let low = self.window_height < 560.0 + ui::px(20.0) * 2.0 * self.projects.len().min(5) as f32;
        let chats: Element<Msg> = if low {
            left(scrollable(column![top, heading("Projects"), p, heading("Chats"), list].spacing(4)).spacing(4).height(Length::Fill).into())
        } else {
            column![top, heading("Projects"), p, heading("Chats"), left(scrollable(list).spacing(4).height(Length::Fill).into())].spacing(4).height(Length::Fill).into()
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
                return ui::named("rename", field("Chat name", t).on_input(Msg::RenameText).on_submit(|_| Msg::RenameDone).on_unfocus(Msg::RenameLeft));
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
            pop = pop.popup(ui::floating(id_container(self.chat_menu_view(ch, part), Id::new(keys::MENU))).width(ui::room(264.0)));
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
                m = m.push(ui::menu_item(row![symbol("edit-delete-symbolic", 16, Tone::Bad), body("Delete").tone(Tone::Bad)].spacing(12).align_y(Alignment::Center), Some(Msg::MenuPart(MenuPart::Delete))));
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
        let mut face = row![symbol(mark, 16, tone), container(ui::one_line(bold(name))).max_width(self.name_room())].spacing(8).align_y(Alignment::Center);
        if self.can_think() {
            face = face.push(small(EFFORTS[self.chat.effort.min(2) as usize]));
        }
        vec![self.menu_button(Popup::Model, face.push(symbol("pan-down-symbolic", 16, Tone::Plain)), 380.0)]
    }

    /// Is there anything to choose about how hard it thinks?
    fn can_think(&self) -> bool {
        self.auto() || self.model().map(|m| m.think).unwrap_or(false)
    }

    /// How wide the model's name may be, so that what stands beside it keeps
    /// its place: a long name is cut off, the rest never is.
    fn name_room(&self) -> f32 {
        let words = |n: usize| 16.0 + ui::px(8.0) * n as f32;
        let narrow = self.narrow();
        let beside = [
            self.odd().filter(|_| !narrow).map_or(0, |(w, _)| w.len()),
            if self.chat.temporary { "Private".len() } else { 0 },
            match self.tools_out() {
                0 => 0,
                _ if narrow => "3 off".len(),
                _ => "3 tools off".len(),
            },
        ];
        let beside: f32 = beside.into_iter().filter(|n| *n > 0).map(words).sum();
        // The bar goes over the list of chats too.
        (if narrow { self.beside_chats() - 120.0 - ui::px(50.0) } else { self.width - 250.0 - ui::px(50.0) } - beside).clamp(60.0, 320.0)
    }

    /// Where answers come from, when that isn't as usual.
    fn odd(&self) -> Option<(&'static str, Tone)> {
        if self.online() {
            Some((if self.share_about || self.share_project { "Online, sharing once" } else { "Online" }, Tone::Warn))
        } else if self.prefs.offline {
            Some(("Offline only", Tone::Plain))
        } else {
            None
        }
    }

    /// Only what was switched off for this chat: what isn't set up is as usual.
    fn tools_out(&self) -> usize {
        discovery_core::localai_tools::SWITCHES.iter().filter(|(k, _, _)| self.tool_state(k) == (false, None)).count()
    }

    /// The tools of this chat, and what is out of the ordinary. No words means
    /// all is as usual: answers come from this computer, every tool is on.
    pub(super) fn tools_bar(&self) -> Vec<Element<'_, Msg>> {
        let mut out: Vec<Element<Msg>> = Vec::new();
        if let Some((words, tone)) = self.odd() {
            let mark = ui::dot(8.0, move |t| tone.color(t).unwrap_or(t.cosmic().palette.neutral_6.into()));
            if self.narrow() {
                out.push(cosmic::widget::tooltip(container(mark).padding(6), small(words), cosmic::widget::tooltip::Position::Bottom).into());
            } else {
                out.push(container(row![mark, small(words)].spacing(8).align_y(Alignment::Center)).padding([4, 8]).into());
            }
        }
        if self.chat.temporary {
            out.push(body("Private").tone(Tone::Warn).into());
        }
        let off = self.tools_out();
        let mut face = Row::new().spacing(8).align_y(Alignment::Center).push(symbol("preferences-other-symbolic", 16, Tone::Plain));
        if off > 0 {
            let words = if self.narrow() { format!("{off} off") } else { format!("{off} tool{} off", if off == 1 { "" } else { "s" }) };
            face = face.push(ui::one_line(body(words)).tone(Tone::Accent));
        }
        out.push(cosmic::widget::tooltip(self.menu_button(Popup::Tools, face, 380.0), small("Tools"), cosmic::widget::tooltip::Position::Bottom).into());
        out
    }

    /// Do the answers in this chat come over the internet?
    fn online(&self) -> bool {
        !self.auto() && self.model().map(|m| m.online).unwrap_or(false)
    }

    /// A button that opens one of the menus under it.
    fn menu_button<'a>(&'a self, p: Popup, face: impl Into<Element<'a, Msg>>, width: f32) -> Element<'a, Msg> {
        let open = self.popup == p && self.sheet == Sheet::None;
        // The window's bar gives it 32: bigger words take from the rim, or
        // they would stand lower than what is beside them.
        let rim = (16.0 - ui::px(20.0) / 2.0).clamp(0.0, 6.0);
        let b = cosmic::widget::button::custom(face).class(theme::Button::Text).selected(open).padding([rim, 12.0]).on_press(Msg::Popup(p));
        let mut pop = popover(b).position(popover::Position::Bottom).on_close(Msg::Popup(Popup::None));
        if open {
            // Never higher or wider than the window has room for.
            let room = (self.window_height - 120.0).clamp(200.0, 620.0);
            let menu = container(id_container(scrollable(self.menu(p)).spacing(4), Id::new(keys::MENU))).max_height(room);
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
        let way = |i: &'static str, name: &'static str, what: &'static str, on: bool, m: Option<Msg>| {
            let mut r = row![symbol(i, 16, Tone::Plain), label(name, what)].spacing(12).align_y(Alignment::Center);
            if on {
                r = r.push(symbol("object-select-symbolic", 16, Tone::Accent));
            }
            ui::menu_item(r, m)
        };
        let mut c = Column::new().spacing(2);
        match p {
            Popup::Built => {
                if let Some(p) = self.forge.apps.iter().find(|p| p.id == self.row_menu.1) {
                    let mut when = format!("Changed {}", discovery_core::util::fmt_time(p.updated, "%B %-d", true));
                    if p.goes_on() {
                        when.push_str(". To go on, say \u{201c}carry on building\u{201d} in its chat.");
                    }
                    c = c.push(container(small(when)).padding([6, 12]));
                    c = c.push(ui::menu_item(side_row("edit-undo-symbolic", if self.forge.open.as_ref() == Some(&p.id) { "Hide undo points" } else { "Undo points" }), Some(Msg::Forge(forge::ForgeMsg::Points(p.id.clone())))));
                    c = c.push(ui::menu_item(side_row("edit-delete-symbolic", "Delete\u{2026}"), Some(sure(&format!("Delete {}?", p.name), "The app, its undo points and all it was made of are gone for good.", "Delete", Msg::Forge(forge::ForgeMsg::Delete(p.id.clone()))))));
                }
            }
            Popup::Plan => {
                if let Some(s) = jobs::all(&self.home).into_iter().find(|s| s.id == self.row_menu.1) {
                    c = c.push(container(small(format!("{} \u{b7} {}", s.when.words(), jobs::state(&s, discovery_core::util::now_unix())))).padding([6, 12]));
                    if !s.chat.is_empty() {
                        c = c.push(ui::menu_item(side_row("chat-symbolic", "Open its chat"), Some(Msg::OpenChat(s.chat.clone()))));
                    }
                    c = c.push(ui::menu_item(side_row("edit-symbolic", "Change"), Some(Msg::PlanEdit(s.id.clone()))));
                    c = c.push(ui::menu_item(side_row("edit-delete-symbolic", "Remove\u{2026}"), Some(sure(&format!("Remove \u{201c}{}\u{201d}?", s.title), "It won't run again. Its chat stays.", "Remove", Msg::PlanRemove(s.id.clone())))));
                }
            }
            Popup::Line => {
                let item = |i: &'static str, t: &str, m: Msg| ui::menu_item(side_row(i, t), Some(m));
                let note = |t: String| container(small(t)).padding([6, 12]);
                let (kind, of) = self.row_menu.1.split_once(':').unwrap_or((&self.row_menu.1, ""));
                match kind {
                    "app" => {
                        c = c.push(note("In the app menu. Opens in your web browser.".into()));
                        c = c.push(item("edit-delete-symbolic", "Remove\u{2026}", sure(&format!("Remove {of}?"), "It leaves the app menu. The page in its chat stays.", "Remove", Msg::RemoveApp(of.to_string()))));
                    }
                    "folder" => c = c.push(item("window-close-symbolic", "Stop sharing", Msg::FolderShare(of.to_string(), false))),
                    "add-folder" => {
                        for f in ["Documents", "Pictures", "Downloads", "Desktop", "Music"] {
                            if !self.folders.folders.iter().any(|x| x == f) {
                                c = c.push(item("folder-symbolic", f, Msg::FolderShare(f.to_string(), true)));
                            }
                        }
                        c = c.push(item("list-add-symbolic", "Another folder\u{2026}", Msg::FolderPick));
                    }
                    "index" => {
                        if let Some(st) = &self.index {
                            c = c.push(note(format!("Last read {}", discovery_core::util::fmt_time(st.updated, "%A, %B %-d, %-I:%M %p", true))));
                        }
                        c = c.push(item("view-refresh-symbolic", "Read now", Msg::IndexStart));
                        c = c.push(item("edit-delete-symbolic", "Start over\u{2026}", sure("Start the search over?", "What was read of your folders is thrown away, and reading it again can take a while. Your files stay as they are.", "Clear", Msg::IndexForget)));
                    }
                    "phone" => {
                        if let Some(f) = self.phone.state.phones.iter().find(|f| f.id.to_string() == of) {
                            c = c.push(note(format!("Linked {}", discovery_core::util::fmt_time(f.since, "%B %-d, %Y", true))));
                            c = c.push(item("edit-delete-symbolic", "Remove\u{2026}", sure(&format!("Remove {}?", f.name), "It can't write to Local AI until you link it again.", "Remove", Msg::PhoneRemove(f.id))));
                        }
                    }
                    "skill" => {
                        if let Some(k) = sk::all(&self.home).into_iter().find(|k| k.name == of) {
                            let shown = discovery_core::localai_show::shown(&self.home, &self.prefs).iter().any(|s| s.name == k.name);
                            let who = if k.builtin { "Came with DiscoveryOS. " } else if shown { "You showed this. " } else { "" };
                            c = c.push(note(format!("{who}{}", k.description)));
                            c = c.push(item("edit-symbolic", "Change", Msg::SkillEdit(k.name.clone())));
                            if !k.builtin {
                                c = c.push(item("edit-delete-symbolic", "Remove\u{2026}", sure(&format!("Remove \u{201c}{}\u{201d}?", sk::title(&k.name)), "Its steps are gone for good.", "Remove", Msg::SkillRemove(k.name.clone()))));
                            }
                        }
                    }
                    _ => {}
                }
            }
            Popup::Skill => {
                c = c.push(container(small(settings::sk_about())).padding([6, 12]));
                c = c.push(way("media-record-symbolic", "Show it once", "Do the job while it watches", false, self.showing.is_none().then_some(Msg::ShowOnce)));
                c = c.push(way("list-add-symbolic", "Add a skill folder\u{2026}", "From other assistants too. Nothing in it is run.", false, Some(Msg::SkillAdd)));
                c = c.push(way("folder-symbolic", "Open the skills folder", "Yours, as files", false, Some(Msg::SkillFolder)));
                let offers = !self.prefs.skill_offers_off;
                c = c.push(way("document-save-symbolic", "Offer to save a skill", "After a job that took many steps", offers, Some(Msg::SkillOffers(!offers))));
            }
            Popup::File => {
                let f = &self.row_menu.1;
                let path = Path::new(f);
                let item = |i: &'static str, t: &str, m: Option<Msg>| ui::menu_item(side_row(i, t), m);
                c = c.push(item("document-save-symbolic", "Save as\u{2026}", Some(Msg::SaveFileAs(f.clone()))));
                if let Some(to) = self.saved.get(f) {
                    c = c.push(item("folder-symbolic", "Show in folder", Some(Msg::ShowFile(to.clone()))));
                }
                if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm")) {
                    c = c.push(if extras::is_app(&self.home, path) { container(ui::said("object-select-symbolic", Tone::Good, body("In your apps"))).padding([6, 12]).into() } else { item("list-add-symbolic", "Add to apps", Some(Msg::AddApp(f.clone()))) });
                    // An app already made from this very page is right below it.
                    let when = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
                    if self.android_making.as_deref() != Some(f) && when(&path.with_extension("apk")).is_none_or(|a| when(path).is_some_and(|p| p > a)) {
                        c = c.push(item("smartphone-symbolic", "Make Android app", (self.busy.is_none() && self.android_making.is_none()).then(|| Msg::MakeAndroid(f.clone()))));
                    }
                }
            }
            Popup::Model => {
                if self.can_think() {
                    const WHAT: [&str; 3] = ["Answers straight away", "Thinks briefly when it helps", "Slower, more careful"];
                    let now = self.chat.effort.min(2) as usize;
                    c = c.push(head("How hard it thinks"));
                    c = c.push(container(ui::buttons(EFFORTS.iter().enumerate().map(|(i, e)| pick(*e, i == now, Some(Msg::PickEffort(e)))).collect())).padding(ui::sides(4.0, 12.0, 2.0, 12.0)));
                    c = c.push(container(small(WHAT[now])).padding(ui::sides(0.0, 12.0, 8.0, 12.0))).push(ui::rule());
                }
                let locals: Vec<&Model> = self.models.iter().filter(|m| !m.online).collect();
                if locals.len() >= 2 {
                    c = c.push(head("Let Local AI choose"));
                    c = c.push(line(self.auto(), body("Auto").into(), "Quick or capable, by the question".into(), Msg::PickModel(Pick { id: "auto".into(), label: "Auto".into() })));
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
            Popup::Add => {
                c = c.push(way("mail-attachment-symbolic", "Add files", "Documents, pictures, sound", false, Some(Msg::Attach)));
                c = c.push(way("camera-photo-symbolic", "Show part of the screen", "Drag over what it should see", false, Some(Msg::Snap)));
                c = c.push(way("video-x-generic-symbolic", "Tidy movies", "Clear names, and subtitles", false, Some(Msg::Sheet(Sheet::Movies))));
                c = c.push(way("camera-video-symbolic", "Show it once", "Do a job once, and it can repeat it", false, Some(Msg::ShowOnce)));
                if self.can_research() {
                    c = c.push(way("system-search-symbolic", "Research", "Reads the web, with sources", self.chat.research, Some(Msg::Research)));
                }
                if !self.chat.temporary {
                    c = c.push(way("weather-clear-night-symbolic", "Overnight", "By your best model", self.overnight, Some(Msg::Overnight)));
                }
                c = c.push(way("accessories-dictionary-symbolic", "Lesson", "Short, from your library", self.chat.learning, Some(Msg::Lesson(super::lesson::Do::Mode))));
            }
            Popup::Voice => {
                let recording = self.recording.is_some() || self.recording_kept || self.recorded.is_some();
                c = c.push(way("audio-input-microphone-symbolic", "Speak the question", "Your words go into the box", true, Some(Msg::Mic)));
                c = c.push(way("audio-headset-symbolic", "Talk back and forth", "A conversation out loud", false, Some(Msg::VoiceMode)));
                c = c.push(way("media-record-symbolic", "Record a meeting", if self.recording.is_some() { "Recording now" } else { "Notes and to-dos after" }, false, (!recording).then_some(Msg::Record)));
            }
            Popup::Tools => {
                let (from, tone) = if self.online() { ("Answers come over the internet", Tone::Warn) } else { ("Answers come from this computer", Tone::Good) };
                let mark = ui::dot(8.0, move |t| tone.color(t).unwrap_or(t.cosmic().palette.neutral_6.into()));
                c = c.push(container(row![container(mark).center_x(16), small(from)].spacing(12).align_y(Alignment::Center)).padding(ui::sides(8.0, 12.0, 4.0, 12.0)));
                if let Some(m) = self.model().filter(|m| m.online && !self.auto()) {
                    let to = m.name.rsplit(" \u{b7} ").next().unwrap_or(&m.name);
                    let mut rows = Vec::new();
                    if !self.chat.temporary {
                        rows.push(("About you and memories", "What you told Local AI to remember", self.share_about, Msg::ShareAbout as fn(bool) -> Msg));
                    }
                    if !self.chat.project.is_empty() {
                        rows.push(("This project's files", "Its instructions and documents", self.share_project, Msg::ShareProject));
                    }
                    if !rows.is_empty() {
                        c = c.push(container(column![bold(format!("Share with {to} once")), small("Only for your next question. Otherwise these stay here.")].spacing(2)).padding(ui::sides(8.0, 12.0, 4.0, 12.0)));
                        for (name, what, on, msg) in rows {
                            c = c.push(ui::menu_item(row![label(name, what), toggler(on).on_toggle(msg)].spacing(12).align_y(Alignment::Center), Some(msg(!on))));
                        }
                        c = c.push(ui::rule());
                    }
                }
                c = c.push(about("Tools for this chat", "All on unless you switch one off here"));
                // One line each: only what can't be used says why.
                for (k, name, _) in discovery_core::localai_tools::SWITCHES {
                    let (on, why) = self.tool_state(k);
                    let press = why.is_none().then_some(Msg::ChatTool(k, !on));
                    let tg = toggler(on).on_toggle_maybe(why.is_none().then_some(move |v| Msg::ChatTool(k, v)));
                    let words = why.map_or_else(|| body(name).width(Length::Fill).into(), |w| label(name, w));
                    c = c.push(ui::menu_item(row![symbol(tool_icon(k), 16, Tone::Plain), words, tg].spacing(12).align_y(Alignment::Center), press));
                }
                c = c.push(ui::rule());
                let offline = row![symbol("airplane-mode-symbolic", 16, Tone::Plain), body("Offline only").width(Length::Fill), toggler(self.prefs.offline).on_toggle(Msg::PrefOffline)];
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
            .control(body(format!("Sending a message to {} can share this conversation and attachments over the internet. What Local AI remembers about you, and your projects' files, stay on this computer.", p.label)))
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
        Some(container(ui::floating(note).padding(ui::sides(4.0, 4.0, 4.0, 16.0)).max_width(ui::room(640.0))).center_x(Length::Fill).padding([4, 14]).into())
    }

    fn empty_view(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(12).align_x(Alignment::Center).max_width(ui::room(560.0));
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
        } else if let Some(w) = self.place.missing.as_ref().filter(|_| self.loaded && self.models.is_empty()) {
            c = c.push(title("Your models aren't connected"));
            c = c.push(line(w.clone()));
            c = c.push(go("Open Models", Some(Msg::Sheet(Sheet::Models))));
        } else if self.loaded && self.models.is_empty() {
            let up = ai::ollama_up();
            c = c.push(title(if up { "No models yet" } else { "Starting up\u{2026}" }));
            c = c.push(line(if up { "Download one to start chatting. It stays on this computer." } else { "If this stays, restart the computer." }.into()));
            if up {
                c = c.push(go("Get a model", Some(Msg::Sheet(Sheet::Models))));
            }
        } else {
            if !self.chat.temporary {
                if let Some(b) = self.brief_card() {
                    c = c.push(b);
                }
            }
            c = c.push(title(if self.chat.temporary { "A private chat" } else { "What can I help with?" }).align_x(Alignment::Center));
            if !self.chat.temporary {
                c = c.push(self.starters());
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

    /// Six things to begin with. Each gets that job ready; what it is about
    /// is still the person's to say.
    fn starters(&self) -> Element<'_, Msg> {
        let web = self.can_research();
        let tiles = [
            ("input-mouse-symbolic", "Do it on my computer", "It clicks and types for you", Some(Start::Computer)),
            ("text-x-generic-symbolic", "Ask about a file", "Pick one, then ask", Some(Start::File)),
            ("media-record-symbolic", "Record a meeting", "Notes and to-dos after", Some(Start::Meeting)),
            ("system-search-symbolic", "Research a topic", if web { "Reads the web, with sources" } else { "Web search is off" }, web.then_some(Start::Research)),
            ("edit-symbolic", "Fix my writing", "Paste it in", Some(Start::Writing)),
            ("office-calendar-symbolic", "Do it every day", "A job at a time you set", Some(Start::Daily)),
        ];
        let mut tiles = tiles.into_iter().map(|(icon, name, what, start)| {
            let inside = row![symbol(icon, 24, Tone::Accent), column![bold(name), small(what)].spacing(2).width(Length::Fill)].spacing(14).align_y(Alignment::Center);
            Element::from(cosmic::widget::button::custom(inside).class(theme::Button::ListItem([12.0; 4])).padding([14, 16]).width(Length::Fill).on_press_maybe(start.map(Msg::Start)))
        });
        // Two beside each other, or one where two would squeeze their words.
        let beside = if self.beside_chats() < 270.0 + px(170.0) { 1 } else { 2 };
        let mut rows = Column::new().spacing(if beside == 1 { 0 } else { 10 });
        loop {
            let some: Vec<_> = tiles.by_ref().take(beside).collect();
            if some.is_empty() {
                break;
            }
            rows = rows.push(Row::with_children(some).spacing(10));
        }
        container(card(rows).padding(8)).padding([8, 0]).into()
    }

    pub(super) fn messages_view(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(18).padding(ui::sides(16.0, 18.0, 20.0, 18.0)).max_width(ui::room(820.0));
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
        for card in [self.noted_line(), self.lesson_card(), self.helpers_card(), self.plan_card(), self.computer_card(), self.offer_card(), self.skill_card()].into_iter().flatten() {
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
                    container(ui::still(id_container(container(text_editor(t).placeholder("Your message").on_action(Msg::EditAct).size(ui::px(READ)).padding(6).height(Length::Shrink).key_binding(edit_keys).style(on_card)).max_height(320), Id::new(EDIT)))).padding(8).class(theme::Container::Card),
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
                b = b.push(ui::link("audio-volume-high-symbolic", a.name.clone(), Msg::OpenFile(a.path.clone())));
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
        let bubble = container(b).padding([10, 14]).max_width(ui::room(560.0)).class(theme::Container::Card);
        let acts = ui::ending(vec![quiet(if self.copied == Some(i) { "Copied" } else { "Copy" }, Some(Msg::CopyTurn(i))), quiet("Edit", self.busy.is_none().then_some(Msg::EditStart(i)))]);
        let row = near(container(bubble).width(Length::Fill).align_x(Alignment::End), Some(acts), 2.0, false);
        let Some(j) = self.tonight.iter().find(|j| j.is_for(m)) else { return row };
        // It waits for the night: where its answer will be.
        let when = row![symbol("weather-clear-night-symbolic", 16, Tone::Accent), body(if j.started > 0 { "Working on it" } else { "Tonight" }).width(Length::Fill)].spacing(8).align_y(Alignment::Center);
        let mut acts = Vec::new();
        if j.started == 0 {
            acts.push(quiet("Start now", Some(Msg::RunJobsNow)));
        }
        acts.push(quiet("Cancel", Some(Msg::CancelJob(j.id.clone()))));
        column![row, ui::beside(self.tight(), when.into(), Some(ui::buttons(acts)))].spacing(18).into()
    }

    fn answer_view<'a>(&'a self, i: usize, m: &'a Turn, last: bool) -> Element<'a, Msg> {
        let mut c = Column::new().spacing(8).width(Length::Fill);
        let busy_here = last && self.busy.is_some();
        if !m.thinking.is_empty() {
            let open = self.think_open.contains(&i);
            let words = if busy_here && m.text.is_empty() { "Thinking\u{2026}" } else if open { "Hide thinking" } else { "Show thinking" };
            c = c.push(ui::link(if open { "pan-up-symbolic" } else { "pan-down-symbolic" }, words, Msg::ThinkToggle(i)));
            if open {
                c = c.push(ui::inset(small(m.thinking.trim().to_string())));
            }
        }
        // What it used, as one quiet line each; a made file shows as its card below instead.
        for t in m.tools.iter().filter(|t| !(matches!(t.name.as_str(), "save_file" | "edit_file") && !m.files.is_empty())) {
            c = c.push(row![if t.failed { symbol("window-close-symbolic", 16, Tone::Plain) } else { symbol("object-select-symbolic", 16, Tone::Good) }, small(t.words.clone())].spacing(8).align_y(Alignment::Center));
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
            c = c.push(self.file_card(i, f));
        }
        if !m.sources.is_empty() {
            c = c.push(column![small("From your files"), ui::buttons(m.sources.iter().map(|s| self.source_card(s)).collect())].spacing(4));
        }
        if !m.error.is_empty() {
            c = c.push(body(m.error.clone()).tone(Tone::Bad));
        }
        if m.stopped {
            c = c.push(small(if m.cut_off { "Cut off before it was done." } else { "Stopped." }));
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
        let mut acts: Vec<Element<Msg>> = Vec::new();
        if !busy_here {
            if !m.text.trim().is_empty() {
                acts.push(quiet(if self.copied == Some(i) { "Copied" } else { "Copy" }, Some(Msg::CopyTurn(i))));
            }
            if last && self.can_undo.is_some() {
                acts.push(quiet("Undo", Some(Msg::Undo)));
            }
            if last {
                if self.can_retry() {
                    acts.push(quiet("Try again", Some(Msg::Retry)));
                }
                if self.can_retry() && !self.prefs.offline && self.models.iter().any(|m| m.online) {
                    acts.push(self.menu_button(Popup::AskOther, body("Ask another model"), 380.0));
                }
                if m.cut || m.stopped || !m.error.is_empty() && !m.text.trim().is_empty() {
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
        }
        // An answer that isn't whole says so, and what to do about it with it.
        let stay = last && (self.can_undo.is_some() || self.popup == Popup::AskOther || m.cut || m.stopped || !m.error.is_empty());
        near(c, (!acts.is_empty()).then(|| ui::buttons(acts)), 8.0, stay)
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
        let what = if ready { "The steps are written down. They're kept when you press Save." } else { "Local AI writes the steps down as a skill. You see them before they're saved." };
        let yes = if ready { go("Look it over", Some(Msg::SkillLook)) } else { go(if writing { "Writing it down\u{2026}" } else { "Write it down" }, self.skill_writing.is_none().then_some(Msg::SkillWrite)) };
        let col = column![bold("Remember how this was done?"), small(what), ui::ending(vec![quiet("Not now", (!writing).then_some(Msg::SkillNotNow)), yes])].spacing(8);
        Some(card(col).max_width(ui::room(620.0)).into())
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
            if let Some(t) = act::inside(s) {
                // The start of a long one, which is what it says it is.
                let all = t.chars().count();
                let mut shown: String = t.chars().take(1500).map(|c| if act::hidden(c) { '\u{fffd}' } else { c }).collect();
                if all > 1500 {
                    shown.push_str(&format!("\u{2026}\n\n({} more letters)", all - 1500));
                }
                col = col.push(ui::inset(body(shown)));
            }
        }
        let free = !self.plan_running;
        col = col.push(ui::ending(vec![quiet("Not now", free.then_some(Msg::PlanSkip)), go(if free { "Do it" } else { "Doing it\u{2026}" }, free.then_some(Msg::PlanDo))]));
        Some(card(col).max_width(ui::room(620.0)).into())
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
        if s.paused && !s.needs.is_empty() {
            col = col.push(body(s.needs.clone()));
        } else if s.paused {
            col = col.push(small("Paused. Go ahead carries on from where things are now."));
        } else if s.to_start {
            col = col.push(small("Local AI wants to use your computer for this. Something from a web page, mail or file was read in this chat, so it waits for you to start it."));
        } else if let Some(st) = &s.waiting {
            if !s.done.is_empty() {
                col = col.push(small(format!("Done so far: {}", s.done.join(" \u{00b7} "))));
            }
            col = col.push(small(if self.prefs.check_every_step { "Next:" } else { "Next, and it may not be possible to undo:" }));
            col = col.push(ui::inset(body(pc::words_to_ok(st))));
        }
        let free = !self.computer_running;
        col = col.push(small("Super + Escape stops it any time"));
        col = col.push(ui::ending(vec![quiet("Stop", free.then_some(Msg::Computer(false))), go(if free { "Go ahead" } else { "Working\u{2026}" }, free.then_some(Msg::Computer(true)))]));
        Some(card(col).max_width(ui::room(620.0)).into())
    }

    /// Asked for something in an app while using the computer is off.
    pub(super) fn offer_card(&self) -> Option<Element<'_, Msg>> {
        if !self.offer_computer || self.busy.is_some() || self.prefs.computer {
            return None;
        }
        let col = column![
            bold("Let Local AI use the computer?"),
            small("It looks at your screen and clicks and types in your apps when you ask. It checks with you before anything that can't be undone."),
            ui::ending(vec![quiet("Not now", Some(Msg::ComputerNotNow)), go("Turn it on", Some(Msg::ComputerOn))]),
        ].spacing(8);
        Some(card(col).max_width(ui::room(620.0)).into())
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
            let how = row![small(state).tone(tone), quiet("Open", Some(Msg::OpenChat(j.chat.clone())))].spacing(10).align_y(Alignment::Center);
            col = col.push(ui::beside(self.tight(), body(j.title.clone()).width(Length::Fill).into(), Some(how.into())));
        }
        Some(card(col).max_width(ui::room(620.0)).into())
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

    /// A file it made, on one line: what it is, Download (straight into
    /// Downloads), Open, and the rest in its menu. A picture is over it.
    fn file_card<'a>(&'a self, i: usize, f: &'a str) -> Element<'a, Msg> {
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
            "epub" => ("Book (EPUB)", "x-office-document-symbolic"),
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
        // What came of it, or what it is.
        let under: Element<Msg> = if self.android_making.as_deref() == Some(f) {
            small("Making the Android app\u{2026}").into()
        } else if let Some(to) = saved {
            let place = Path::new(to).parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            small(format!("In {place}")).tone(Tone::Good).into()
        } else {
            small(format!("{kind} \u{b7} {size}")).into()
        };
        let down = icon_btn("folder-download-symbolic", "Download", false, Some(Msg::DownloadFile(f.to_string())));
        let open = self.popup == Popup::File && self.row_menu.0 == i && self.row_menu.1 == f;
        let more = self.menu_over(open, Popup::File, icon_btn("view-more-horizontal-symbolic", "More", open, Some(Msg::RowMenu(Popup::File, i, f.to_string()))));
        let ends = row![down, more, btn("Open", Some(Msg::OpenFile(f.to_string())))].spacing(4).align_y(Alignment::Center);
        let what = row![symbol(mark, 24, Tone::Plain), column![body(name), under].spacing(2).width(Length::Fill)].spacing(12).align_y(Alignment::Center);
        // Big words in a small window: the buttons go under the name.
        let room = self.width - if self.core.nav_bar_active() && !self.core.is_condensed() { 296.0 } else { 0.0 };
        let r: Element<Msg> = if room < ui::px(420.0) { column![what, row![fill(), ends]].spacing(4).into() } else { what.push(ends).into() };
        let mut col = Column::new().spacing(10);
        if ai::is_image(path) {
            col = col.push(container(cosmic::widget::image(f).content_fit(cosmic::iced::ContentFit::Contain)).max_width(520).max_height(520));
        }
        card(col.push(r)).max_width(ui::room(620.0)).into()
    }

    /// The morning brief: the day, the weather, what finished overnight.
    fn brief_card(&self) -> Option<Element<'_, Msg>> {
        let b = self.brief.as_ref()?;
        let mut c = Column::new().spacing(6);
        // Three lines: the weather, what's next, what there is to do. The
        // arrow is there when that isn't all of it.
        let finished = b.done.len() + b.ready.len();
        let more = b.weather.as_ref().is_some_and(|w| !w.days.is_empty()) || b.events.len() > 1 || finished > 0 || !b.timers.is_empty();
        let open = self.brief_open && more;
        let mut ends = Row::new().spacing(4);
        if more {
            ends = ends.push(icon_btn(if open { "pan-up-symbolic" } else { "pan-down-symbolic" }, if open { "Less" } else { "All of it" }, false, Some(Msg::BriefMore)));
        }
        ends = ends.push(icon_btn("window-close-symbolic", "Close", false, Some(Msg::BriefClose)));
        c = c.push(row![bold(format!("{}. It's {}.", b.hello, b.day)).width(Length::Fill), ends].spacing(12).align_y(Alignment::Center));
        if more && !open {
            let line = |i: &'static str, t: String| row![symbol(i, 16, Tone::Plain), body(t)].spacing(8).align_y(Alignment::Center);
            if let Some(w) = &b.weather {
                c = c.push(line("weather-clear-symbolic", format!("{}: {}", w.place, w.now)));
            }
            if let Some(e) = b.events.first() {
                let others = b.events.len() - 1;
                c = c.push(line("appointment-soon-symbolic", if others > 0 { format!("{e}, and {others} more") } else { e.clone() }));
            }
            let words: Vec<String> = [(b.today, if b.today == 1 { "thing to do" } else { "things to do" }), (finished, "finished")].into_iter().filter(|x| x.0 > 0).map(|(n, w)| format!("{n} {w}")).collect();
            if !words.is_empty() {
                // Only things to do: straight to them.
                c = c.push(ui::link("task-due-symbolic", words.join(" \u{b7} "), if words.len() == 1 && b.today > 0 { Msg::Sheet(Sheet::Today) } else { Msg::BriefMore }));
            }
            return Some(card(c).into());
        }
        if let Some(w) = &b.weather {
            c = c.push(body(format!("{}: {} now.", w.place, w.now)));
            for d in &w.days {
                c = c.push(small(d.clone()));
            }
        } else if self.prefs.place.is_none() {
            c = c.push(small("Set your town in Settings \u{203a} Tools \u{203a} Weather to see the weather here."));
        }
        for (what, title, chat) in b.done.iter().map(|x| ("Done overnight", x)).chain(b.ready.iter().map(|x| ("Ready", x))).map(|(w, x)| (w, &x.0, &x.1)) {
            c = c.push(ui::link("object-select-symbolic", format!("{what}: {title}"), Msg::OpenChat(chat.clone())));
        }
        for t in &b.timers {
            c = c.push(small(format!("Timer running: {t}")));
        }
        for e in &b.events {
            c = c.push(body(e.clone()));
        }
        if b.today > 0 {
            c = c.push(ui::link("task-due-symbolic", format!("{} thing{} on your Today list", b.today, if b.today == 1 { "" } else { "s" }), Msg::Sheet(Sheet::Today)));
        }
        Some(card(c).into())
    }

    // ------------------------------------------------------------ the bottom

    /// A bar over the question box, as wide as it.
    fn bar<'a>(&self, inside: impl Into<Element<'a, Msg>>, below: f32) -> Element<'a, Msg> {
        container(card(inside).max_width(ui::room(820.0))).center_x(Length::Fill).padding(ui::sides(4.0, 14.0, below, 14.0)).into()
    }

    /// Voice mode: a disc that grows with the sound, what it is doing, and End.
    fn voice_panel(&self) -> Element<'_, Msg> {
        let phase = self.voice.as_ref().map(|v| v.phase).unwrap_or(Phase::Listening);
        // The first sentences are said while the rest is still being written.
        let heard = self.speaker.as_ref().is_some_and(|sp| sp.playing.load(Ordering::Relaxed));
        let phase = if phase == Phase::Thinking && heard { Phase::Speaking } else { phase };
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
        let say = column![bold(words)].push_maybe((!self.tight()).then(|| small("Just talk. It answers when you stop."))).spacing(4).width(Length::Fill);
        let r = row![container(disc).center(84), say, btn("End", Some(Msg::VoiceMode))];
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
        (!r.is_empty()).then(|| container(ui::buttons(r)).width(Length::Fill).max_width(ui::room(820.0)).padding([4, 18]).into())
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

    /// One button for the voice: a press speaks the question, and the small
    /// arrow beside it opens a menu with the other two ways.
    fn voice_button(&self, listening: bool) -> Element<'_, Msg> {
        let open = self.popup == Popup::Voice && self.sheet == Sheet::None;
        let mic = icon_btn("audio-input-microphone-symbolic", "Speak the question", listening, Some(Msg::Mic));
        let arrow = cosmic::widget::button::custom(symbol("pan-up-symbolic", 16, Tone::Plain)).class(theme::Button::Icon).name("Other ways to talk").selected(open).padding([8, 2]).on_press(Msg::Popup(Popup::Voice));
        let arrow = cosmic::widget::tooltip(arrow, small("Other ways to talk"), cosmic::widget::tooltip::Position::Top);
        self.menu_above(Popup::Voice, row![mic, arrow].align_y(Alignment::Center))
    }

    /// A menu that opens upward: the question box is at the foot of the window.
    fn menu_above<'a>(&'a self, p: Popup, button: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
        self.menu_over(self.popup == p, p, button)
    }

    pub(super) fn menu_over<'a>(&'a self, open: bool, p: Popup, button: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
        let mut pop = popover(button).position(popover::Position::Top).on_close(Msg::Popup(Popup::None));
        if open && self.sheet == if matches!(p, Popup::Built | Popup::Plan | Popup::Skill | Popup::Line) { Sheet::Settings } else { Sheet::None } {
            let room = (self.window_height - 120.0).clamp(160.0, 620.0);
            let menu = container(id_container(scrollable(self.menu(p)).spacing(4), Id::new(keys::MENU))).max_height(room);
            pop = pop.popup(ui::floating(menu).width(ui::px(300.0).min(self.width - 16.0)));
        }
        pop.into()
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
            .placeholder(if heard { "Ask about it, or send it as it is for notes" } else if self.chat.learning { "What do you want to learn about?" } else if self.chat.lesson.as_ref().is_some_and(|l| l.open.is_some()) { "Ask about this lesson" } else if self.chat.msgs.is_empty() { "Ask anything" } else { "Reply" })
            .on_action(Msg::Draft)
            .size(ui::px(READ))
            .padding(6)
            .height(Length::Shrink)
            .key_binding(composer_keys)
            // The card around it is its frame.
            .style(on_card);
        c = c.push(ui::still(id_container(container(editor).max_height(200), Id::new(ASK))));
        let mut r = Row::new().spacing(4).align_y(Alignment::Center);
        let small_window = self.narrow();
        r = r.push(self.menu_above(Popup::Add, icon_btn("list-add-symbolic", "Add to the question", self.popup == Popup::Add, Some(Msg::Popup(Popup::Add)))));
        // While it is on it stands beside the +, to be seen and switched off.
        if self.chat.research && self.can_research() {
            r = r.push(with_icon("system-search-symbolic", "Research", true, Some(Msg::Research)));
        }
        if self.overnight && !self.chat.temporary {
            r = r.push(with_icon("weather-clear-night-symbolic", "Overnight", true, Some(Msg::Overnight)));
        }
        if self.chat.learning {
            r = r.push(with_icon("accessories-dictionary-symbolic", "Lesson", true, Some(Msg::Lesson(super::lesson::Do::Mode))));
        }
        let listening = self.voice.as_ref().map(|v| !v.live).unwrap_or(false);
        let hint = match self.voice.as_ref().map(|v| v.phase) {
            _ if !listening => "",
            Some(Phase::Hearing) => "Writing it down\u{2026}",
            _ if small_window => "Listening\u{2026}",
            _ => "Listening\u{2026} stop talking when you're done",
        };
        r = r.push(small(hint).width(Length::Fill).align_x(Alignment::End));
        r = r.push(self.voice_button(listening));
        let (mark, what, send) = if self.busy.is_some() {
            ("media-playback-stop-symbolic", "Stop", Some(Msg::Stop))
        } else {
            let ready = !copying && !self.copying_project && (!self.draft.text().trim().is_empty() || !self.pending.is_empty());
            ("go-up-symbolic", "Send", ready.then_some(Msg::Send))
        };
        r = r.push(ui::round(mark, what, send));
        // A press beside its buttons is meant for the box as well.
        mouse_area(self.bar(c.push(r), 14.0)).on_press(Msg::Keyboard).into()
    }

    // ------------------------------------------------------------ settings

    fn settings_page(&self) -> Element<'_, Msg> {
        let c = container(self.settings_part()).max_width(ui::room(720.0)).padding(ui::sides(8.0, 20.0, 40.0, 20.0));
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

/// A box to type in on a card, which is its frame.
fn on_card(t: &Theme, _: text_editor::Status) -> text_editor::Style {
    let c = t.cosmic();
    let on = Color::from(c.primary(false).component.on);
    text_editor::Style { background: Color::TRANSPARENT.into(), border: Default::default(), placeholder: on.scale_alpha(0.7), value: on, selection: Color::from(c.accent.base).scale_alpha(0.4) }
}
