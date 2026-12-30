//! Lesson mode (5.161): the card a lesson is taken on, under the chat. What
//! is in a lesson, and whether an answer is right, is in
//! `discovery_core::localai_lesson`.
use super::*;
use cosmic::iced::widget::{column, row};
use discovery_core::localai_lesson::{Kind, Learn, Lesson, Step};

/// The box a missing word is typed in.
pub(super) const GAP: &str = "lesson-gap";

/// What can be pressed on the card.
#[derive(Debug, Clone)]
pub enum Do {
    /// The next thing asked is a subject to learn about (the + menu).
    Mode,
    Open(usize),
    /// Back to the list of lessons.
    List,
    /// On to the next step.
    On,
    Pick(usize),
    Type(String),
    Check,
    Place(usize),
    /// Take back what was put in order.
    Over,
    /// "My answer was right."
    Count,
    /// Show or hide the sentence it comes from.
    Where,
}

impl App {
    /// Is a lesson being made right now, rather than a question answered?
    pub(super) fn making_lesson(&self) -> bool {
        self.busy.is_some() && self.chat.msgs.iter().rev().find(|m| m.user).is_some_and(|m| !m.learn.is_no())
    }

    pub(super) fn take_lesson(&mut self, l: Box<Lesson>) {
        self.chat.lesson = Some(l);
        self.fresh_step();
    }

    /// The step that shows changed.
    pub(super) fn fresh_step(&mut self) {
        self.lesson_typed.clear();
        (self.lesson_where, self.lesson_list) = (false, false);
    }

    /// What a question asks for besides an answer, as it is sent.
    pub(super) fn learn_of(&mut self, q: &str, files: bool) -> Learn {
        let plain = !files && self.voice.is_none() && !self.tray;
        let on = std::mem::take(&mut self.chat.learning);
        if !plain || q.is_empty() {
            Learn::No
        } else if on {
            Learn::Topic
        } else if !self.chat.research && discovery_core::localai_lesson::wants(q).is_some() {
            Learn::Maybe
        } else {
            Learn::No
        }
    }

    pub(super) fn lesson(&mut self, d: Do) -> Task<Msg> {
        if let Do::Mode = d {
            self.chat.learning = !self.chat.learning;
            if self.chat.learning {
                self.chat.research = false;
            }
            return keyboard_in(ASK);
        }
        if self.making_lesson() {
            return Task::none();
        }
        if let Do::Open(i) = d {
            return self.open_lesson(i);
        }
        let Some(l) = self.chat.lesson.as_mut() else { return Task::none() };
        let mut keep = false;
        let (on, typing) = (matches!(d, Do::On), matches!(d, Do::Type(_)));
        match d {
            Do::Type(t) => self.lesson_typed = t,
            Do::Where => self.lesson_where = !self.lesson_where,
            Do::List => self.lesson_list = true,
            Do::Pick(o) => {
                if let Some(words) = l.step().filter(|s| s.kind == Kind::Choice).and_then(|s| s.options.get(o)).cloned() {
                    l.answer(&words);
                    keep = true;
                }
            }
            Do::Check => {
                if l.step().is_some_and(|s| s.kind == Kind::Fill) && !self.lesson_typed.trim().is_empty() {
                    let typed = std::mem::take(&mut self.lesson_typed);
                    l.answer(&typed);
                    keep = true;
                }
            }
            Do::Place(o) => {
                l.place(o);
                keep = l.given.is_some();
            }
            Do::Over => if l.given.is_none() { l.placed.clear() },
            Do::Count => {
                l.count_it();
                keep = true;
            }
            Do::On => {
                l.go_on();
                keep = l.finished();
                self.fresh_step();
            }
            Do::Mode | Do::Open(_) => {}
        }
        if keep && self.busy.is_none() {
            self.save();
        }
        let gap = on && self.chat.lesson.as_ref().and_then(|l| l.step()).is_some_and(|s| s.kind == Kind::Fill);
        self.follow_reply = true;
        Task::batch([if typing { Task::none() } else { to("chat", 1.0) }, if gap { keyboard_in(GAP) } else { Task::none() }])
    }

    fn open_lesson(&mut self, i: usize) -> Task<Msg> {
        let Some(l) = self.chat.lesson.as_mut() else { return Task::none() };
        if l.open == Some(i) && !l.steps.is_empty() {
            // Made already: carry on, or once more from the start.
            if l.finished() {
                l.again();
            }
            self.fresh_step();
            return to("chat", 1.0);
        }
        let Some(title) = l.stops.get(i).map(|s| s.title.clone()) else { return Task::none() };
        if self.busy.is_some() || !self.can_ask() {
            return Task::none();
        }
        self.fresh_step();
        self.chat.msgs.push(Turn { learn: Learn::Open(i), ..Turn::ask(format!("Lesson {}: {title}", i + 1)) });
        let t = self.ask(false);
        Task::batch([t, to("chat", 1.0)])
    }

    // ------------------------------------------------------------ the card

    pub(super) fn lesson_card(&self) -> Option<Element<'_, Msg>> {
        let l = self.chat.lesson.as_deref().filter(|_| !self.making_lesson())?;
        let inside = if self.lesson_list || l.open.is_none() || l.steps.is_empty() { self.lesson_stops(l) } else if let Some(s) = l.step() { self.lesson_step(l, s) } else { self.lesson_end(l) };
        Some(card(inside).max_width(680).into())
    }

    fn lesson_stops<'a>(&'a self, l: &'a Lesson) -> Element<'a, Msg> {
        let next = l.next();
        let mut c = Column::new().spacing(4).push(container(bold(l.topic.clone())).padding(ui::sides(0.0, 0.0, 4.0, 0.0)));
        for (i, s) in l.stops.iter().enumerate() {
            let mark: Element<Msg> = if s.done { symbol("object-select-symbolic", 16, Tone::Good) } else { small((i + 1).to_string()).into() };
            let inside = row![container(mark).center_x(px(20.0)), column![bold(s.title.clone()), small(s.question.clone())].spacing(2).width(Length::Fill), symbol("go-next-symbolic", 16, if next == Some(i) { Tone::Accent } else { Tone::Plain })].spacing(12).align_y(Alignment::Center);
            c = c.push(cosmic::widget::button::custom(inside).class(theme::Button::ListItem([12.0; 4])).padding([10, 12]).width(Length::Fill).on_press_maybe(self.busy.is_none().then_some(Msg::Lesson(Do::Open(i)))));
        }
        c.into()
    }

    /// Where in the lessons this is, and the way back to them.
    fn lesson_top<'a>(&'a self, l: &'a Lesson) -> Element<'a, Msg> {
        let title = l.stop().map(|s| s.title.clone()).unwrap_or_default();
        let mut r = row![small(title).width(Length::Fill)].spacing(8).align_y(Alignment::Center);
        if l.stops.len() > 1 {
            r = r.push(quiet("All lessons", Some(Msg::Lesson(Do::List))));
        }
        column![r, meter(l.part())].spacing(6).into()
    }

    fn lesson_step<'a>(&'a self, l: &'a Lesson, s: &'a Step) -> Element<'a, Msg> {
        let read = |t: String| ui::reading(t).width(Length::Fill);
        let mut c = Column::new().spacing(14).push(self.lesson_top(l));
        let again = l.missed.contains(&l.turns[l.at]) && l.turns[..l.at].contains(&l.turns[l.at]);
        if again {
            c = c.push(small("Once more, from earlier"));
        }
        c = c.push(if s.kind == Kind::Say { read(s.text.clone()) } else { read(s.text.clone()).font(cosmic::font::semibold()) });
        match s.kind {
            Kind::Say => {}
            Kind::Choice => {
                let mut list = Column::new().spacing(8);
                for (n, o) in s.options.iter().enumerate() {
                    let mark = l.given.as_ref().and_then(|g| if *o == s.answer { Some(("object-select-symbolic", Tone::Good)) } else { (*o == g.words).then_some(("window-close-symbolic", Tone::Bad)) });
                    list = list.push(choice(o, mark, l.given.is_none().then_some(Msg::Lesson(Do::Pick(n)))));
                }
                c = c.push(list);
            }
            Kind::Fill => {
                if l.given.is_none() {
                    let ready = !self.lesson_typed.trim().is_empty();
                    let f = field("The missing word", &self.lesson_typed).on_input(|t| Msg::Lesson(Do::Type(t))).on_submit(|_| Msg::Lesson(Do::Check));
                    c = c.push(row![container(ui::named(GAP, f)).max_width(300), go("Check", ready.then_some(Msg::Lesson(Do::Check)))].spacing(8).align_y(Alignment::Center));
                }
            }
            Kind::Order => {
                let mut list = Column::new().spacing(8);
                if l.given.is_some() {
                    for (n, o) in s.options.iter().enumerate() {
                        list = list.push(body(format!("{}. {o}", n + 1)).width(Length::Fill));
                    }
                } else {
                    list = list.push(small("Press them in order"));
                    for o in l.shown() {
                        let at = l.placed.iter().position(|p| *p == o);
                        let words = at.map(|n| format!("{}. {}", n + 1, s.options[o])).unwrap_or_else(|| s.options[o].clone());
                        list = list.push(choice(&words, None, at.is_none().then_some(Msg::Lesson(Do::Place(o)))));
                    }
                }
                c = c.push(list);
            }
        }
        if let Some(g) = &l.given {
            let words = match (g.right, s.kind) {
                (true, _) => "That's right.".to_string(),
                (false, Kind::Fill) => format!("Not quite. It's \u{201c}{}\u{201d}.", s.answer),
                (false, Kind::Order) => "Not quite. That's the right order, above.".into(),
                (false, _) => "Not quite.".into(),
            };
            let mut said = Column::new().spacing(6).push(row![symbol(if g.right { "object-select-symbolic" } else { "window-close-symbolic" }, 16, if g.right { Tone::Good } else { Tone::Bad }), bold(words).width(Length::Fill)].spacing(8).align_y(Alignment::Center));
            if !g.right && s.kind == Kind::Fill {
                said = said.push(small(format!("You wrote \u{201c}{}\u{201d}.", g.words)).width(Length::Fill));
                said = said.push(quiet("Mine was right too", Some(Msg::Lesson(Do::Count))));
            }
            if !s.why.is_empty() {
                said = said.push(body(s.why.clone()).width(Length::Fill));
            }
            c = c.push(said);
        }
        let done = s.kind == Kind::Say || l.given.is_some();
        // Where it comes from would give the answer away before.
        if done && self.lesson_where {
            let stop = l.stop();
            let page = stop.map(|p| format!("{}, {}", p.page, p.book)).unwrap_or_default();
            let open = stop.map(|p| Msg::Link(discovery_core::library::page_url(&p.link)));
            c = c.push(ui::inset(column![body(format!("\u{201c}{}\u{201d}", s.quote)).width(Length::Fill), row![small(page).width(Length::Fill), quiet("Open page", open)].spacing(8).align_y(Alignment::Center)].spacing(6)));
        }
        let mut acts: Vec<Element<Msg>> = Vec::new();
        if done {
            acts.push(quiet(if self.lesson_where { "Hide source" } else { "Show source" }, Some(Msg::Lesson(Do::Where))));
        }
        if s.kind == Kind::Order && l.given.is_none() && !l.placed.is_empty() {
            acts.push(quiet("Start over", Some(Msg::Lesson(Do::Over))));
        }
        if done {
            acts.push(go("Continue", Some(Msg::Lesson(Do::On))));
        }
        if !acts.is_empty() {
            c = c.push(ui::ending(acts));
        }
        c.into()
    }

    fn lesson_end<'a>(&'a self, l: &'a Lesson) -> Element<'a, Msg> {
        let (right, all) = l.score();
        let mut c = Column::new().spacing(10);
        c = c.push(row![symbol("object-select-symbolic", 16, Tone::Good), bold(format!("Done: {}", l.stop().map(|s| s.title.as_str()).unwrap_or_default())).width(Length::Fill)].spacing(8).align_y(Alignment::Center));
        c = c.push(small(if right == all { format!("All {all} right the first time.") } else { format!("{right} of {all} right the first time.") }));
        let mut acts: Vec<Element<Msg>> = vec![quiet("Take it again", l.open.map(|i| Msg::Lesson(Do::Open(i))))];
        if l.stops.len() > 1 {
            acts.push(quiet("All lessons", Some(Msg::Lesson(Do::List))));
        }
        match l.next() {
            Some(i) => {
                c = c.push(body(format!("Next: {}", l.stops[i].title)).width(Length::Fill));
                acts.push(go("Next lesson", self.busy.is_none().then_some(Msg::Lesson(Do::Open(i)))));
            }
            None if l.stops.len() > 1 => c = c.push(body(format!("That was the last one on {}.", l.topic)).width(Length::Fill)),
            None => {}
        }
        c.push(ui::ending(acts)).into()
    }
}

/// One answer to press, as wide as the card.
fn choice<'a>(words: &str, mark: Option<(&'static str, Tone)>, m: Option<Msg>) -> Element<'a, Msg> {
    let mut r = row![body(words.to_string()).width(Length::Fill)].spacing(12).align_y(Alignment::Center);
    if let Some((s, t)) = mark {
        r = r.push(symbol(s, 16, t));
    }
    // Answered: it stays as it is, and can't be pressed.
    match m {
        Some(m) => cosmic::widget::button::custom(r).class(theme::Button::Standard).padding([10, 16]).width(Length::Fill).on_press(m).into(),
        None => ui::inset(r),
    }
}
