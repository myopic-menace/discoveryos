//! "Install this into Android?" (build 5.26): asked when an .apk file is
//! opened, so it is clear the app goes into Android (Waydroid), the phone
//! system that runs Android apps in their own windows, and not into the
//! computer's own apps. `discovery-installer --apk-confirm FILE` exits 0 when
//! the person says yes, 1 when they don't.

use crate::style::{self, BOLD, DISPLAY, MUTED, TEXT, TEXT2};
use iced::widget::{button, column, container, row, scrollable, text, Space};
use iced::{window, Alignment, Element, Length, Size, Task};
use std::sync::atomic::{AtomicBool, Ordering};

static YES: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone)]
enum Msg {
    Yes,
    No,
}

struct Ask {
    name: String,
    first: bool,
}

fn update(_: &mut Ask, m: Msg) -> Task<Msg> {
    YES.store(matches!(m, Msg::Yes), Ordering::SeqCst);
    iced::exit()
}

fn view(a: &Ask) -> Element<'_, Msg> {
    let mut body = column![
        style::kicker("Android app", true),
        text("Install into Android?").font(DISPLAY).size(24).color(TEXT),
        text(format!("{} is an Android app. It goes into Android, the phone system that runs on this computer, and opens in its own window like your other apps.", a.name)).size(15).color(TEXT2),
    ]
    .spacing(12);
    if a.first {
        body = body.push(text("Android starts first, which takes a little while the first time.").size(13.5).color(MUTED));
    }
    body = body.push(text("Android apps can be removed again from Android's own Settings › Apps, or by dragging them out of Android's app list.").size(13.5).color(MUTED));
    let buttons = row![
        Space::with_width(Length::Fill),
        button(text("Cancel").size(14.5)).padding([10, 18]).style(style::plain).on_press(Msg::No),
        button(text("Install into Android").font(BOLD).size(14.5)).padding([10, 18]).style(style::primary).on_press(Msg::Yes),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    iced::widget::stack![
        crate::fx::backdrop(),
    container(column![scrollable(body).height(Length::Fill).style(style::scroll), buttons].spacing(18))
        .padding(26)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(style::clear)
        
    ]
    .into()
}

pub fn run(file: &str) -> bool {
    let name = std::path::Path::new(file).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| file.to_string());
    let first = !std::path::Path::new("/var/lib/waydroid/images/system.img").exists() || std::process::Command::new("waydroid").arg("status").output().map(|o| !discovery_core::android::session_running(&String::from_utf8_lossy(&o.stdout))).unwrap_or(true);
    let r = iced::application("Install into Android", update, view)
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
            // Tall enough for every line and the buttons (5.99: at 300 the
            // buttons were squeezed to nothing when Android had to start first).
            size: Size::new(480.0, if first { 396.0 } else { 366.0 }),
            min_size: Some(Size::new(360.0, 300.0)),
            platform_specific: window::settings::PlatformSpecific { application_id: "org.discoveryos.ApkInstall".to_string(), ..Default::default() },
            ..Default::default()
        })
        .run_with(move || (Ask { name, first }, Task::none()));
    r.is_ok() && YES.load(Ordering::SeqCst)
}

#[cfg(test)]
#[test]
fn looks_right() {
    let a = Ask { name: "A Weather App With a Long Name 12.4".into(), first: true };
    crate::looks::none([(480.0, 396.0), (360.0, 300.0), (480.0, 2000.0)].iter().flat_map(|(w, h)| crate::looks::faults("Android app", Size::new(*w, *h), view(&a))).collect());
}
