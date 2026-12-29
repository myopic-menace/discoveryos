//! Local AI's icon in COSMIC's panel (`local-ai --panel`, 5.158): a box for a
//! job or a question, what is going on, Stop, the OK card of a job on the
//! screen, and the answer. It does nothing itself: it leaves orders for the
//! Local AI that runs, or starts one without a window for them
//! (discovery_core::localai_panel).

use crate::window as desk;
use crate::ui::{self, bold, body, danger, field, go, icon_btn, quiet, round, small, Tone, Toned};
use cosmic::iced::event::wayland::{self, PopupEvent};
use cosmic::iced::event::PlatformSpecific;
use cosmic::iced::platform_specific::shell::commands::popup::{destroy_popup, get_popup};
use cosmic::iced::widget::{column, row, scrollable};
use cosmic::iced::{self, mouse, window, Alignment, Length, Subscription};
use cosmic::widget::{container, icon, text_input, Id};
use cosmic::{theme, Core, Element};
use discovery_core::localai_panel::{self as link, Now, Order};

const ASK: &str = "panel-ask";

#[derive(Debug, Clone)]
enum Msg {
    /// Local AI said something new.
    Now(Now),
    /// The icon was pressed.
    Press,
    Closed(window::Id),
    Typed(String),
    Send,
    Order(Order),
    /// The keyboard came to the popup or went; the pointer did; and whether
    /// both have been gone for a moment.
    Keyboard(window::Id, bool),
    Pointer(window::Id, bool),
    Left(window::Id),
    /// Put the answer away and begin a new chat.
    New,
    Open,
}

struct Panel {
    core: Core,
    popup: Option<window::Id>,
    keyboard: bool,
    inside: bool,
    now: Now,
    typed: String,
    /// Sent, and Local AI hasn't said anything about it yet.
    sent: bool,
    /// The chat whose answer was put away.
    done_with: String,
    trouble: Option<String>,
}

impl Panel {
    fn new(core: Core) -> Panel {
        Panel { core, popup: None, keyboard: false, inside: false, now: Now::default(), typed: String::new(), sent: false, done_with: String::new(), trouble: None }
    }

    /// Leave an order and see that a Local AI is there to read it: one that
    /// runs already lets the new one end at once.
    fn order(&mut self, o: Order) {
        self.trouble = link::order(&o).err().map(|e| e.to_string());
        if self.trouble.is_none() && !cfg!(test) {
            let me = std::env::current_exe().unwrap_or_else(|_| "local-ai".into());
            match std::process::Command::new(me).arg("--order").env_remove("ICED_BACKEND").spawn() {
                // Waited for, so it doesn't linger after it closes.
                Ok(mut c) => drop(std::thread::spawn(move || c.wait())),
                Err(_) => self.trouble = Some("Local AI couldn't be started.".into()),
            }
        }
    }

    fn close(&mut self) -> cosmic::app::Task<Msg> {
        if self.popup.is_some() && self.keyboard {
            desk::back_to_last();
        }
        self.popup.take().map(destroy_popup).unwrap_or_else(iced::Task::none)
    }

    /// Clicked elsewhere: it closes, like the panel's other popups. Not at
    /// once: where the keyboard follows the pointer it is gone for a moment
    /// on the way from the icon to the popup.
    fn maybe_left(&self, id: window::Id) -> cosmic::app::Task<Msg> {
        if self.keyboard || self.inside {
            return iced::Task::none();
        }
        let (tx, rx) = iced::futures::channel::oneshot::channel::<()>();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let _ = tx.send(());
        });
        iced::Task::perform(rx, move |_| cosmic::Action::App(Msg::Left(id)))
    }

    /// The answer or the card shown is one the person hasn't put away.
    fn showing(&self) -> bool {
        self.now.card.is_some() || !self.now.answer.is_empty() && self.now.chat != self.done_with
    }

    /// Is there a box to type in?
    fn has_box(&self) -> bool {
        !self.now.working && self.now.card.is_none()
    }

    fn page(&self) -> Element<'_, Msg> {
        let n = &self.now;
        let mut top = row![bold("Local AI").width(Length::Fill)].spacing(4).align_y(Alignment::Center);
        if self.showing() && !n.working && n.card.is_none() {
            top = top.push(icon_btn("list-add-symbolic", "New chat", false, Some(Msg::New)));
        }
        top = top.push(icon_btn("window-maximize-symbolic", "Open the window", false, Some(Msg::Open)));
        let mut col = column![top].spacing(12).width(Length::Fill);
        let asked = |t: &str| small(t.lines().next().unwrap_or_default().to_string()).tone(Tone::Plain);
        if n.working {
            if !n.asked.is_empty() {
                col = col.push(asked(&n.asked));
            }
            col = col.push(ui::inset(body(if n.doing.is_empty() { "Getting ready\u{2026}".to_string() } else { n.doing.clone() })));
            if n.screen {
                col = col.push(small("Super + Escape stops it too. Taking the mouse yourself pauses it."));
            }
            return col.push(ui::ending(vec![danger("Stop", Some(Msg::Order(Order::Stop)))])).into();
        }
        if let Some(c) = &n.card {
            col = col.push(small(if c.paused { "Paused, because you took the mouse or called its window up:" } else { "It needs your OK for this:" }));
            col = col.push(ui::inset(body(c.words.clone())));
            let say = |yes| Msg::Order(Order::Go { chat: n.chat.clone(), yes });
            col = col.push(ui::ending(vec![quiet("Stop", Some(say(false))), go("Go ahead", Some(say(true)))]));
            return col.into();
        }
        if self.showing() {
            col = col.push(asked(&n.asked));
            col = col.push(container(scrollable(container(body(n.answer.clone())).padding([0, 12, 0, 0]).width(Length::Fill))).max_height(280.0));
        }
        if let Some(w) = self.trouble.as_deref().or(Some(n.note.as_str()).filter(|w| !w.is_empty())) {
            col = col.push(small(w.to_string()).tone(Tone::Warn));
        }
        let hint = if self.showing() { "Go on\u{2026}" } else { "Ask, or give it a job\u{2026}" };
        let send = (!self.typed.trim().is_empty() && !self.sent).then_some(Msg::Send);
        // It is all there is to type in: it has the keyboard from the start.
        let ask = field(hint, &self.typed).always_active().on_input(Msg::Typed).on_submit(|_| Msg::Send);
        col.push(row![ui::named(ASK, ask), round("go-up-symbolic", "Send", send)].spacing(8).align_y(Alignment::Center)).into()
    }
}

impl cosmic::Application for Panel {
    type Executor = cosmic::SingleThreadExecutor;
    type Flags = ();
    type Message = Msg;
    const APP_ID: &'static str = link::ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, _: ()) -> (Self, cosmic::app::Task<Msg>) {
        desk::follow(|_| {});
        (Panel::new(core), iced::Task::none())
    }

    fn on_close_requested(&self, id: window::Id) -> Option<Msg> {
        Some(Msg::Closed(id))
    }

    fn on_escape(&mut self) -> cosmic::app::Task<Msg> {
        self.close()
    }

    fn subscription(&self) -> Subscription<Msg> {
        let told = Subscription::run(|| {
            let (tx, rx) = iced::futures::channel::mpsc::unbounded();
            std::thread::spawn(move || {
                let mut last = None;
                while !tx.is_closed() {
                    let now = link::now();
                    if last.as_ref() != Some(&now) {
                        last = Some(now.clone());
                        let _ = tx.unbounded_send(Msg::Now(now));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(400));
                }
            });
            rx
        });
        let here = iced::event::listen_with(|e, _, id| match e {
            iced::Event::PlatformSpecific(PlatformSpecific::Wayland(wayland::Event::Popup(PopupEvent::Focused, _, id))) => Some(Msg::Keyboard(id, true)),
            iced::Event::PlatformSpecific(PlatformSpecific::Wayland(wayland::Event::Popup(PopupEvent::Unfocused, _, id))) => Some(Msg::Keyboard(id, false)),
            iced::Event::Mouse(mouse::Event::CursorEntered) => Some(Msg::Pointer(id, true)),
            iced::Event::Mouse(mouse::Event::CursorLeft) => Some(Msg::Pointer(id, false)),
            _ => None,
        });
        Subscription::batch([told, here])
    }

    fn update(&mut self, msg: Msg) -> cosmic::app::Task<Msg> {
        match msg {
            Msg::Now(n) => {
                self.sent = false;
                // Out of the picture before the first look at the screen.
                let begins = n.screen && !self.now.screen;
                let had_box = self.has_box();
                self.now = n;
                if begins {
                    return self.close();
                }
                if self.popup.is_some() && !had_box && self.has_box() {
                    // The box comes back: words typed next go in it.
                    return text_input::focus(Id::new(ASK));
                }
            }
            Msg::Press => {
                if self.popup.is_some() {
                    return self.close();
                }
                let Some(main) = self.core.main_window_id() else { return iced::Task::none() };
                let id = window::Id::unique();
                self.popup = Some(id);
                self.trouble = None;
                self.sent = false;
                let mut settings = self.core.applet.get_popup_settings(main, id, None, None, None);
                // With a grab COSMIC takes the keyboard from the panel, and the
                // box could be typed in only after a click. Without one it
                // closes by itself (Msg::Keyboard).
                settings.grab = false;
                (self.keyboard, self.inside) = (true, false);
                return iced::Task::batch([get_popup(settings), text_input::focus(Id::new(ASK))]);
            }
            Msg::Closed(id) => {
                if self.popup == Some(id) {
                    self.popup = None;
                }
            }
            Msg::Keyboard(id, here) if self.popup == Some(id) => {
                self.keyboard = here;
                return self.maybe_left(id);
            }
            Msg::Pointer(id, here) if self.popup == Some(id) => {
                self.inside = here;
                return self.maybe_left(id);
            }
            Msg::Keyboard(..) | Msg::Pointer(..) => {}
            Msg::Left(id) => {
                if self.popup == Some(id) && !self.keyboard && !self.inside {
                    return self.close();
                }
            }
            Msg::Typed(t) => self.typed = t,
            Msg::Send => {
                let text = self.typed.trim().to_string();
                if text.is_empty() || self.sent || self.now.working {
                    return iced::Task::none();
                }
                let chat = if self.showing() { self.now.chat.clone() } else { String::new() };
                self.done_with.clear();
                self.order(Order::Ask { chat, text });
                if self.trouble.is_none() {
                    self.typed.clear();
                    self.sent = true;
                }
            }
            Msg::Order(o) => {
                // Going ahead: the popup would be in the way.
                let away = matches!(o, Order::Go { yes: true, .. });
                self.order(o);
                if away && self.trouble.is_none() {
                    return self.close();
                }
            }
            Msg::New => {
                self.done_with = self.now.chat.clone();
                return text_input::focus(Id::new(ASK));
            }
            Msg::Open => {
                let chat = if self.now.chat == self.done_with { String::new() } else { self.now.chat.clone() };
                self.order(Order::Open { chat });
                return self.close();
            }
        }
        iced::Task::none()
    }

    fn view(&self) -> Element<'_, Msg> {
        let (drawing, what): (&'static [u8], _) = if self.now.working {
            (include_bytes!("../icons/working.svg"), "Local AI is working")
        } else if self.now.card.is_some() {
            (include_bytes!("../icons/asks.svg"), "Local AI needs your OK")
        } else {
            (include_bytes!("../icons/idle.svg"), "Local AI")
        };
        self.core.applet.icon_button_from_handle(icon::from_svg_bytes(drawing).symbolic(true)).name(what).on_press(Msg::Press).into()
    }

    fn view_window(&self, _: window::Id) -> Element<'_, Msg> {
        self.core.applet.popup_container(container(self.page()).padding(16).class(solid())).into()
    }

    fn style(&self) -> Option<iced::theme::Style> {
        Some(cosmic::applet::style())
    }
}

/// The panel's popups let the desktop shine through, which is no good behind
/// an answer to read (white words over a white page).
fn solid() -> theme::Container<'static> {
    theme::Container::custom(|t| {
        let c = t.cosmic();
        let b = c.background(false);
        container::Style { background: Some(iced::Color::from(b.base).into()), text_color: Some(b.on.into()), icon_color: Some(b.on.into()), border: iced::border::rounded(c.corner_radii.radius_m), ..Default::default() }
    })
}

pub fn run() -> iced::Result {
    // An icon needs no graphics card: drawn by the processor it takes a
    // fraction of the memory.
    if std::env::var_os("ICED_BACKEND").is_none() {
        // SAFETY: nothing else runs yet.
        unsafe { std::env::set_var("ICED_BACKEND", "tiny-skia") };
    }
    cosmic::applet::run::<Panel>(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmic::Application;

    #[test]
    fn the_icon_leaves_the_right_orders() {
        let mut p = Panel::new(Core::default());
        assert!(!p.showing());
        // An answer: more words go on in its chat, until it is put away.
        let _ = p.update(Msg::Now(Now { chat: "a".into(), asked: "Hi".into(), answer: "Hello".into(), ..Default::default() }));
        assert!(p.showing());
        let _ = p.update(Msg::New);
        assert!(!p.showing());
        // A card shows whatever was put away.
        p.now.card = Some(link::Card { words: "Click Delete".into(), paused: false });
        assert!(p.showing());
        // The popup goes before the first look at the screen, and only then.
        p.popup = Some(window::Id::unique());
        let _ = p.update(Msg::Now(Now { working: true, ..Default::default() }));
        assert!(p.popup.is_some());
        let _ = p.update(Msg::Now(Now { working: true, screen: true, ..Default::default() }));
        assert!(p.popup.is_none());
        p.popup = Some(window::Id::unique());
        let _ = p.update(Msg::Now(Now { working: true, screen: true, doing: "Click OK".into(), ..Default::default() }));
        assert!(p.popup.is_some());
    }

    #[test]
    #[ignore = "pictures"]
    fn draw_bar_idea() {
        use cosmic::iced::Size;
        use crate::ui::symbol;
        use cosmic::iced::widget::column;
        let out = std::path::PathBuf::from(std::env::var("DRAW").unwrap());
        std::fs::create_dir_all(&out).unwrap();
        let step = "Click Displays in COSMIC Settings";
        for light in [false, true] {
            let tag = if light { "light" } else { "dark" };
            crate::looks::theme_now(Panel::new(Core::default()), light);
            // Today: the popup behind the panel icon.
            let mut p = Panel::new(Core::default());
            p.now = Now { working: true, screen: true, asked: "Make the text on my screen bigger".into(), doing: step.into(), ..Default::default() };
            let el: Element<'_, Msg> = container(container(p.page()).padding(16).class(solid())).padding(2).into();
            crate::looks::draw_el(el, Size::new(364.0, 230.0), 2.0, light, &out.join(format!("popup-{tag}.png")));
            // Today: COSMIC's own notice, which has no buttons.
            let n = column![
                row![symbol("dialog-information-symbolic", 16, Tone::Plain), small("Local AI").width(Length::Fill), small("now")].spacing(8).align_y(Alignment::Center),
                bold("Local AI is using your computer"),
                body(format!("{step}. Click here or press Super + Escape to stop.")),
            ].spacing(6).width(Length::Fill);
            let el: Element<'_, Msg> = container(container(n).padding(16).class(solid())).padding(2).into();
            crate::looks::draw_el(el, Size::new(384.0, 140.0), 2.0, light, &out.join(format!("notice-{tag}.png")));
            // The idea: a strip that stays on top.
            let dot = ui::dot(10.0, |t| Tone::Accent.color(t).unwrap_or_default());
            let words = column![small("Step 3 \u{00b7} Make the text on my screen bigger"), bold(step)].spacing(2).width(Length::Fill);
            let stop = cosmic::widget::button::destructive("Stop").leading_icon(icon::from_name("media-playback-stop-symbolic").size(16)).padding([10, 22]).on_press(Msg::Order(Order::Stop));
            let bar = row![dot, words, quiet("Pause", Some(Msg::Open)), stop].spacing(14).align_y(Alignment::Center);
            let el: Element<'_, Msg> = container(container(bar).padding([10, 12, 10, 20]).class(solid())).padding(2).into();
            crate::looks::draw_el(el, Size::new(600.0, 68.0), 2.0, light, &out.join(format!("bar-{tag}.png")));
        }
    }
}
