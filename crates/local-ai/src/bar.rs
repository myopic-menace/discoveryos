//! The bar at the top of the screen while Local AI uses the computer
//! (`local-ai --bar`, 5.159): the step it is at, Pause and Stop. Everett
//! picked it from pictures on Dec 29 2026. It replaces the notice.
//!
//! Local AI's hands start it (discovery_core::localai_computer, `Bar`), tell
//! it what to show a line at a time, and take it off the screen for each look
//! at it. It answers "shown" and "hidden", and ends when they are gone.

use crate::ui::{self, bold, quiet, small, Tone};
use cosmic::iced::platform_specific::runtime::wayland::layer_surface::{IcedMargin, SctkLayerSurfaceSettings};
use cosmic::iced::platform_specific::shell::commands::layer_surface::{destroy_layer_surface, get_layer_surface, Anchor, KeyboardInteractivity, Layer};
use cosmic::iced::widget::{column, row};
use cosmic::iced::{self, window, Alignment, Length, Subscription};
use cosmic::widget::{container, icon};
use cosmic::{Core, Element};
use discovery_core::localai_computer::{self as pc, BarLine};

#[derive(Debug, Clone)]
enum Msg {
    Line(BarLine),
    /// It has been off, or on, the screen for a moment.
    Say(&'static str),
    Pause,
    Stop,
    /// While it watches: say this to Local AI, and show that it was pressed.
    Tell(&'static str, &'static str),
}

struct Bar {
    core: Core,
    id: Option<window::Id>,
    line: BarLine,
    pressed: Option<&'static str>,
}

/// The size, with room for the edge.
const SIZE: (u32, u32) = (600, 68);

impl Bar {
    fn new(core: Core) -> Bar {
        Bar { core, id: None, line: BarLine::default(), pressed: None }
    }

    fn page(&self) -> Element<'_, Msg> {
        let l = &self.line;
        if l.watching {
            return self.watching();
        }
        let dot = ui::dot(10.0, |t| Tone::Accent.color(t).unwrap_or_default());
        let top = format!("Step {} \u{00b7} {}", l.step.max(1), clip(&l.task, 52));
        let now = self.pressed.map(str::to_string).unwrap_or_else(|| clip(&l.doing, 46));
        let words = column![small(top).wrapping(iced::core::text::Wrapping::None), bold(now).wrapping(iced::core::text::Wrapping::None)].spacing(2).width(Length::Fill).clip(true);
        let free = self.pressed.is_none();
        let stop = cosmic::widget::button::custom(row![icon::from_name("media-playback-stop-symbolic").size(16).symbolic(true).icon(), ui::body("Stop")].spacing(8).align_y(Alignment::Center)).class(cosmic::theme::Button::Destructive).padding([8, 22]).on_press(Msg::Stop);
        let bar = row![dot, words, quiet("Pause", free.then_some(Msg::Pause)), stop].spacing(14).align_y(Alignment::Center);
        container(container(bar).padding([10, 12, 10, 20]).width(Length::Fill).class(crate::panel::solid())).padding(2).into()
    }
}

impl Bar {
    /// While the person shows something once (localai_show.rs): that it
    /// watches, and the way to end it.
    fn watching(&self) -> Element<'_, Msg> {
        let dot = ui::dot(10.0, |t| Tone::Bad.color(t).unwrap_or_default());
        let top = match self.line.step {
            0 => "Do the job now. Your keyboard isn't read".to_string(),
            1 => "1 thing seen \u{00b7} your keyboard isn't read".to_string(),
            n => format!("{n} things seen \u{00b7} your keyboard isn't read"),
        };
        let words = column![small(top).wrapping(iced::core::text::Wrapping::None), bold(self.pressed.unwrap_or("Watching what you do")).wrapping(iced::core::text::Wrapping::None)].spacing(2).width(Length::Fill).clip(true);
        let free = self.pressed.is_none();
        let bar = row![dot, words, quiet("Cancel", free.then_some(Msg::Tell("cancel", "Stopping\u{2026}"))), ui::go("Done", free.then_some(Msg::Tell("done", "Thank you")))].spacing(14).align_y(Alignment::Center);
        container(container(bar).padding([10, 12, 10, 20]).width(Length::Fill).class(crate::panel::solid())).padding(2).into()
    }
}

fn clip(t: &str, n: usize) -> String {
    if t.chars().count() <= n { t.to_string() } else { t.chars().take(n - 1).collect::<String>().trim_end().to_string() + "\u{2026}" }
}

/// After a moment, once the desktop has drawn itself without the bar or with it.
fn soon(what: &'static str, ms: u64) -> cosmic::app::Task<Msg> {
    let (tx, rx) = iced::futures::channel::oneshot::channel::<()>();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(ms));
        let _ = tx.send(());
    });
    iced::Task::perform(rx, move |_| cosmic::Action::App(Msg::Say(what)))
}

impl cosmic::Application for Bar {
    type Executor = cosmic::SingleThreadExecutor;
    type Flags = ();
    type Message = Msg;
    const APP_ID: &'static str = "org.discoveryos.LocalAIBar";

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(mut core: Core, _: ()) -> (Self, cosmic::app::Task<Msg>) {
        // The desktop's blur would show as a square behind the round corners.
        core.set_auto_blur(Default::default());
        (Bar::new(core), iced::Task::none())
    }

    fn subscription(&self) -> Subscription<Msg> {
        Subscription::run(|| {
            let (tx, rx) = iced::futures::channel::mpsc::unbounded();
            std::thread::spawn(move || {
                for l in std::io::stdin().lines().map_while(Result::ok) {
                    if let Ok(l) = serde_json::from_str(&l) {
                        let _ = tx.unbounded_send(Msg::Line(l));
                    }
                }
                // Local AI is gone.
                std::process::exit(0);
            });
            rx
        })
    }

    fn update(&mut self, msg: Msg) -> cosmic::app::Task<Msg> {
        match msg {
            Msg::Line(l) => {
                let hide = l.hidden;
                self.line = l;
                if hide {
                    let gone = self.id.take().map(destroy_layer_surface).unwrap_or_else(iced::Task::none);
                    return gone.chain(soon("hidden", 60));
                }
                if self.id.is_none() {
                    let id = window::Id::unique();
                    self.id = Some(id);
                    let on = get_layer_surface(SctkLayerSurfaceSettings {
                        id,
                        // Over a full screen window too.
                        layer: Layer::Overlay,
                        // The keys go on to the app it types in.
                        keyboard_interactivity: KeyboardInteractivity::None,
                        anchor: Anchor::TOP,
                        namespace: "local-ai-bar".into(),
                        margin: IcedMargin { top: 12, ..Default::default() },
                        size: Some((Some(SIZE.0), Some(SIZE.1))),
                        ..Default::default()
                    });
                    return on.chain(soon("shown", 0));
                }
            }
            Msg::Say(what) => println!("{what}"),
            Msg::Tell(what, words) => {
                self.pressed = Some(words);
                println!("{what}");
            }
            Msg::Pause => {
                self.pressed = Some("Pausing\u{2026}");
                pc::pause_now();
            }
            Msg::Stop => {
                self.pressed = Some("Stopping\u{2026}");
                pc::stop_now();
            }
        }
        iced::Task::none()
    }

    fn view(&self) -> Element<'_, Msg> {
        self.page()
    }

    fn view_window(&self, _: window::Id) -> Element<'_, Msg> {
        self.page()
    }

    fn style(&self) -> Option<iced::theme::Style> {
        Some(cosmic::applet::style())
    }
}

pub fn run() -> iced::Result {
    if std::env::var_os("ICED_BACKEND").is_none() {
        // SAFETY: nothing else runs yet.
        unsafe { std::env::set_var("ICED_BACKEND", "tiny-skia") };
    }
    cosmic::app::run::<Bar>(cosmic::app::Settings::default().no_main_window(true).exit_on_close(false).transparent(true), ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looks;
    use cosmic::Application;

    #[test]
    fn the_bar_looks_right() {
        // Drawn in a window here, with a header and an edge around it.
        let size = iced::Size::new(SIZE.0 as f32 + 16.0, SIZE.1 as f32 + 72.0);
        let long = "Open the calculator and work out what forty-eight comics cost at 3.99 each, then type the answer in the text editor";
        let mut out = Vec::new();
        for (name, task, doing, pressed) in [("short", "Open Steam", "Open Steam", None), ("long", long, long, None), ("pausing", long, "Click OK", Some("Pausing\u{2026}")), ("watching", "", "", None), ("watched", "", "", Some("Thank you"))] {
            let mut b = Bar::new(Core::default());
            b.line = BarLine { hidden: false, step: 188, task: task.into(), doing: doing.into(), watching: task.is_empty() };
            b.pressed = pressed;
            let c = looks::in_window(b, size);
            out.extend(looks::faults(&format!("The bar, {name}"), &c, size));
        }
        looks::none(out);
    }

    #[test]
    fn it_comes_goes_and_stops_once_pressed() {
        let mut b = Bar::new(Core::default());
        let _ = b.update(Msg::Line(BarLine { step: 1, ..Default::default() }));
        let first = b.id;
        assert!(first.is_some());
        let _ = b.update(Msg::Line(BarLine { step: 2, ..Default::default() }));
        assert_eq!(b.id, first, "the same one goes on");
        let _ = b.update(Msg::Line(BarLine { step: 2, hidden: true, ..Default::default() }));
        assert!(b.id.is_none());
    }
}
