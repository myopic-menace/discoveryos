//! Settings: its parts, as COSMIC's own cards and rows.

use super::*;
use discovery_core::localai_review as review;
use cosmic::iced::widget::{column, row};

impl App {
    /// A row with what it is and its control, beside or under it.
    pub(super) fn item<'a>(&self, title: impl Into<String>, about: impl Into<String>, right: Option<Element<'a, Msg>>) -> Item<'a, Msg> {
        ui::item(self.narrow(), title, about, right)
    }

    /// One line: a name, a few words on how it is, and what can be pressed. In
    /// a narrow window the few words go under the name.
    pub(super) fn line<'a>(&self, name: impl Into<String>, say: impl Into<String>, tone: Tone, right: Vec<Element<'a, Msg>>) -> Element<'a, Msg> {
        let say: String = say.into();
        let few = (!say.is_empty()).then(|| small(say).tone(tone));
        if self.tight() && right.len() > 1 {
            return Column::new().spacing(6).width(Length::Fill).push(body(name)).push_maybe(few).push(ui::buttons(right)).into();
        }
        let mut r = Row::new().spacing(6).align_y(Alignment::Center).width(Length::Fill);
        r = if self.narrow() {
            r.push(Column::new().spacing(2).push(body(name)).push_maybe(few).width(Length::Fill))
        } else {
            // Shared out, so neither is squeezed by the other.
            r.push(body(name).width(Length::FillPortion(3))).push_maybe(few.map(|w| w.width(Length::FillPortion(2)).align_x(Alignment::End)))
        };
        right.into_iter().fold(r, |r, e| r.push(e)).into()
    }

    /// The same with an "i" that opens the longer words under it.
    pub(super) fn about<'a>(&self, name: &'static str, say: impl Into<String>, about: impl Into<String>, right: Vec<Element<'a, Msg>>) -> Item<'a, Msg> {
        let open = self.unfolded.contains(name);
        let info = icon_btn("dialog-information-symbolic", "What this is", open, Some(Msg::Fold(name)));
        let all = std::iter::once(info).chain(right).collect();
        Column::new().spacing(6).width(Length::Fill).push(self.line(name, say, Tone::Plain, all)).push_maybe(open.then(|| small(about.into()))).into()
    }

    /// A line with a list to pick one from; the list goes under it where it
    /// would leave the name no room.
    fn listed<'a>(&self, name: impl Into<String>, list: Element<'a, Msg>, after: Option<Element<'a, Msg>>) -> Item<'a, Msg> {
        if self.narrow() {
            return Column::new().spacing(4).push(self.line(name, "", Tone::Plain, after.into_iter().collect())).push(list).into();
        }
        Item::Row(self.line(name, "", Tone::Plain, std::iter::once(list).chain(after).collect()))
    }

    /// A line that opens what it names.
    fn goes<'a>(&self, name: impl Into<String>, say: impl Into<String>, tone: Tone, m: Option<Msg>) -> Item<'a, Msg> {
        Item::Press(cosmic::widget::list::button(self.line(name, say, tone, vec![symbol("go-next-symbolic", 16, Tone::Plain)])).on_press_maybe(m))
    }

    /// A plus at the end of a row, and the menu it opens.
    fn plus(&self, id: &str, says: &'static str) -> Element<'_, Msg> {
        let open = self.popup == Popup::Line && self.row_menu.1 == id;
        self.menu_over(open, Popup::Line, icon_btn("list-add-symbolic", says, open, Some(Msg::RowMenu(Popup::Line, 0, id.to_string()))))
    }

    pub(super) fn settings_part(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(20);
        let name = TABS.iter().find(|(t, _, _)| *t == self.tab).map(|x| x.1).unwrap_or("Settings");
        if self.tool_page.is_none() {
            c = c.push(title(name));
        }
        match self.tab {
            Tab::General => {
                let picks: Vec<Pick> = std::iter::once(Pick { id: String::new(), label: "Best for this computer".into() }).chain(self.models.iter().map(|m| Pick { id: m.id.clone(), label: m.label() })).collect();
                let cur = picks.iter().position(|p| p.id == self.prefs.default_model).unwrap_or(0);
                let names: Vec<String> = picks.iter().map(|p| p.label.clone()).collect();
                let about_you = self.prefs.about.trim();
                let mut first = vec![
                    self.listed("Model for new chats", ui::choose(names, Some(cur), move |i| Msg::PrefDefault(picks[i].clone())), None),
                    self.fold("about-you", "About you", if about_you.is_empty() { "Nothing yet".into() } else { about_you.to_string() }, || {
                        column![
                            small("About you and the answers you like: \u{201c}I garden in Colorado. Keep it short.\u{201d}"),
                            ui::named("about", field("About you", &self.prefs.about).on_input(Msg::PrefAbout)),
                        ]
                        .spacing(6)
                        .into()
                    }),
                    self.about("Morning brief", "", "The day, the weather and what finished overnight. Your town is in Tools \u{203a} Weather.", vec![ui::flip(self.prefs.morning_brief, Msg::PrefBrief)]),
                ];
                // Who reads over what a quicker model wrote, where there is someone who can.
                let readers = review::readers(&self.models);
                if !readers.is_empty() && self.models.iter().filter(|m| !m.online).count() > 1 {
                    let mut who: Vec<(String, String)> = readers.iter().map(|m| (m.id.clone(), m.label())).collect();
                    who.push((review::NOBODY.into(), "Nobody".into()));
                    let cur = who.iter().position(|w| w.0 == self.prefs.reviewer).unwrap_or(0);
                    let names: Vec<String> = who.iter().map(|w| w.1.clone()).collect();
                    first.insert(1, self.listed("Reads answers over", ui::choose(names, Some(cur), move |i| Msg::PrefReviewer(who[i].0.clone())), None));
                }
                c = c.push(section("", first));
                let apps = extras::apps(&self.home);
                if !apps.is_empty() {
                    let rows = apps.into_iter().map(|(name, file)| Item::Row(self.line(name.clone(), "", Tone::Plain, vec![btn("Open", Some(Msg::OpenFile(file.display().to_string()))), self.dots(Popup::Line, &format!("app:{name}"), "More")]))).collect();
                    c = c.push(section("Your apps", rows));
                }
                const SIZES: [(f32, &str); 4] = [(0.9, "Smaller"), (1.0, "Normal"), (1.2, "Bigger"), (1.4, "Biggest")];
                // Ctrl with + and - goes in smaller steps, and further: the nearest.
                let far = |z: f32| (self.prefs.text_scale - z).abs();
                let size = (0..SIZES.len()).min_by(|a, b| far(SIZES[*a].0).total_cmp(&far(SIZES[*b].0)));
                let mut rows = vec![
                    self.listed("Text size", ui::choose(SIZES.iter().map(|s| s.1).collect(), size, |i| Msg::TextSize(SIZES[i].0)), None),
                    self.about("Help with words in any app", words::SHORTCUT, "Highlight them and press the keys: fix, shorten, explain or translate.", vec![]),
                ];
                if self.unfolded.contains("Help with words in any app") {
                    rows.push(row![btn("Try it", Some(Msg::TryWords))].into());
                }
                // What it does first, its keys at the right: a list to look things up in.
                rows.push(self.fold("keys", "Keyboard shortcuts", String::new(), || {
                    let mut keys = Column::new().spacing(8);
                    for (what, k) in SHORTCUTS {
                        keys = keys.push(if self.narrow() { Element::from(label(what, k)) } else { row![body(what).width(Length::Fill), small(k)].spacing(12).align_y(Alignment::Center).into() });
                    }
                    keys.into()
                }));
                c = c.push(section("", rows));
            }
            Tab::Voice => {
                c = c.push(body("Talk to Local AI and hear it answer. Everything you say stays on this computer."));
                c = c.push(self.addon_card("voice", "Voice", "Hearing (Parakeet) and eleven voices to answer with (Kokoro)", addons::voice().bytes()));
                if voice::ready(&self.home) {
                    let picks: Vec<VoicePick> = voice::VOICES.iter().map(|(k, n)| VoicePick(k, n)).collect();
                    let key = self.voice_key();
                    let cur = picks.iter().position(|p| p.0 == key);
                    let names: Vec<String> = picks.iter().map(|p| p.1.to_string()).collect();
                    c = c.push(section("", vec![
                        column![
                            body("Voice"),
                            small("How answers sound"),
                            row![ui::choose(names, cur, move |i| Msg::PrefVoice(picks[i].clone())), btn("Hear it", Some(Msg::HearVoice))].spacing(6).align_y(Alignment::Center),
                        ]
                        .spacing(6)
                        
                        .into(),
                        self.item(format!("Speed \u{00b7} {:.2}\u{00d7}", self.prefs.speed), "Slower or quicker speech", Some(row![
                            // COSMIC's slider can't be reached with Tab; these can.
                            icon_btn("list-remove-symbolic", "Slower", false, (self.prefs.speed > 0.71).then(|| Msg::PrefSpeed((self.prefs.speed - 0.05).max(0.7)))),
                            container(slider(0.7..=1.4, self.prefs.speed, Msg::PrefSpeed).step(0.05_f32)).width(ui::room(200.0)),
                            icon_btn("list-add-symbolic", "Faster", false, (self.prefs.speed < 1.39).then(|| Msg::PrefSpeed((self.prefs.speed + 0.05).min(1.4)))),
                        ].spacing(4).align_y(Alignment::Center).into())),
                    ]));
                }
                c = c.push(section("", vec![column![
                    body("Two ways to talk"),
                    row![symbol("audio-input-microphone-symbolic", 16, Tone::Accent), small("The microphone writes what you say into the question box.")].spacing(10),
                    row![symbol("audio-headset-symbolic", 16, Tone::Accent), small("Talk back and forth, in the menu beside it, answers out loud and listens again. Talk over it to cut in.")].spacing(10),
                    small("With speakers, speak up a little to cut in."),
                ]
                .spacing(8)
                
                .into()]));
            }
            Tab::Pictures => {
                c = c.push(body("Ask in any chat: \u{201c}draw a fox in the snow\u{201d}, then \u{201c}make the sky darker\u{201d}. Say \u{201c}in the wallpaper style\u{201d} for a desktop picture in DiscoveryOS's look."));
                c = c.push(self.pictures_part());
            }
            Tab::Memory => {
                let notes = ai::memory(&self.home);
                let mut rows: Vec<Item<Msg>> = Vec::new();
                if notes.is_empty() {
                    rows.push(self.item("Nothing yet", "Say \u{201c}remember that\u{2026}\u{201d} in a chat and it carries it into new chats.", None));
                }
                for n in &notes {
                    rows.push(self.item(&n.text, "", Some(icon_btn("edit-delete-symbolic", "Remove", false, Some(sure("Forget this?", "It can't be brought back.", "Forget", Msg::Forget(n.clone())))))));
                }
                c = c.push(section("Things it remembers", rows));
                c = c.push(self.corrections_part());
                c = c.push(section("Looking back", vec![switch("Use earlier chats", if self.prefs.extra_tools.is_empty() { "Finds what you wrote before when it fits your question. Only while Offline only is on." } else { "Finds what you wrote before when it fits your question. Only while Offline only is on and you have no added tools." }, self.prefs.recall_chats, Some(Msg::PrefRecallChats))]));
                let r = extras::ratings(&self.home);
                let about = "Thumbs under an answer shape how long the next ones are and how they look.";
                let (said, about) = if r.is_empty() { ("Nothing yet".to_string(), about) } else { (extras::taste_words(&r), about) };
                c = c.push(section("What it has learned from your thumbs", vec![self.item(said, about, (!r.is_empty()).then(|| btn("Start over", Some(sure("Start over?", "What your thumbs up and down taught it is gone for good.", "Start over", Msg::ForgetTaste)))))]));
            }
            Tab::Tools => match self.tool_page {
                Some(k) => c = c.push(self.tool_page_view(k)),
                None => c = c.push(self.tools_part()),
            },
            Tab::Models => c = c.push(self.models_part()),
            Tab::Checkins => c = c.push(self.checkins_part()),
            Tab::Phone => c = c.push(self.phone_part()),
            Tab::Forge => c = c.push(self.forge_part()),
            Tab::Skills => c = c.push(self.skills_part()),
            Tab::Schedules => c = c.push(self.schedules_part()),
            Tab::Drop => c = c.push(self.drop_part()),
            Tab::Data => {
                let keep = |d: u32, l: &'static str| -> Element<'_, Msg> { pick(l, self.prefs.keep_days == d, Some(Msg::PrefKeep(d))) };
                c = c.push(section("", vec![
                    switch("Offline only", "No web search, weather or online models", self.prefs.offline, Some(Msg::PrefOffline)),
                    self.item("Delete chats after", "Pinned chats and chats in projects are kept", Some(ui::buttons(vec![keep(30, "30 days"), keep(365, "1 year"), keep(0, "Never")]))),
                    self.item("Export everything", "All chats as Markdown files, in a folder you pick", Some(btn("Export\u{2026}", Some(Msg::ExportAll)))),
                ]));
                c = c.push(body("Chats, projects and memory stay in your home folder, readable only by you, and are in your backups. Private chats are never kept."));
            }
        }
        c.into()
    }

    /// Settings › Models › Online models (5.124): any service with a key,
    /// not only Claude, for the times a bigger brain helps.
    pub(super) fn online_part(&self) -> Element<'_, Msg> {
        let mut rows: Vec<Item<Msg>> = Vec::new();
        if discovery_core::claude::has_key(&self.home) {
            rows.push(self.item("Claude", "Its key is kept in Ground Control \u{203a} AI helpers, with its monthly limit", None));
        }
        for sv in &self.online.services {
            let what = if sv.models.is_empty() { format!("No models picked yet \u{00b7} {}", online::usage_words(&self.home, &sv.id)) } else { format!("{} \u{00b7} {}", sv.models.join(", "), online::usage_words(&self.home, &sv.id)) };
            rows.push(self.item(&sv.name, &what, Some(row![btn("Models\u{2026}", Some(Msg::OnChange(sv.id.clone()))), icon_btn("edit-delete-symbolic", "Remove", false, Some(sure(&format!("Remove {}?", sv.name), "Its key is forgotten. To use it again you paste a key again.", "Remove", Msg::OnRemove(sv.id.clone()))))].spacing(6).align_y(Alignment::Center).into())));
        }
        let f = &self.on;
        let open = self.online_open || f.offer.is_some() || f.busy || f.error.is_some();
        let words = row![label("Add a service", "ChatGPT, DeepSeek, Gemini and others, with your own key"), symbol(if open { "pan-up-symbolic" } else { "pan-down-symbolic" }, 16, Tone::Plain)].spacing(12).align_y(Alignment::Center);
        rows.push(Item::Press(cosmic::widget::list::button(words).on_press(Msg::OnlineOpen(!open))));
        if !open {
            return section("Online models", rows);
        }
        let mut add = Column::new().spacing(10);
        if let Some((id, list, ticked)) = &f.offer {
            let name = self.online.services.iter().find(|s| &s.id == id).map(|s| s.name.clone()).unwrap_or_default();
            add = add.push(body(format!("Which {name} models should Local AI offer?")));
            if list.len() > 12 {
                add = add.push(ui::named("online-find", field("Find a model", &f.find).on_input(Msg::OnFind)));
            }
            let q = f.find.trim().to_lowercase();
            // Ticked ones first, then the rest by name; a long list is cut short.
            let mut shown: Vec<&String> = list.iter().filter(|m| q.is_empty() || m.to_lowercase().contains(&q)).collect();
            shown.sort_by_key(|m| !ticked.contains(m));
            let more = shown.len().saturating_sub(40);
            let mut chips = Row::new().spacing(6);
            for m in shown.into_iter().take(40) {
                let on = ticked.contains(m);
                chips = chips.push(pick(m.clone(), on, Some(Msg::OnToggle(m.clone()))));
            }
            add = add.push(chips.wrap());
            if more > 0 {
                add = add.push(small(format!("{more} more: type part of a name to find one.")));
            }
            add = add.push(row![go("Save", Some(Msg::OnSave)), btn("Cancel", Some(Msg::OnCancel))].spacing(8).align_y(Alignment::Center));
        } else {
            add = add.push(small("Its models join the model menu. Nothing is sent unless you pick one."));
            let mut chips = Row::new().spacing(6);
            for (id, name, _, _) in online::PRESETS {
                let on = f.preset == id;
                chips = chips.push(pick(name, on, Some(Msg::OnPreset(id))));
            }
            add = add.push(chips.wrap());
            if let Some((id, name, _, at)) = online::PRESETS.iter().find(|x| x.0 == f.preset) {
                if *id == "other" {
                    add = add.push(small("Any service that speaks the ChatGPT way works, like Together, Fireworks, Perplexity or one at work."));
                    add = add.push(row![
                        ui::named("online-name", field("Its name", &f.name).on_input(Msg::OnName).width(ui::room(150.0))),
                        ui::named("online-url", field("https://\u{2026}/v1", &f.url).on_input(Msg::OnUrl)),
                    ].spacing(6));
                    add = add.push(small(*at));
                } else {
                    add = add.push(small(format!("Get a key for {name} at {at}. Using it is paid to them, by what you use.")));
                }
                let ready = !f.busy && !f.key.trim().is_empty() && (*id != "other" || (!f.url.trim().is_empty() && !f.name.trim().is_empty()));
                add = add.push(row![
                    ui::named("online-key", secret("Paste the key", &f.key).on_input(Msg::OnKey).on_submit_maybe(ready.then_some(Msg::OnConnect).map(|m| move |_: String| m.clone()))),
                    go(if f.busy { "Checking\u{2026}" } else { "Connect" }, ready.then_some(Msg::OnConnect)),
                ].spacing(6).align_y(Alignment::Center));
                add = add.push(small("The key stays on this computer, readable only by you."));
            } else if f.busy {
                add = add.push(small("Asking which models it has\u{2026}"));
            }
        }
        if let Some(e) = &f.error {
            add = add.push(body(e.clone()).tone(Tone::Bad));
        }
        rows.push(add.into());
        section("Online models", rows)
    }

    /// A line that opens when it's pressed: its name, a few words, and what is inside.
    fn fold<'a>(&self, id: &'static str, name: &str, what: String, inside: impl FnOnce() -> Element<'a, Msg>) -> Item<'a, Msg> {
        let c = column![self.fold_head(id, name, what)].spacing(8);
        if self.unfolded.contains(id) { c.push(inside()).into() } else { c.into() }
    }

    /// Its head alone, for what opens as rows of its own.
    pub(super) fn fold_head<'a>(&self, id: &'static str, name: &str, what: String) -> Element<'a, Msg> {
        let open = self.unfolded.contains(id);
        let mut words = Row::new().spacing(12).align_y(Alignment::Center).width(Length::Fill);
        words = if what.is_empty() {
            words.push(body(name.to_string()).width(Length::Fill))
        } else if self.narrow() {
            words.push(label(name, what))
        } else {
            // The few words are cut off when there's no room, never the name.
            words.push(body(name.to_string())).push(container(ui::one_line(small(what))).width(Length::Fill).align_x(Alignment::End))
        };
        let face = row![words, symbol(if open { "pan-up-symbolic" } else { "pan-down-symbolic" }, 16, Tone::Plain)].spacing(12).align_y(Alignment::Center);
        cosmic::widget::button::custom(face).class(ui::plain()).padding([6, 0]).width(Length::Fill).on_press(Msg::Fold(id)).into()
    }

    /// Add a ready-made MCP tool server, or any other by its command or address.
    fn mcp_form(&self) -> Element<'_, Msg> {
        let f = &self.mcp;
        let mut col = column![body("Tool server (MCP)")].spacing(10);
        col = col.push(small("Pick a ready one or add your own. It starts only when it's used."));
        let mut chips = Row::new().spacing(6);
        for (i, (name, _, cmd, _)) in discovery_core::localai_mcp::READY.iter().enumerate() {
            let have = self.prefs.extra_tools.iter().any(|x| x.kind == "mcp" && x.url == *cmd);
            let on = f.target == *cmd;
            chips = chips.push(pick(*name, on || have, (!have).then_some(Msg::McpReady(i))));
        }
        col = col.push(chips.wrap());
        if let Some((_, what, _, _)) = discovery_core::localai_mcp::READY.iter().find(|r| r.2 == f.target.trim()) {
            col = col.push(small(*what));
        }
        // Side by side only where the longer hint fits on its line.
        let target = ui::named("mcp-target", field("Command or https:// address", &f.target).on_input(Msg::McpTarget).on_submit(move |_| Msg::McpAdd));
        let name = field("Name", &f.name).on_input(Msg::McpName);
        col = col.push(if self.narrow() { Element::from(column![ui::named("mcp-name", name), target].spacing(6)) } else { row![ui::named("mcp-name", name.width(ui::room(130.0))), target].spacing(6).into() });
        if discovery_core::localai_mcp::is_web(f.target.trim()) {
            col = col.push(ui::named("mcp-token", secret("Its key, if it needs one", &f.token).on_input(Msg::McpToken)));
        }
        if let Some(pkg) = discovery_core::localai_mcp::missing(f.target.trim()) {
            col = col.push(row![body(format!("This one needs {pkg} first.")).tone(Tone::Warn), btn(&format!("Get {pkg}"), Some(Msg::McpHelper(pkg)))].spacing(10).align_y(Alignment::Center));
        }
        col = col.push(row![go(if f.busy { "Asking for its tools\u{2026}" } else { "Add" }, (!f.busy && !f.target.trim().is_empty()).then_some(Msg::McpAdd))].spacing(8));
        if let Some(e) = &f.error {
            col = col.push(body(e.clone()).tone(Tone::Bad));
        }
        col = col.push(small("It runs as you, like any app you install, so add only ones you trust."));
        col.into()
    }

    /// Settings › Tools: each tool with its switch, and a page of its own.
    fn tools_part(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(20);
        c = c.push(body("The Tools button in a chat switches them for that chat only."));
        let mut rows: Vec<Item<Msg>> = Vec::new();
        for (k, name, _) in discovery_core::localai_tools::SWITCHES {
            // The switch and the way to the tool's page have separate hit targets.
            let details = if self.narrow() { row![symbol(tool_icon(k), 16, Tone::Plain), label(name, self.tool_summary(k))] } else { row![symbol(tool_icon(k), 16, Tone::Plain), ui::one_line(body(name)).width(ui::px(190.0)), ui::one_line(small(self.tool_summary(k))).width(Length::Fill)] };
            let details = details.spacing(12).align_y(Alignment::Center);
            let details = ui::menu_item(details, Some(Msg::ToolPage(Some(k))));
            let switch = ui::flip(self.prefs.tool_on(k), move |v| Msg::PrefTool(k, v));
            rows.push(Item::Row(row![details, switch].spacing(12).align_y(Alignment::Center).into()));
        }
        c = c.push(section("", rows));
        let mut t: Vec<Item<Msg>> = Vec::new();
        let drop_tool = |name: &str, i| sure(&format!("Remove {name}?"), "Chats can't use it any more, and its key is forgotten.", "Remove", Msg::RemoveTool(i));
        for (i, x) in self.prefs.extra_tools.iter().enumerate() {
            if x.kind == "mcp" {
                let n = discovery_core::localai_mcp::tools(&self.home, &discovery_core::localai_tools::slug(&x.name)).len();
                let what = format!("{} \u{00b7} {}", if n == 0 { "No tools found yet".to_string() } else { format!("{n} tool{}", if n == 1 { "" } else { "s" }) }, x.url);
                t.push(self.item(&x.name, &what, Some(row![btn("Refresh", Some(Msg::McpRefresh(i))), icon_btn("edit-delete-symbolic", "Remove", false, Some(drop_tool(&x.name, i)))].spacing(6).align_y(Alignment::Center).into())));
                continue;
            }
            t.push(self.item(&x.name, if x.kind == "server" { &x.url } else { "Tool file" }, Some(icon_btn("edit-delete-symbolic", "Remove", false, Some(drop_tool(&x.name, i))))));
        }
        if !t.is_empty() {
            c = c.push(section("Tools you added", t));
        }
        let address = || ui::named("tool-url", field("http://localhost:9000", &self.tool_url).on_input(Msg::ToolUrl).on_submit(move |_| Msg::AddServer));
        let other = || column![
            body("Address or file"),
            small("A tool server's address (OpenAPI), or a tool file (.json)"),
            if self.narrow() {
                Element::from(column![ui::named("tool-name", field("Name", &self.tool_name).on_input(Msg::ToolName)), row![address(), btn("Add", Some(Msg::AddServer))].spacing(6).align_y(Alignment::Center)].spacing(6))
            } else {
                row![ui::named("tool-name", field("Name", &self.tool_name).on_input(Msg::ToolName).width(ui::room(110.0))), address(), btn("Add", Some(Msg::AddServer))].spacing(6).align_y(Alignment::Center).into()
            },
            btn("Add a tool file\u{2026}", Some(Msg::AddToolFile)),
        ]
        .spacing(8);
        c = c.push(section("", vec![self.fold("own-tool", "Add your own tool", String::new(), || column![self.mcp_form(), ui::rule(), other()].spacing(16).into())]));
        c.into()
    }

    /// Settings › Tools › Your folders: finding things by meaning (5.122).
    fn index_rows(&self) -> Element<'_, Msg> {
        use discovery_core::localai_index as ix;
        const ABOUT: &str = "Finds your files by what they say. This all stays on this computer.";
        let mut rows: Vec<Item<Msg>> = Vec::new();
        let name = "Find by meaning";
        match &self.index {
            None => rows.push(self.about(name, "Looking\u{2026}", ABOUT, vec![])),
            Some(st) if st.running => {
                let p = st.progress.clone().unwrap_or_default();
                let words = if p.state == "getting" { format!("Getting the search model: {}%", p.done) } else if p.total > 0 { format!("{} of {} files read", p.done, p.total) } else { "Starting\u{2026}".into() };
                rows.push(self.about(name, words, format!("{ABOUT} Reading goes on with Local AI closed."), vec![]));
            }
            Some(st) => {
                let more = || self.dots(Popup::Line, "index", "More");
                rows.push(if !st.model {
                    self.about(name, format!("{} GB", ix::MODEL_GB), format!("{ABOUT} Needs a small model, then reads your folders once."), vec![btn("Get it", Some(Msg::IndexStart))])
                } else if st.updated == 0 {
                    self.about(name, "Not read yet", format!("{ABOUT} The first time takes a while."), vec![btn("Read now", Some(Msg::IndexStart))])
                } else {
                    self.about(name, format!("{} files", st.with_text), ABOUT, vec![more()])
                });
                if !st.scans {
                    rows.push(self.about("Scans and photos", "", "Photos and scans of pages are skipped until you add a reader for printed letters.", vec![btn("Add it", Some(Msg::IndexScans))]));
                }
            }
        }
        section("", rows)
    }

    /// One tool's own page in Settings › Tools.
    fn tool_page_view(&self, k: &'static str) -> Element<'_, Msg> {
        let (_, name, what) = discovery_core::localai_tools::SWITCHES.iter().copied().find(|x| x.0 == k).unwrap_or(("", "Tool", ""));
        let mut c = Column::new().spacing(20);
        c = c.push(row![ui::link("go-previous-symbolic", "Tools", Msg::ToolPage(None))]);
        c = c.push(row![symbol(tool_icon(k), 32, Tone::Accent), column![title(name)].push_maybe((!matches!(k, "files" | "computer")).then(|| small(what))).width(Length::Fill), ui::flip(self.prefs.tool_on(k), move |v| Msg::PrefTool(k, v))].spacing(16).align_y(Alignment::Center));
        let seg = |on: bool, t: String, m: Msg| -> Element<'_, Msg> { pick(t, on, Some(m)) };
        let p = &self.prefs;
        match k {
            "search" => {
                let n = |v: u8, t: &str| seg(p.search_results == v, t.to_string(), Msg::SearchResults(v));
                c = c.push(section("", vec![
                    self.item("Results it reads", "Fewer is quicker and uses less of the model's memory", Some(row![n(3, "3"), n(5, "5"), n(0, "All")].spacing(4).into())),
                    switch("Strict safe search", "Leaves out adult results", p.safe_search, Some(Msg::SafeSearch)),
                ]));
                c = c.push(body("Searches go to DuckDuckGo, without an account."));
            }
            "library" => {
                let mut rows: Vec<Item<Msg>> = Vec::new();
                for b in &self.books {
                    let on = !p.books_off.contains(&b.name);
                    let nm = b.name.clone();
                    rows.push(ui::tick(b.title.clone(), on, move |v| Msg::BookOn(nm.clone(), v)));
                }
                if rows.is_empty() {
                    rows.push(self.item("No books found yet", "Kiwix books (.zim) in your Kiwix folder, Downloads or another drive show up here.", None));
                }
                c = c.push(section("Books it may look in", rows));
                c = c.push(body("Newer editions come in by themselves."));
            }
            "files" => {
                let mut rows: Vec<Item<Msg>> = Vec::new();
                for f in &self.folders.folders {
                    let name = f.clone();
                    let list = ui::choose(vec!["Only read", "Read and edit"], Some(self.folders.can_edit(f) as usize), move |i| Msg::FolderEdit(name.clone(), i == 1));
                    rows.push(self.listed(f.clone(), list, Some(self.dots(Popup::Line, &format!("folder:{f}"), "More"))));
                }
                rows.push(self.about(
                    "Add a folder",
                    if rows.is_empty() { "None shared yet" } else { "" },
                    "Local AI can only see the folders listed here. To change a file it asks you first, and keeps the earlier copy. Ground Control \u{203a} AI helpers has the same folders.",
                    vec![self.plus("add-folder", "Add a folder")],
                ));
                c = c.push(section("", rows));
                c = c.push(self.index_rows());
            }
            "fix" => {
                c = c.push(body("Say what's wrong, like \u{201c}there's no sound\u{201d}. It looks for the cause and changes nothing until you press Do it."));
            }
            "computer" | "terminal" => {
                let every = p.check_every_step;
                let ask = ui::choose(vec!["What can't be undone", "Every step"], Some(every as usize), |i| Msg::CheckEveryStep(i == 1));
                let mut rows: Vec<Item<Msg>> = vec![self.listed("Check with me before", ask, None)];
                if k == "computer" {
                    let (best, why) = pc::suited_here();
                    // By the names the model list shows.
                    let called = |id: &str| self.models.iter().find(|m| m.id == id).map_or_else(|| { let (n, s) = ai::friendly(id, ""); format!("{n} {s}").trim().to_string() }, |m| m.label());
                    let sees = "Model that sees the screen";
                    let get = || vec![btn("Get it", Some(Msg::Pull(best.to_string())))];
                    rows.push(match pc::eyes_model(&self.home) {
                        Some(m) if m.starts_with(best) => self.about(sees, called(&m), why, vec![]),
                        Some(m) => self.about(sees, called(&m), format!("{} suits this computer better: {why}", called(best)), get()),
                        None => self.about(sees, "None yet", format!("It needs a model that sees pictures. {} suits this computer: {why}", called(best)), get()),
                    });
                    // A bigger model leads long jobs, where there is room for one.
                    let leads = "A bigger model for long jobs";
                    if let Some(l) = pc::lead_to_show(&self.home) {
                        let name = self.models.iter().find(|m| m.id == l).map_or(l, |m| m.label());
                        rows.push(self.about(leads, "", format!("{name} splits the job into parts, goes over them on the way and checks at the end. Slower, and surer."), vec![ui::flip(p.long_model != pc::NO_LEAD, Msg::ComputerLead)]));
                    } else if pc::lead_fits() {
                        rows.push(self.about(leads, "17 GB", "Muse Glimmer splits a long job into parts and checks that they are done. Without it, the model above does that.", vec![btn("Get it", Some(Msg::Pull(pc::LEAD_TO_GET.to_string())))]));
                    }
                    // The model has its own row above.
                    let lacking: Vec<String> = pc::missing(&self.home).into_iter().filter(|m| !m.starts_with("a model")).collect();
                    if !lacking.is_empty() {
                        let n = lacking.len();
                        rows.push(self.fold("lacking", "Still needed", format!("{n} thing{}", if n == 1 { "" } else { "s" }), || lacking.iter().fold(Column::new().spacing(4), |c, l| c.push(small(l.clone()))).into()));
                    }
                    // Nothing listens without the voice add-on, so it doesn't show as on.
                    let hears = voice::ready(&self.home);
                    let on: Element<Msg> = if hears { ui::flip(!p.computer_deaf, Msg::ComputerListens) } else { btn("Voice", Some(Msg::SettingsTab(Tab::Voice))) };
                    rows.push(self.about("Listen while it works", if hears { "" } else { "Needs Voice" }, "Say \u{201c}stop\u{201d}, \u{201c}wait\u{201d}, or what to change.", vec![on]));
                    rows.push(self.about("Icon in the panel", "", "Give it a job, answer it or stop it from there, also with its window closed.", vec![ui::flip(panel::icon_is_in(&self.home), Msg::PanelIcon)]));
                    rows.push(self.about("See the screen", "", "If you turned down COSMIC's question about screenshots, have it ask again.", vec![btn("Ask again", Some(Msg::SeeScreen))]));
                }
                rows.push(self.about("Stop it", "Super + Escape", if k == "computer" && pc::mouse_watch_ready() { "Or click the notice. Taking the mouse yourself pauses it." } else { "Or click the notice." }, vec![]));
                c = c.push(section("", rows));
                if k == "computer" {
                    c = c.push(section("", vec![self.fold("never", "What it will never do", String::new(), || {
                        small("It never types passwords or codes, and nothing it reads on a page or in mail can give it orders. Pictures of your screen stay on this computer.").into()
                    })]));
                } else {
                    c = c.push(body("Commands that only look (like how full the drive is) run straight away; anything that changes something waits for your OK on a card. It never runs administrator commands: those you type yourself, with your own password."));
                }
            }
            "code" => {
                let s = |v: u32, t: &str| seg(p.code_seconds == v, t.to_string(), Msg::CodeSeconds(v));
                c = c.push(section("", vec![
                    self.item("Time limit for each run", "A program still running then is stopped", Some(row![s(10, "10 s"), s(0, "20 s"), s(60, "1 min"), s(120, "2 min")].spacing(4).wrap().into())),
                    switch("Let code use the internet", "Your files stay sealed off either way", p.code_net, Some(Msg::CodeNet)),
                ]));
                c = c.push(body(if discovery_core::localai_tools::sandbox_ready() { "Programs run sealed off: they can't see your files or change anything on the computer." } else { "Running code needs bubblewrap and Python, which aren't on this computer yet." }));
            }
            "notes" => {
                use discovery_core::localai_obsidian as ob;
                let shared = ob::shared(&self.home);
                let mut vaults = ob::known(&self.home);
                for v in &shared {
                    if !vaults.iter().any(|x| std::fs::canonicalize(&x.path).ok().as_ref() == Some(&v.path)) {
                        vaults.push(v.clone());
                    }
                }
                let mut rows: Vec<Item<Msg>> = Vec::new();
                for v in &vaults {
                    let real = std::fs::canonicalize(&v.path).unwrap_or(v.path.clone());
                    let is_shared = shared.iter().any(|s| s.path == real);
                    // Shared as its own folder, kept by name when it's in the home folder (as Ground Control does).
                    let key = v.path.strip_prefix(&self.home).map(|r| r.to_string_lossy().into_owned()).unwrap_or_else(|_| v.path.display().to_string());
                    let own = self.folders.folders.iter().any(|f| f == &key);
                    let edit = own && self.folders.can_edit(&key);
                    let what = if !is_shared { "Not shared: Local AI can't see it".to_string() } else if own { if edit { "Shared: it can read and, after your OK, add to notes".into() } else { "Shared: it can read notes".into() } } else { "Shared, as part of a folder you share".into() };
                    let ctl: Element<Msg> = if is_shared && !own {
                        Space::new().into()
                    } else if own {
                        row![seg(!edit, "Only read".into(), Msg::FolderEdit(key.clone(), false)), seg(edit, "Read and add".into(), Msg::FolderEdit(key.clone(), true)), quiet("Stop sharing", Some(Msg::FolderShare(key.clone(), false)))].spacing(4).align_y(Alignment::Center).wrap().into()
                    } else {
                        btn("Share it", Some(Msg::FolderShare(key.clone(), true)))
                    };
                    let shown = v.path.strip_prefix(&self.home).map(|r| format!("~/{}", r.display())).unwrap_or_else(|_| v.path.display().to_string());
                    rows.push(self.item(&v.name, format!("{what} \u{00b7} {shown}"), Some(ctl)));
                }
                if rows.is_empty() {
                    rows.push(self.item("No Obsidian vault found", "Open Obsidian once, or share the folder your vault is in under Tools \u{203a} Your folders.", Some(btn("Share a folder\u{2026}", Some(Msg::FolderPick)))));
                }
                c = c.push(section("Your vaults", rows));
                c = c.push(body("Ask \u{201c}what did I write about the garden?\u{201d} or \u{201c}add this to today's daily note\u{201d}. Adding waits for your OK, and the earlier version is kept."));
            }
            "skills" => {
                let n = discovery_core::localai_skills::all(&self.home).iter().filter(|k| !k.guide()).count();
                c = c.push(section("", vec![self.item(if n == 0 { "No skills yet".to_string() } else { format!("{n} skill{}", if n == 1 { "" } else { "s" }) }, "Make, change and switch off skills", Some(btn("Open Skills", Some(Msg::SettingsTab(Tab::Skills)))))]));
            }
            "pictures" => {
                let now = if addons::ready(&self.home, "pictures") { addons::picture_model(&self.home).name } else { "None yet".into() };
                c = c.push(section("", vec![self.item("Picture model", &now, Some(btn("Change\u{2026}", Some(Msg::SettingsTab(Tab::Pictures)))))]));
            }
            "weather" => {
                let units: Element<Msg> = match &p.place {
                    Some(pl) => row![seg(pl.fahrenheit, "\u{00b0}F, mph".into(), Msg::Units(true)), seg(!pl.fahrenheit, "\u{00b0}C, km/h".into(), Msg::Units(false))].spacing(4).into(),
                    None => small("Set a town first").into(),
                };
                c = c.push(section("", vec![
                    column![
                        body("Your town"),
                        small("Only its name is looked up (Open-Meteo, no account)."),
                        row![ui::named("place", field("Town, like Denver", &self.place_text).on_input(Msg::PlaceText).on_submit(move |_| Msg::PlaceFind)), btn("Set", Some(Msg::PlaceFind))].spacing(6).align_y(Alignment::Center),
                    ]
                    .spacing(6)
                    
                    .into(),
                    self.item("Units", "", Some(units)),
                ]));
            }
            "memory" => {
                let n = ai::memory(&self.home).len();
                c = c.push(section("", vec![self.item(if n == 0 { "Nothing remembered yet".to_string() } else { format!("{n} thing{} remembered", if n == 1 { "" } else { "s" }) }, "Say \u{201c}remember that\u{2026}\u{201d} in a chat. Private chats never remember anything.", Some(btn("Open Memory", Some(Msg::SettingsTab(Tab::Memory)))))]));
            }
            "time" => {
                let now = discovery_core::util::now_unix();
                let mut rows: Vec<Item<Msg>> = Vec::new();
                for t in &self.timers {
                    let left = if t.id == "stopwatch" { extras::mmss(t.banked + if t.started > 0 { now - t.started } else { 0 }) } else { extras::mmss(t.ends - now) };
                    rows.push(self.item(&t.label, &left, Some(btn(if t.id == "stopwatch" { "Clear" } else { "Cancel" }, Some(Msg::CancelTimer(t.id.clone()))))));
                }
                if rows.is_empty() {
                    rows.push(self.item("No timers running", "Say \u{201c}set a 10 minute timer for the tea\u{201d}. It rings even with Local AI closed.", None));
                }
                c = c.push(section("", rows));
            }
            "today" => {
                let set = self.account.set_up();
                let what = if set { "What it reads, and how often" } else { "Nothing is sent until you press Send" };
                c = c.push(section("", vec![self.item(if set { "Your mail and calendars" } else { "Nothing connected yet" }, what, Some(btn("Open Check-ins", Some(Msg::SettingsTab(Tab::Checkins)))))]));
            }
            _ => {
                let mut js = extras::jobs(&self.home);
                js.retain(|j| j.schedule.is_empty());
                let mut rows: Vec<Item<Msg>> = Vec::new();
                for j in js.iter().rev() {
                    let state = if !j.done && j.started > 0 { "Working on it now".to_string() } else if !j.done { "Waiting for its turn".to_string() } else if j.error.is_empty() { "Done \u{00b7} the answer is in its chat".to_string() } else { format!("Didn't finish: {}", j.error) };
                    let act: Element<Msg> = if j.done { btn("Open", Some(Msg::OpenChat(j.chat.clone()))) } else { btn("Cancel", Some(Msg::CancelJob(j.id.clone()))) };
                    rows.push(self.item(if j.title.is_empty() { &j.task } else { &j.title }, &state, Some(act)));
                }
                if rows.is_empty() {
                    rows.push(self.item("Nothing for tonight", "In a chat, press + and Overnight, or say \u{201c}by morning\u{201d}", None));
                }
                c = c.push(section("", rows));
                if js.iter().any(|j| !j.done) {
                    c = c.push(row![fill(), btn("Do them now", Some(Msg::RunJobsNow))]);
                }
                // Which model does them: the best one here, unless one is picked.
                let order = discovery_core::localai_night::order(&self.models, &ai::Prefs { night_model: String::new(), ..self.prefs.clone() }, false, self.run_room);
                if let Some(best) = order.first() {
                    let ids: Vec<String> = std::iter::once(String::new()).chain(order.iter().map(|m| m.id.clone())).collect();
                    let names: Vec<String> = std::iter::once(format!("Best here \u{00b7} {}", best.label())).chain(order.iter().map(|m| m.label())).collect();
                    let on = ids.iter().position(|i| *i == self.prefs.night_model).unwrap_or(0);
                    c = c.push(section("", vec![self.item("Model", "", Some(ui::choose(names, Some(on), move |i| Msg::NightModel(ids[i].clone()))))]));
                }
                let n = jobs::all(&self.home).iter().filter(|s| s.on).count();
                c = c.push(section("", vec![self.item("At times you set", &if n == 0 { "Like every Friday at 5 PM".to_string() } else { format!("{n} job{} set", if n == 1 { "" } else { "s" }) }, Some(btn("Open Schedules", Some(Msg::SettingsTab(Tab::Schedules)))))]));
            }
        }
        c.into()
    }

    /// Settings › Pictures: the picture models, a box to search them or
    /// Hugging Face, or to paste a link to one.
    fn pictures_part(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(20);
        if !addons::pictures_fit() && !addons::ready(&self.home, "pictures") && std::env::var_os("DISCOVERY_DEMO_SIZE").is_none() {
            c = c.push(section("", vec![self.item("Not on this computer", "Making pictures needs a graphics chip and at least 16 GB of memory, so it isn't offered here.", None)]));
            return c.into();
        }
        c = c.push(row![
            ui::named("pic-query", field("Search, or paste a link", &self.pic_query).on_input(Msg::PicQuery).on_submit(move |_| Msg::PicLook)),
            btn(if self.pic_looking { "Looking\u{2026}" } else { "Look up" }, (!self.pic_looking && !self.pic_query.trim().is_empty()).then_some(Msg::PicLook)),
        ]
        .spacing(6)
        .align_y(Alignment::Center));
        let q = self.pic_query.trim().to_lowercase();
        let cur = addons::picture_model(&self.home).key;
        let mut rows: Vec<Item<Msg>> = Vec::new();
        for m in addons::all_picture_models(&self.home) {
            if !q.is_empty() && !q.contains('/') && !format!("{} {} {}", m.name, m.about, m.tag).to_lowercase().contains(&q) {
                continue;
            }
            let here = addons::picture_model_here(&self.home, &m) && addons::picture_engine(&self.home).exists();
            let getting = self.addon.as_ref().map(|a| a.0 == "pictures").unwrap_or(false) && self.addon_model.as_deref() == Some(m.key.as_str());
            let more = m.bytes_more(&self.home) + addons::picture_engine_more(&self.home);
            let right: Element<Msg> = if getting {
                btn(if self.pausing_addon() { "Pausing\u{2026}" } else { "Pause" }, (!self.pausing_addon()).then_some(Msg::AddonStop))
            } else if here && m.key == cur {
                row![symbol("object-select-symbolic", 16, Tone::Good), bold("In use").tone(Tone::Good)].spacing(5).align_y(Alignment::Center).into()
            } else if here {
                row![go("Use", Some(Msg::PicUse(m.key.clone()))), quiet("Remove", Some(sure(&format!("Remove {}?", m.name), "To use it again it has to be downloaded again.", "Remove", Msg::PicRemove(m.key.clone()))))].spacing(4).align_y(Alignment::Center).into()
            } else {
                let got = addons::waiting(&self.home, &addons::pictures_for(&m));
                go(if got > 0 { format!("Resume \u{00b7} {} left", gb(more.saturating_sub(got))) } else { format!("Get \u{00b7} {}", gb(more)) }, self.addon.is_none().then(|| Msg::PicGet(m.key.clone())))
            };
            let tag = small(m.tag.clone()).tone(Tone::Accent);
            let facts = if here { format!("{} on this computer", gb(m.bytes())) } else if more < m.bytes() { format!("{} more to download (shares {} with what's here)", gb(more), gb(m.bytes() - more)) } else { format!("{} to download", gb(more)) };
            let facts = if m.edits { format!("{facts} \u{00b7} can change a picture") } else { facts };
            let mut col = Column::new().spacing(6);
            col = col.push(row![column![row![bold(m.name.clone()), tag].spacing(8).align_y(Alignment::Center).wrap(), small(m.about.clone()), small(facts)].spacing(3).width(Length::Fill), right].spacing(12).align_y(Alignment::Center));
            if getting {
                if let Some((_, done, total, _)) = &self.addon {
                    let pct = if *total > 0 { *done as f32 / *total as f32 } else { 0.0 };
                    col = col.push(column![meter(pct), small(format!("{} of {} \u{00b7} it carries on if the connection drops", gb(*done), gb(*total)))].spacing(5));
                }
            }
            rows.push(col.into());
        }
        if rows.is_empty() {
            rows.push(self.item("None of these match", "Press Look up to search Hugging Face, or paste a link to a model there.", None));
        }
        c = c.push(section("", rows));
        let big: Vec<String> = addons::all_picture_models(&self.home).into_iter().filter(|m| m.full_size).map(|m| m.name).collect();
        if !big.is_empty() {
            let what = format!("{} draws at 2048 \u{00d7} 2048 (and as big wide or tall) instead of about 1024: finer detail, about four times the wait. The other models stay as they are.", big.join(" and "));
            c = c.push(section("", vec![switch("Full-size pictures", &what, self.prefs.picture_full_size, Some(Msg::PicFull))]));
        }
        if !self.pic_found.is_empty() {
            let mut f: Vec<Item<Msg>> = Vec::new();
            for (id, downloads) in &self.pic_found {
                f.push(self.item(id, format!("{downloads} downloads"), Some(btn("Add", (!self.pic_looking && self.addon.is_none()).then(|| Msg::PicAdd(id.clone()))))));
            }
            c = c.push(section("On Hugging Face", f));
        }
        c = c.push(body("From Hugging Face, Stable Diffusion and SDXL models that come as one file work best."));
        c.into()
    }

    /// Pause was pressed, and it is on its way to a stop.
    fn pausing_addon(&self) -> bool {
        self.addon.as_ref().is_some_and(|a| a.3.load(Ordering::Relaxed))
    }

    /// An add-on's card: what it is, its size, and Get, its progress, or Remove.
    pub(super) fn addon_card(&self, key: &'static str, name: &str, what: &str, bytes: u64) -> Element<'_, Msg> {
        let mut col = Column::new().spacing(8);
        let ready = addons::ready(&self.home, key);
        let right: Element<Msg> = if ready {
            row![body("Ready").tone(Tone::Good), btn("Remove", Some(sure(&format!("Remove {name}?"), "To use it again it has to be downloaded again.", "Remove", Msg::AddonRemove(key))))].spacing(10).align_y(Alignment::Center).into()
        } else if self.addon.as_ref().map(|a| a.0 == key).unwrap_or(false) {
            btn(if self.pausing_addon() { "Pausing\u{2026}" } else { "Pause" }, (!self.pausing_addon()).then_some(Msg::AddonStop))
        } else {
            let got = match key {
                "voice" => addons::waiting(&self.home, &addons::voice()),
                "phone" => addons::waiting(&self.home, &addons::phone()),
                _ => 0,
            };
            go(if got > 0 { "Resume".to_string() } else { format!("Get \u{00b7} {}", gb(bytes)) }, self.addon.is_none().then_some(Msg::AddonGet(key)))
        };
        col = col.push(ui::beside(self.narrow(), column![bold(name), small(what)].spacing(3).width(Length::Fill).into(), Some(right)));
        if let Some((k, done, total, _)) = &self.addon {
            if *k == key {
                let pct = if *total > 0 { *done as f32 / *total as f32 } else { 0.0 };
                col = col.push(column![meter(pct), small(format!("{} of {} \u{00b7} it carries on if the connection drops", gb(*done), gb(*total)))].spacing(5));
            }
        }
        section("", vec![col.into()])
    }

    /// One of Forge's extras on one line, like a model: what it's for, how big
    /// and its button. Pressing it says more.
    pub(super) fn kit_row(&self, key: &'static str, line: &'static str, about: &'static str) -> Option<Item<'_, Msg>> {
        let a = addons::kit(key)?;
        // Small enough to be told in MB.
        let gb = |b: u64| if b < 1_000_000_000 { format!("{} MB", b.div_ceil(1_000_000)) } else { gb(b) };
        let (left, takes) = (addons::left(&self.home, &a), gb(a.takes.max(a.bytes())));
        let going = self.addon.as_ref().filter(|x| x.0 == key);
        let (ready, begun) = (going.is_none() && addons::ready(&self.home, key), going.is_none() && addons::begun(&self.home, &a));
        let gone = |ask: &str| Some(sure(&format!("Remove the {}?", a.name), ask, "Remove", Msg::AddonRemove(key)));
        let share = |done: u64, total: u64| if total > 0 { done as f32 / total as f32 } else { 0.0 };
        let mut ends = Row::new().spacing(4).align_y(Alignment::Center);
        let (size, tone) = if going.is_some() {
            ends = ends.push(icon_btn("media-playback-pause-symbolic", if self.pausing_addon() { "Pausing\u{2026}" } else { "Pause" }, false, (!self.pausing_addon()).then_some(Msg::AddonStop)));
            (String::new(), Tone::Plain)
        } else if self.addon_next.contains(&key) {
            ends = ends.push(icon_btn("window-close-symbolic", "Cancel", false, Some(Msg::AddonNotNext(key))));
            ("Next".to_string(), Tone::Accent)
        } else if ready {
            ends = ends.push(icon_btn("edit-delete-symbolic", "Remove", false, gone(&format!("It frees about {takes}. Apps you made stay. To use it again it has to be downloaded again."))));
            ("Ready".to_string(), Tone::Good)
        } else {
            let get = match a.terms {
                Some(t) if left > 0 => sure(&format!("Get the {}?", a.name), t, "Agree and get", Msg::AddonGet(key)),
                _ => Msg::AddonGet(key),
            };
            let (mark, what) = if left == 0 { ("media-playback-start-symbolic", "Make it ready") } else if begun { ("media-playback-start-symbolic", "Resume") } else { ("folder-download-symbolic", "Get") };
            ends = ends.push(icon_btn(mark, what, false, Some(get)));
            if begun {
                ends = ends.push(icon_btn("edit-delete-symbolic", "Remove", false, gone("What has been downloaded so far is deleted.")));
            }
            (if begun { String::new() } else { gb(left) }, Tone::Plain)
        };
        let mut r = Row::new().spacing(16).align_y(Alignment::Center);
        if self.narrow() {
            r = r.push(ui::one_line(body(a.name)).width(Length::Fill));
        } else {
            r = r.push(ui::one_line(body(a.name)).width(ui::px(210.0))).push(ui::one_line(small(line)).width(Length::Fill));
        }
        if !size.is_empty() {
            r = r.push(small(size).tone(tone));
        }
        let press = cosmic::widget::button::custom(r).class(ui::plain()).padding([6, 0]).width(Length::Fill).on_press(Msg::Forge(super::forge::ForgeMsg::Kit(key)));
        let mut col = column![row![press, ends].spacing(12).align_y(Alignment::Center)].width(Length::Fill).spacing(4);
        if let Some((_, done, total, _)) = going {
            let says = if a.finish.is_some() && done >= total { "Making it ready: this computer builds a first app with it. That can take some minutes, once.".to_string() } else { format!("{} of {}", gb(*done), gb(*total)) };
            col = col.push(column![meter(share(*done, *total)), small(says)].spacing(6));
        } else if begun {
            let (all, here) = (a.bytes(), a.bytes().saturating_sub(left));
            col = col.push(column![meter(share(here, all)), small(if left == 0 { "All here. It only has to be made ready.".to_string() } else { format!("{} of {}", gb(here), gb(all)) })].spacing(6));
        }
        if self.forge.kit == Some(key) {
            col = col.push(container(small(format!("{about} Takes about {takes} on the drive."))).padding(ui::sides(2.0, 0.0, 8.0, 0.0)));
        }
        Some(col.into())
    }

    /// Settings › Skills (5.132).
    fn skills_part(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(14);
        if let Some(f) = &self.skill_form {
            fn boxed<'a>(label: &str, hint: &str, v: &'a str, m: fn(String) -> Msg) -> Element<'a, Msg> {
                column![body(label), field(hint, v).on_input(m)].spacing(6).into()
            }
            let mut form = Column::new().spacing(14);
            form = form.push(bold(if f.was.is_some() { "Change the skill" } else { "A new skill" }));
            if f.shown && f.was.is_none() {
                form = form.push(body("Written down from what you just did, without passwords. Change what isn't right. What is in brackets can be something else next time."));
            } else if f.from.is_some() {
                form = form.push(body("Written down from your chat. Change anything you like."));
            }
            form = form.push(boxed("Name", "Like Plain letter", &f.name, Msg::SkillName));
            form = form.push(boxed("When to use it", "When I share a letter", &f.when, Msg::SkillWhen));
            form = form.push(column![
                body("The steps"),
                ui::lines(&f.steps).on_action(Msg::SkillSteps).placeholder("1. Say who it's from in one sentence.\n2. List what I need to do, with dates.\n3. Explain the hard words.").height(220),
            ].spacing(6));
            if let Some(e) = &f.error {
                form = form.push(body(e.clone()).tone(Tone::Warn));
            }
            form = form.push(row![fill(), btn("Cancel", Some(if f.shown && f.was.is_none() { sure("Throw these steps away?", "To get them back you'd have to show the job again.", "Throw away", Msg::SkillCancel) } else { Msg::SkillCancel })), go("Save", Some(Msg::SkillSave))].spacing(8).align_y(Alignment::Center));
            c = c.push(section("", vec![form.into()]));
            return c.into();
        }
        if let Some(s) = self.showing.as_ref().filter(|s| s.writing) {
            let words = column![bold("Writing down what you did"), small(format!("{}. The pictures stay on this computer and aren't kept.", s.words))].spacing(4);
            c = c.push(section("", vec![ui::beside(self.narrow(), words.width(Length::Fill).into(), Some(btn("Stop", Some(Msg::ShowStop)))).into()]));
        }
        if let Some(n) = &self.skill_note {
            c = c.push(body(n.clone()).tone(Tone::Accent));
        }
        let skills = sk::all(&self.home);
        let shown = discovery_core::localai_show::shown(&self.home, &self.prefs);
        let mut rows: Vec<Item<Msg>> = Vec::new();
        // The playbook's guides are many, and work by themselves: folded up.
        let (guides, own): (Vec<sk::Skill>, Vec<sk::Skill>) = skills.into_iter().partition(sk::Skill::guide);
        let line = |k: &sk::Skill| {
            let on = !self.prefs.skills_off.contains(&k.name);
            let name = k.name.clone();
            let mut ends = Vec::new();
            if shown.iter().any(|s| s.name == k.name) {
                ends.push(icon_btn("media-playback-start-symbolic", "Do it", false, Some(Msg::SkillRun(k.name.clone()))));
            }
            ends.push(self.dots(Popup::Line, &format!("skill:{}", k.name), "More"));
            ends.push(ui::flip(on, move |v| Msg::SkillOn(name.clone(), v)));
            Item::Row(self.line(sk::title(&k.name), "", Tone::Plain, ends))
        };
        if own.is_empty() {
            rows.push(self.item("No skills yet", sk_about(), None));
        }
        rows.extend(own.iter().map(line));
        c = c.push(section("", rows));
        if !guides.is_empty() {
            let off = guides.iter().filter(|k| self.prefs.skills_off.contains(&k.name)).count();
            let what = if off == 0 { guides.len().to_string() } else { format!("{} of {} on", guides.len() - off, guides.len()) };
            let mut rows: Vec<Item<Msg>> = vec![self.fold_head("playbook", "Guides for usual jobs", what).into()];
            if self.unfolded.contains("playbook") {
                if self.index.as_ref().is_some_and(|i| !i.model && !i.running) {
                    rows.push(self.item("Picks the right one more often", format!("With the search model, {} GB", discovery_core::localai_index::MODEL_GB), Some(btn("Get it", Some(Msg::IndexStart)))));
                }
                rows.extend(guides.iter().map(line));
            }
            c = c.push(section("", rows));
        }
        c = c.push(row![btn("New skill", Some(Msg::SkillNew)), self.dots(Popup::Skill, "", "Other ways to add one")].spacing(4).align_y(Alignment::Center));
        if !self.prefs.tool_on("skills") {
            c = c.push(body("Skills are switched off in Settings \u{203a} Tools, so chats don't use them.").tone(Tone::Warn));
        }
        c.into()
    }

    /// A name, a few words about it, and its buttons, on one line.
    pub(super) fn slim_row<'a>(&self, name: &str, what: String, ends: Element<'a, Msg>) -> Element<'a, Msg> {
        let words: Element<Msg> = if self.narrow() {
            column![ui::one_line(body(name.to_string())), small(what)].spacing(2).width(Length::Fill).into()
        } else {
            row![ui::one_line(body(name.to_string())).width(ui::px(230.0)), ui::one_line(small(what)).width(Length::Fill)].spacing(16).align_y(Alignment::Center).width(Length::Fill).into()
        };
        row![words, ends].spacing(12).align_y(Alignment::Center).into()
    }

    /// The three dots at the end of a row, and the menu they open.
    pub(super) fn dots(&self, p: Popup, id: &str, says: &'static str) -> Element<'_, Msg> {
        let open = self.popup == p && self.row_menu.1 == id;
        self.menu_over(open, p, icon_btn("view-more-horizontal-symbolic", says, open, Some(Msg::RowMenu(p, 0, id.to_string()))))
    }

    /// Settings › Schedules: the jobs that run at set times (5.151).
    fn schedules_part(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(14);
        let now = discovery_core::util::now_unix();
        if let Some(f) = &self.plan_form {
            let pick = |name: &str, on: bool, m: Msg| pick(name.to_string(), on, Some(m));
            fn boxed<'a>(hint: &str, v: &'a str, m: fn(String) -> Msg) -> text_input::TextInput<'a, Msg> {
                field(hint, v).on_input(m).on_submit(move |_| Msg::PlanSave)
            }
            let mut form = Column::new().spacing(14);
            form = form.push(bold(if f.id.is_empty() { "A new job" } else { "Change the job" }));
            form = form.push(column![body("Name"), boxed("Like Weekly review", &f.name, Msg::PlanName)].spacing(6));
            form = form.push(column![
                body("What to do"),
                ui::lines(&f.task).on_action(Msg::PlanTask).placeholder("For example: Go through my Today list and calendar, and write a short review of my week.").height(120),
            ].spacing(6));
            form = form.push(column![body("When"), row![pick("Every week", f.kind == Repeat::Week, Msg::PlanKind(Repeat::Week)), pick("Every other week", f.kind == Repeat::OtherWeek, Msg::PlanKind(Repeat::OtherWeek)), pick("Every month", f.kind == Repeat::Month, Msg::PlanKind(Repeat::Month)), pick("Once", f.kind == Repeat::Once, Msg::PlanKind(Repeat::Once))].spacing(6).wrap()].spacing(6));
            match f.kind {
                Repeat::Week | Repeat::OtherWeek => {
                    let mut days = Row::new().spacing(6);
                    for (d, name) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].iter().enumerate() {
                        days = days.push(pick(name, f.days.contains(&(d as u8)), Msg::PlanDay(d as u8)));
                    }
                    form = form.push(column![days.wrap(), row![ui::flush("Every day", Msg::PlanDays((0..7).collect())), ui::flush("Weekdays", Msg::PlanDays((0..5).collect()))].spacing(18)].spacing(6));
                }
                Repeat::Month => form = form.push(column![body("Day of the month (31 is the last day)"), boxed("1", &f.month_day, Msg::PlanMonthDay).width(ui::room(120.0))].spacing(6)),
                Repeat::Once => form = form.push(column![body("Date"), boxed("Like January 15 or tomorrow", &f.date, Msg::PlanDate).width(ui::room(200.0))].spacing(6)),
            }
            form = form.push(column![body("Time"), boxed("Like 5 PM", &f.time, Msg::PlanTime).width(ui::room(200.0))].spacing(6));
            // What it comes to, while it is being written.
            let come = f.when().ok().map(|w| match w.next(now) {
                Some(t) => format!("{}. Next: {}.", w.words(), jobs::moment(t, now)),
                None => "That time has already passed.".into(),
            });
            if let Some(e) = &f.error {
                form = form.push(body(e.clone()).tone(Tone::Warn));
            } else if let Some(w) = come {
                form = form.push(body(w).tone(Tone::Accent));
            }
            form = form.push(row![fill(), btn("Cancel", Some(Msg::PlanCancel)), go("Save", Some(Msg::PlanSave))].spacing(8).align_y(Alignment::Center));
            return c.push(section("", vec![form.into()])).into();
        }
        c = c.push(body("Jobs done by themselves, with Local AI open or closed. Or ask in a chat: \u{201c}every Friday at 5 PM, write my weekly review\u{201d}."));
        if let Some(n) = &self.plan_note {
            c = c.push(body(n.clone()).tone(Tone::Accent));
        }
        let list = jobs::all(&self.home);
        let at_work = extras::jobs(&self.home);
        let mut rows: Vec<Item<Msg>> = Vec::new();
        if list.is_empty() {
            rows.push(self.item("No jobs yet", "Set one below, or ask for it in a chat.", None));
        }
        for s in &list {
            let waiting = at_work.iter().find(|j| !j.done && j.schedule == s.id);
            let state = match waiting {
                Some(j) if j.started > 0 => "Working on it now".into(),
                Some(_) => "Waiting for its turn".into(),
                None => jobs::state(s, now),
            };
            // One line: when, or what it is at. Its dots say when it's next.
            let what = if waiting.is_some() { state } else { s.when.words() };
            let id = s.id.clone();
            let ends = row![
                icon_btn("media-playback-start-symbolic", "Do it now", false, waiting.is_none().then(|| Msg::PlanRun(s.id.clone()))),
                self.dots(Popup::Plan, &s.id, "More"),
                ui::flip(s.on, move |v| Msg::PlanOn(id.clone(), v))
            ]
            .spacing(4)
            .align_y(Alignment::Center);
            let mut row = column![self.slim_row(&s.title, what, ends.into())].spacing(4);
            if !s.error.is_empty() && waiting.is_none() {
                row = row.push(small(format!("Last time it didn't finish: {}", s.error)).tone(Tone::Warn));
            }
            rows.push(row.into());
        }
        c = c.push(section("", rows));
        c = c.push(btn("New job", Some(Msg::PlanNew)));
        c = c.push(body("A time missed while the computer is off is made up for when it's back on. Anything a job wants to change or send waits for your OK."));
        c.into()
    }

    /// Settings › Drop folder: files that get their job done by themselves (5.161).
    fn drop_part(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(14);
        let on = drop::is_on(&self.home);
        let dir = drop::folder(&self.home);
        let about = format!("Put a file into \u{201c}{}\u{201d} in your home folder and its job is done by itself. A notice tells you when it is ready. Your file ends up in Done, unchanged, beside what was made. Take a file out again to stop its job.", drop::FOLDER);
        let mut ends = Vec::new();
        if on && dir.is_dir() {
            ends.push(btn("Open", Some(Msg::OpenFile(dir.display().to_string()))));
        }
        ends.push(ui::flip(on, Msg::DropOn));
        let mut rows = vec![self.about("Drop folder", "", about, ends)];
        if on && !dir.is_dir() {
            rows.push(Item::Row(self.line("The folder is gone", "", Tone::Warn, vec![btn("Make it again", Some(Msg::DropOn(true)))])));
        }
        c = c.push(section("", rows));
        if let Some(n) = drop::now().filter(|_| on) {
            c = c.push(section("Now", vec![Item::Row(self.line(n.name, n.words, Tone::Plain, vec![]))]));
        }
        c = c.push(section("What it does", drop::KINDS.iter().map(|k| {
            let set = cosmic::widget::toggler(drop::kind_on(&self.home, k.id)).width(Length::Shrink);
            let end: Element<Msg> = if on { ui::flip(drop::kind_on(&self.home, k.id), move |v| Msg::DropKind(k.id, v)) } else { set.into() };
            self.about(k.name, "", k.about, vec![end])
        }).collect()));
        let list = drop::entries(&self.home);
        if !list.is_empty() {
            let mut rows: Vec<Item<Msg>> = Vec::new();
            for e in &list {
                let place = e.place.display().to_string();
                let (state, tone, go) = match e.state {
                    drop::State::Done => ("", Tone::Plain, Msg::OpenFile(place)),
                    drop::State::Waiting => ("Waiting. ", Tone::Plain, Msg::ShowFile(place)),
                    drop::State::NotDone => ("Not done. ", Tone::Warn, Msg::ShowFile(place)),
                };
                rows.push(self.goes(&e.name, format!("{state}{}", e.words), tone, e.place.exists().then_some(go)));
            }
            c = c.push(section("Lately", rows));
            c = c.push(row![fill(), quiet("Clear the list", Some(Msg::DropClear))]);
        }
        c.into()
    }

    /// Settings › Check-ins: mail, calendars and the every-three-hours check.
    fn checkins_part(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(16);
        let a = &self.account;
        c = c.push(body("Fills your Today list with what needs you, replies ready to send, and what's coming up. Nothing is sent until you press Send."));
        let mut rows = vec![switch("Check every three hours", if a.set_up() { "A notice tells you when something new needs you" } else { "Connect your mail or a calendar below first" }, self.prefs.checkins && a.set_up(), a.set_up().then_some(Msg::PrefCheckins))];
        if a.set_up() {
            let when = if self.today.checked > 0 { format!("Looked at {}", discovery_core::util::fmt_time(self.today.checked, "%-I:%M %p, %A", true)) } else { "Not looked yet".into() };
            rows.push(self.item("Mail and calendar", &when, Some(btn(if self.checking { "Checking\u{2026}" } else { "Check now" }, (!self.checking).then_some(Msg::TodayCheck)))));
        }
        c = c.push(section("", rows));
        // Mail and calendars, one line each until it's pressed.
        let mut rows: Vec<Item<Msg>> = Vec::new();
        if a.has_mail() {
            rows.push(self.item(&a.address, format!("{} \u{00b7} read-only, replies only when you press Send", td::preset(&a.preset).name), Some(btn("Remove", Some(sure(&format!("Remove {}?", a.address), "Its password is forgotten. Your mail itself isn't touched.", "Remove", Msg::MailForget))))));
        } else {
            rows.push(self.fold("mail", "Connect your mail", "Proton, Gmail, iCloud and others".into(), || {
                let f = &self.mail;
                let mut chips = Row::new().spacing(6);
                for p in td::PRESETS.iter() {
                    chips = chips.push(pick(p.name, f.preset == p.id, Some(Msg::MailPreset(p.id))));
                }
                let mut col = column![chips.wrap()].spacing(10);
                if !f.preset.is_empty() {
                    let p = td::preset(f.preset);
                    col = col.push(small(p.password_at));
                    col = col.push(ui::named("mail-address", field("Your email address", &f.address).on_input(Msg::MailAddress)));
                    col = col.push(ui::named("mail-password", secret(if f.preset == "proton" { "The password Bridge shows" } else { "App password" }, &f.password).on_input(Msg::MailPassword).on_submit(move |_| Msg::MailSave)));
                    if f.preset == "proton" {
                        col = col.push(if td::bridge_installed() {
                            row![small("Proton Mail Bridge is on this computer.").width(Length::Fill), btn("Open Bridge", Some(Msg::OpenBridge))].spacing(8).align_y(Alignment::Center).into()
                        } else {
                            ui::beside(self.narrow(), small("Proton Mail Bridge isn't on this computer yet.").into(), Some(btn("Get Proton Mail Bridge", Some(Msg::GetBridge))))
                        });
                    }
                    if f.preset == "other" || f.preset == "proton" {
                        fn one<'a>(words: &'static str, f: Element<'a, Msg>) -> cosmic::widget::Column<'a, Msg, cosmic::Theme> {
                            column![small(words), f].spacing(4).width(Length::Fill)
                        }
                        let (get, send) = (
                            one("Incoming server (IMAP)", field("imap.example.com:993", &f.imap).on_input(Msg::MailImap).into()),
                            one("Outgoing server (SMTP)", field("smtp.example.com:465", &f.smtp).on_input(Msg::MailSmtp).into()),
                        );
                        col = col.push(if self.narrow() { Element::from(column![get, send].spacing(8)) } else { row![get, send].spacing(8).into() });
                    }
                    col = col.push(field("Your name, for replies", &f.name).on_input(Msg::MailName));
                    if let Some(e) = &f.error {
                        col = col.push(body(e.clone()).tone(Tone::Warn));
                    }
                    col = col.push(row![fill(), go(if f.busy { "Checking the sign-in\u{2026}" } else { "Connect" }, (!f.busy).then_some(Msg::MailSave))]);
                }
                col.into()
            }));
        }
        for (n, u) in a.calendars.iter().enumerate() {
            let host = u.trim_start_matches("https://").split('/').next().unwrap_or("").to_string();
            rows.push(self.item(format!("Calendar {}", n + 1), format!("From {host} \u{00b7} read-only"), Some(btn("Remove", Some(sure(&format!("Remove calendar {}?", n + 1), "Its address is forgotten. The calendar itself isn't touched.", "Remove", Msg::CalRemove(n)))))));
        }
        rows.push(self.fold("calendar", if a.calendars.is_empty() { "Add a calendar" } else { "Add another calendar" }, "By its private address".into(), || {
            let help = td::preset(if a.preset.is_empty() { if self.mail.preset.is_empty() { "gmail" } else { self.mail.preset } } else { &a.preset }).calendar_at;
            let mut add = column![
                small(format!("{help} The address is kept on this computer only.")),
                row![ui::named("cal-url", field("https://\u{2026}.ics", &self.mail.cal).on_input(Msg::CalText).on_submit(move |_| Msg::CalAdd)), btn("Add", Some(Msg::CalAdd))].spacing(8).align_y(Alignment::Center),
            ].spacing(8);
            if let Some(e) = &self.mail.cal_error {
                add = add.push(body(e.clone()).tone(Tone::Warn));
            }
            add.into()
        }));
        c = c.push(section("", rows));
        c = c.push(body("Your sign-in and mail stay on this computer; an online model never sees them."));
        c.into()
    }

    fn phone_part(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(16);
        let p = &self.phone;
        const ABOUT: &str = "Message Local AI from your phone, wherever you are, and this computer answers. It uses SimpleX Chat, a free app without accounts or phone numbers.";
        const MORE: &str = "This computer has to be on and online to answer. Otherwise messages wait, up to three weeks (photos and files two days). From your phone it never uses your apps, runs commands or asks an online model. Results of your schedules go to your phone too.";
        let ready = addons::ready(&self.home, "phone");
        if !ready || !self.prefs.phone {
            c = c.push(body(ABOUT));
            c = c.push(self.addon_card("phone", "SimpleX for this computer", "Sends and receives the messages. Kept in your home folder.", addons::phone().bytes()));
        }
        if ready {
            let what = if self.prefs.offline {
                "Offline only is on"
            } else if !self.prefs.phone {
                "Off"
            } else if p.running {
                "On"
            } else {
                "Starting\u{2026}"
            };
            let mut about = format!("{ABOUT} It does so while this window is closed as well. {MORE}");
            if self.prefs.offline {
                about = format!("Offline only is on in Privacy and data, so nothing is sent or received. {about}");
            }
            let set: Element<Msg> = if self.prefs.offline { cosmic::widget::toggler(false).width(Length::Shrink).into() } else { ui::flip(self.prefs.phone, Msg::PrefPhone) };
            c = c.push(section("", vec![self.about("Answer messages from my phone", what, about, vec![set])]));
        }
        for e in [&p.error.clone().unwrap_or_default(), &p.state.error] {
            if ready && self.prefs.phone && !e.is_empty() {
                c = c.push(body(e.clone()).tone(Tone::Warn));
            }
        }
        if ready && self.prefs.phone && !self.prefs.offline {
            let mut rows: Vec<Item<Msg>> = Vec::new();
            for f in &p.state.phones {
                rows.push(Item::Row(self.line(&f.name, "", Tone::Plain, vec![self.dots(Popup::Line, &format!("phone:{}", f.id), "More")])));
            }
            if let Some((_, code)) = &p.code {
                let step = |n: &str, t: &str| row![bold(n).tone(Tone::Accent), body(t).width(Length::Fill)].spacing(10);
                let steps = column![
                    step("1", "On your phone, get SimpleX Chat from F-Droid, Google Play, the App Store or simplex.chat, and choose a name in it."),
                    step("2", "Tap the pencil (new chat), then choose to scan a link."),
                    step("3", "Scan this code. Local AI says hello a moment later."),
                    small("The code works once, for 15 minutes, and only the phone that scans it can write to Local AI."),
                    row![btn("Copy as a link", Some(Msg::PhoneCopy)), quiet("Cancel", Some(Msg::PhoneUnlink))].spacing(6).align_y(Alignment::Center),
                ].spacing(10);
                let code = cosmic::iced::widget::svg(code.clone()).width(220).height(220);
                rows.push(Item::Row(if self.narrow() { column![code, steps].spacing(16).into() } else { row![code, steps].spacing(20).align_y(Alignment::Center).into() }));
            } else {
                let ask = (p.asked == 0).then_some(Msg::PhoneLink);
                let words = if p.asked > 0 { "Making a code\u{2026}" } else { "" };
                rows.push(if p.state.phones.is_empty() {
                    self.item("Link your phone", "Shows a code to scan with SimpleX Chat", Some(go(if p.asked > 0 { words } else { "Show a code" }, ask)))
                } else {
                    Item::Row(self.line("Link another phone", words, Tone::Plain, vec![icon_btn("list-add-symbolic", "Show a code", false, ask)]))
                });
            }
            let own = !p.state.servers.is_empty();
            let named = |kind: &str| {
                let l: Vec<&str> = p.state.servers.iter().filter(|s| s.starts_with(kind)).filter_map(|s| s.split_once('@')).map(|s| s.1).collect();
                l.join(", ")
            };
            let servers = self.fold("servers", "Servers", if own { "Your own".into() } else { "SimpleX's".into() }, || {
                let mut col = Column::new().spacing(8);
                if own {
                    let files = named("xftp://");
                    let what = format!("{} for messages{}", named("smp://"), if files.is_empty() { String::new() } else { format!(", {files} for files") });
                    col = col.push(ui::beside(self.narrow(), label("Your own servers", what), Some(btn("Use SimpleX's", Some(Msg::PhoneServersUsual)))));
                } else {
                    col = col.push(small("The servers in between can't read your messages. To use your own, add smp:// for messages and xftp:// for files, and set the same ones on your phone."));
                    col = col.push(row![ui::named("phone-servers", field("smp://\u{2026}@my.server", &p.servers).on_input(Msg::PhoneServers).on_submit(move |_| Msg::PhoneServersSave)), btn("Save", Some(Msg::PhoneServersSave))].spacing(8).align_y(Alignment::Center));
                }
                col.into()
            });
            rows.push(servers);
            c = c.push(section("", rows));
            if own && !p.state.servers.iter().any(|s| s.starts_with("xftp://")) {
                c = c.push(body("Photos and files still go through SimpleX's servers until you add an xftp:// one.").tone(Tone::Warn));
            }
        }
        c.into()
    }
}

/// What a skill is, where there is none yet and in the menu beside New skill.
pub(super) fn sk_about() -> &'static str {
    "Your own way of doing a job, like your weekly review. Local AI follows it when you ask for that job. Or say \u{201c}save this as a skill\u{201d} in a chat."
}
