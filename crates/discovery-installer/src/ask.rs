//! "Signal would like to…" (build 5.47): the card that asks about an App
//! Store app's permissions the first time it opens, phone style. One row
//! per thing the app asked for that has no answer yet, each with two
//! choices; the app opens once every row is answered.
//!
//! `discovery-installer --ask-permissions APP` exits 0 after the answers
//! were saved (or when there is nothing to ask), 3 when the window was
//! closed without answering (the app then doesn't open), 4 when saving
//! failed (the app opens as it would have without asking).

use crate::style::{self, BOLD, DISPLAY, MUTED, TEXT, TEXT2};
use discovery_core::perms::{self, Kind, Wants};
use iced::widget::{button, column, container, row, scrollable, text, Column};
use iced::{window, Alignment, Element, Length, Size, Task};
use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};

/// 3 until the answers are saved.
static CODE: AtomicU8 = AtomicU8::new(3);

#[derive(Debug, Clone)]
enum Msg {
    Pick(Kind, bool),
    Open,
}

struct Ask {
    id: String,
    name: String,
    wants: Wants,
    rows: Vec<(Kind, Option<bool>)>,
    error: Option<String>,
}

fn title(k: Kind, w: &Wants) -> String {
    match k {
        Kind::Net => "Use the internet".into(),
        Kind::Camera => "Use the camera".into(),
        Kind::Mic => "Use the microphone".into(),
        Kind::Files => perms::files_words(&w.files),
    }
}

fn about(k: Kind) -> &'static str {
    match k {
        Kind::Net => "Without it, the app only works offline.",
        Kind::Camera => "For video calls, photos and scanning codes.",
        Kind::Mic => "For calls and voice notes. Sound plays either way.",
        Kind::Files => "Or only the files you open in it or pick each time.",
    }
}

fn no_word(k: Kind) -> &'static str {
    match k {
        Kind::Files => "Only what I pick",
        _ => "Don\u{2019}t allow",
    }
}

fn update(a: &mut Ask, m: Msg) -> Task<Msg> {
    match m {
        Msg::Pick(k, v) => {
            if let Some(r) = a.rows.iter_mut().find(|r| r.0 == k) {
                r.1 = Some(v);
            }
            Task::none()
        }
        Msg::Open => {
            let given: Vec<(Kind, bool)> = a.rows.iter().filter_map(|(k, v)| v.map(|v| (*k, v))).collect();
            if given.len() != a.rows.len() {
                return Task::none();
            }
            let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else {
                CODE.store(4, Ordering::SeqCst);
                return iced::exit();
            };
            match perms::answer(Path::new("/"), &home, &a.id, &given) {
                Ok(()) => CODE.store(0, Ordering::SeqCst),
                Err(e) => {
                    a.error = Some(e.0);
                    CODE.store(4, Ordering::SeqCst);
                }
            }
            iced::exit()
        }
    }
}

fn choice<'a>(label: &'a str, on: bool, msg: Msg) -> Element<'a, Msg> {
    button(container(text(label).font(BOLD).size(14.5)).center_x(Length::Fill))
        .padding([11, 10])
        .width(Length::Fill)
        .style(style::pick(on))
        .on_press(msg)
        .into()
}

fn view(a: &Ask) -> Element<'_, Msg> {
    let mut rows = Column::new().spacing(10);
    for (k, v) in &a.rows {
        let k = *k;
        rows = rows.push(
            crate::fx::lined(container(
                column![
                    column![text(title(k, &a.wants)).font(BOLD).size(15.5).color(TEXT), text(about(k)).size(13.5).color(TEXT2)].spacing(3),
                    row![choice("Allow", *v == Some(true), Msg::Pick(k, true)), choice(no_word(k), *v == Some(false), Msg::Pick(k, false))].spacing(8),
                ]
                .spacing(10),
            )
            .padding(14)
            .width(Length::Fill)
            .style(style::card), style::R_S),
        );
    }
    let left = a.rows.iter().filter(|r| r.1.is_none()).count();
    let open_label = match left {
        0 => format!("Open {}", a.name),
        1 => "Answer 1 more to open".into(),
        n => format!("Answer {n} to open"),
    };
    let open = button(container(text(open_label).font(BOLD).size(15)).center_x(Length::Fill)).padding([12, 18]).width(Length::Fill).style(style::primary).on_press_maybe((left == 0).then_some(Msg::Open));
    let mut body = column![
        column![style::kicker("First time opening", true), text(format!("{} would like to", a.name)).font(DISPLAY).size(23).color(TEXT)].spacing(6),
        rows,
    ]
    .spacing(16);
    if let Some(e) = &a.error {
        body = body.push(text(format!("Your answers could not be saved: {e}")).size(13.5).color(style::RED));
    }
    let foot = column![open, text("Change these any time in Ground Control \u{203a} Settings \u{203a} App permissions.").size(13).color(MUTED)].spacing(10).align_x(Alignment::Center);
    iced::widget::stack![
        crate::fx::backdrop(),
    container(
        column![
            scrollable(container(body).padding(iced::Padding { top: 0.0, right: 14.0, bottom: 0.0, left: 0.0 })).height(Length::Fill).style(style::scroll),
            // Lined up with the cards above, which leave room for the scroll bar.
            container(foot).padding(iced::Padding { top: 0.0, right: 14.0, bottom: 0.0, left: 0.0 })
        ]
        .spacing(16),
    )
    .padding(24)
    .width(Length::Fill)
    .height(Length::Fill)
    .style(style::clear)
    
    ]
    .into()
}

/// The app's name as its desktop file gives it (shortened as in the app list).
fn app_name(id: &str, home: &Path) -> String {
    perms::list(Path::new("/"), home).into_iter().find(|a| a.id == id).map(|a| a.name).unwrap_or_else(|| id.rsplit('.').next().unwrap_or(id).to_string())
}

pub fn run(id: &str) -> u8 {
    let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else { return 4 };
    let Some((wants, _, open)) = perms::questions(Path::new("/"), &home, id) else { return 0 };
    let name = app_name(id, &home);
    let rows: Vec<(Kind, Option<bool>)> = open.into_iter().map(|k| (k, None)).collect();
    let height = 246.0 + 124.0 * rows.len() as f32;
    let ask = Ask { id: id.to_string(), name: name.clone(), wants, rows, error: None };
    let r = iced::application(|a: &Ask| format!("{}: permissions", a.name), update, view)
        .theme(|_| style::theme())
        .font(crate::textimg::FONTS[0])
        .font(crate::textimg::FONTS[1])
        .font(crate::textimg::FONTS[2])
        .font(crate::textimg::FONTS[3])
        .font(crate::textimg::FONTS[4])
        .font(crate::textimg::FONTS[5])
        .font(crate::textimg::FONTS[6])
        .font(crate::textimg::FONTS[7])
        .font(crate::textimg::FONTS[8])
        .default_font(style::BODY)
        .window(window::Settings {
            size: Size::new(480.0, height.min(800.0)),
            min_size: Some(Size::new(340.0, 320.0)),
            platform_specific: window::settings::PlatformSpecific { application_id: "org.discoveryos.AppPermissions".to_string(), ..Default::default() },
            ..Default::default()
        })
        .run_with(move || (ask, Task::none()));
    if r.is_err() {
        return 4;
    }
    CODE.load(Ordering::SeqCst)
}

#[cfg(test)]
#[test]
fn looks_right() {
    let wants = Wants { net: true, all_devices: true, mic: true, files: vec!["home".into()], pipewire: false };
    let mut a = Ask { id: "org.example.App".into(), name: "A Weather App With a Long Name".into(), rows: wants.kinds().into_iter().map(|k| (k, Some(k == Kind::Net))).collect(), wants, error: None };
    let look = |a: &Ask| [(480.0, 700.0), (340.0, 320.0), (340.0, 2000.0)].iter().flat_map(|(w, h)| crate::looks::faults("App permissions", Size::new(*w, *h), view(a))).collect::<Vec<_>>();
    let mut out = look(&a);
    a.error = Some("The permissions could not be saved: the drive is full.".into());
    out.extend(look(&a));
    crate::looks::none(out);
}
