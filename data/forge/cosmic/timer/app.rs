//! A countdown that stays right when the app is closed in between.

use cosmic::app::Task;
use cosmic::iced::{Alignment, Length, Subscription, time};
use cosmic::widget::{button, column, container, determinate_linear, row, text};
use cosmic::{Element, theme};
use serde::{Deserialize, Serialize};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const ID: &str = "org.example.Timer";
pub const TITLE: &str = "Egg timer";

// <part>
/// Never count ticks: keep when it ends, and work out what is left. Times are
/// milliseconds since 1970, because an `Instant` can't be saved.
#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Timer {
    whole: u64,
    /// When it ends, while it runs.
    ends: Option<u64>,
    /// What is left, while it is paused.
    left: Option<u64>,
}

impl Timer {
    pub fn start(minutes: u64, now: u64) -> Timer {
        Timer { whole: minutes * 60_000, ends: Some(now + minutes * 60_000), left: None }
    }
    pub fn left(&self, now: u64) -> u64 {
        self.ends.map(|e| e.saturating_sub(now)).or(self.left).unwrap_or(0)
    }
    pub fn pause(&mut self, now: u64) {
        self.left = Some(self.left(now));
        self.ends = None;
    }
    pub fn go_on(&mut self, now: u64) {
        self.ends = self.left.take().map(|l| now + l);
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// "2:59". Rounded up, so it says 3:00 at the start and 0:00 only at the end.
fn clock(ms: u64) -> String {
    let s = ms.div_ceil(1000);
    format!("{}:{:02}", s / 60, s % 60)
}

pub struct App {
    timer: Timer,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Start(u64),
    Pause,
    GoOn,
    Stop,
    Tick,
}

impl App {
    pub fn new() -> App {
        App { timer: crate::saved("timer.json") }
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Start(minutes) => self.timer = Timer::start(minutes, now()),
            Msg::Pause => self.timer.pause(now()),
            Msg::GoOn => self.timer.go_on(now()),
            Msg::Stop => self.timer = Timer::default(),
            Msg::Tick => return Task::none(), // only draws it again
        }
        crate::save("timer.json", &self.timer);
        Task::none()
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        let runs = self.timer.ends.is_some_and(|e| e > now());
        if runs { time::every(Duration::from_millis(200)).map(|_| Msg::Tick) } else { Subscription::none() }
    }
    // </part>

    pub fn view(&self) -> Element<'_, Msg> {
        let space = theme::spacing();
        let left = self.timer.left(now());
        let mut buttons = row::with_capacity(3).spacing(space.space_s);
        let words: Element<_> = if self.timer.whole == 0 {
            for m in [3, 6, 9] {
                buttons = buttons.push(button::suggested(format!("{m} min")).on_press(Msg::Start(m)));
            }
            text::title3("How do you like your egg?").into()
        } else if left == 0 {
            buttons = buttons.push(button::suggested("Again").on_press(Msg::Stop));
            text::title1("Your egg is ready").into()
        } else {
            buttons = buttons.push(if self.timer.ends.is_some() { button::standard("Pause").on_press(Msg::Pause) } else { button::suggested("Go on").on_press(Msg::GoOn) });
            buttons = buttons.push(button::text("Stop").on_press(Msg::Stop));
            text::title1(clock(left)).size(64).into()
        };
        let mut page = column::with_capacity(3).push(words).spacing(space.space_m).align_x(Alignment::Center);
        if left > 0 {
            page = page.push(determinate_linear(1.0 - left as f32 / self.timer.whole as f32).width(Length::Fixed(260.0)));
        }
        container(page.push(buttons)).center(Length::Fill).into()
    }
}

impl crate::Extras for App {}

// <part>
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pause_takes_no_time() {
        let mut t = Timer::start(3, 1_000);
        assert_eq!(clock(t.left(1_000)), "3:00");
        assert_eq!(clock(t.left(2_500)), "2:59");
        t.pause(61_000);
        assert_eq!(t.left(900_000), 120_000);
        t.go_on(900_000);
        assert_eq!(clock(t.left(910_000)), "1:50");
        assert_eq!(t.left(9_000_000), 0);
    }
}
// </part>
