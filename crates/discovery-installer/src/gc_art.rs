//! The line icons of Local AI's window. They began as Ground Control's, which
//! is an app of its own since 5.152 (crates/ground-control).

use crate::fx::{self, Kept};
use crate::svgpath;
use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry, LineCap, LineJoin, Path, Stroke, Style};
use iced::{Color, Point, Rectangle, Renderer, Theme, Vector};

fn stroke(color: Color, width: f32) -> Stroke<'static> {
    Stroke { style: Style::Solid(color), width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() }
}

/// The side-bar and button icons, drawn on a 24 x 24 grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(dead_code)] // some wait for a use since Ground Control moved out (5.152)
pub enum Icon {
    Home,
    Updates,
    Settings,
    Tools,
    Box,
    Apps,
    Back,
    Help,
    Guide,
    Ai,
    Heart,
    Shield,
    Palette,
    Phone,
    Copy,
    More,
    Chats,
    // Local AI's window (5.83).
    Plus,
    Search,
    Mic,
    Send,
    Stop,
    Attach,
    Pin,
    Folder,
    File,
    Edit,
    Close,
    Globe,
    Trash,
    Download,
    Speaker,
    Camera,
    ThumbUp,
    ThumbDown,
    Waves,
    Sun,
    Clock,
    Image,
    // The 5.91 polish round.
    Sidebar,
    Check,
    ChevronDown,
    ChevronRight,
    Sliders,
    External,
    // Recording a meeting (5.150).
    Record,
}

impl Icon {
    fn d(self) -> &'static [&'static str] {
        match self {
            Icon::Home => &["M4 11l8-7 8 7v9H4z", "M10 20v-5h4v5"],
            Icon::Updates => &["M20 12a8 8 0 1 1-2.3-5.6", "M20 4v5h-5", "M12 8v5l3 2"],
            Icon::Settings => &["M4 7h10M18 7h2M4 17h4M12 17h8", "M18.2 7a2.2 2.2 0 1 1-4.4 0a2.2 2.2 0 1 1 4.4 0", "M12.2 17a2.2 2.2 0 1 1-4.4 0a2.2 2.2 0 1 1 4.4 0"],
            Icon::Tools => &["M14.5 6.5a4 4 0 0 0 5 5L12 19a2.1 2.1 0 0 1-3-3z", "M5 5l4 4"],
            Icon::Box => &["M12 3l8 4.5v9L12 21l-8-4.5v-9z", "M4 7.5l8 4.5 8-4.5M12 12v9"],
            Icon::Apps => &["M5.6 4h3.3a1.6 1.6 0 0 1 1.6 1.6v3.3a1.6 1.6 0 0 1-1.6 1.6H5.6A1.6 1.6 0 0 1 4 8.9V5.6A1.6 1.6 0 0 1 5.6 4z", "M15.1 4h3.3a1.6 1.6 0 0 1 1.6 1.6v3.3a1.6 1.6 0 0 1-1.6 1.6h-3.3a1.6 1.6 0 0 1-1.6-1.6V5.6A1.6 1.6 0 0 1 15.1 4z", "M5.6 13.5h3.3a1.6 1.6 0 0 1 1.6 1.6v3.3a1.6 1.6 0 0 1-1.6 1.6H5.6A1.6 1.6 0 0 1 4 18.4v-3.3a1.6 1.6 0 0 1 1.6-1.6z", "M16.75 13.5v6.5M13.5 16.75H20"],
            Icon::Back => &["M5 12a7 7 0 1 0 2-5", "M5 4v4h4", "M12 9v3l2 1.5"],
            Icon::Help => &["M12 8a3 3 0 1 1-6 0a3 3 0 1 1 6 0", "M3.5 19a5.5 5.5 0 0 1 11 0", "M16 6.5a3 3 0 0 1 0 5M18.5 19a5.5 5.5 0 0 0-2.5-4.6"],
            Icon::Guide => &["M4 5.5A2.5 2.5 0 0 1 6.5 3H20v15H6.5A2.5 2.5 0 0 0 4 20.5z", "M4 20.5A2.5 2.5 0 0 0 6.5 23H20v-5"],
            Icon::Ai => &["M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z", "M18 16l.8 2.2L21 19l-2.2.8L18 22l-.8-2.2L15 19l2.2-.8z"],
            Icon::Heart => &["M3 12h4l2-5 4 10 2-5h6"],
            Icon::Shield => &["M12 3l7 3v6c0 4.5-3 7.5-7 9-4-1.5-7-4.5-7-9V6z", "M9 12l2 2 4-4"],
            // A painter's palette: Personalization.
            // A phone: the Android page.
            Icon::Phone => &["M8.5 3h7A1.5 1.5 0 0 1 17 4.5v15a1.5 1.5 0 0 1-1.5 1.5h-7A1.5 1.5 0 0 1 7 19.5v-15A1.5 1.5 0 0 1 8.5 3z", "M11 18h2"],
            Icon::Copy => &["M10 9h8.5A1.5 1.5 0 0 1 20 10.5v8.5a1.5 1.5 0 0 1-1.5 1.5H10A1.5 1.5 0 0 1 8.5 19v-8.5A1.5 1.5 0 0 1 10 9z", "M5 15V5.5A1.5 1.5 0 0 1 6.5 4H15"],
            Icon::More => &["M7 12a1.2 1.2 0 1 1-2.4 0a1.2 1.2 0 1 1 2.4 0", "M13.2 12a1.2 1.2 0 1 1-2.4 0a1.2 1.2 0 1 1 2.4 0", "M19.4 12a1.2 1.2 0 1 1-2.4 0a1.2 1.2 0 1 1 2.4 0"],
            Icon::Chats => &["M5 5h14a1.5 1.5 0 0 1 1.5 1.5v8A1.5 1.5 0 0 1 19 16h-8l-4.5 3.5V16H5a1.5 1.5 0 0 1-1.5-1.5v-8A1.5 1.5 0 0 1 5 5z"],
            Icon::Plus => &["M12 5v14M5 12h14"],
            Icon::Search => &["M17 10.5a6.5 6.5 0 1 1-13 0a6.5 6.5 0 1 1 13 0", "M15.5 15.5L20 20"],
            Icon::Mic => &["M12 3a3 3 0 0 1 3 3v5a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3z", "M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21"],
            Icon::Send => &["M12 19V5", "M5.5 11.5L12 5l6.5 6.5"],
            Icon::Stop => &["M8 7h8a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1H8a1 1 0 0 1-1-1V8a1 1 0 0 1 1-1z"],
            Icon::Attach => &["M20 11.5l-7.8 7.8a5 5 0 0 1-7-7L13 4.5a3.3 3.3 0 0 1 4.7 4.7l-7.8 7.8a1.7 1.7 0 0 1-2.4-2.4l7.1-7.1"],
            Icon::Pin => &["M9 4h6l-1 6 3 3H7l3-3z", "M12 13v7"],
            Icon::Folder => &["M3.5 6.5A1.5 1.5 0 0 1 5 5h4.5l2 2.5H19a1.5 1.5 0 0 1 1.5 1.5v8.5A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5z"],
            Icon::File => &["M13.5 3H7a1.5 1.5 0 0 0-1.5 1.5v15A1.5 1.5 0 0 0 7 21h10a1.5 1.5 0 0 0 1.5-1.5V8z", "M13.5 3v5h5"],
            Icon::Edit => &["M15 5l4 4L9 19H5v-4z", "M13 7l4 4"],
            Icon::Close => &["M6 6l12 12M18 6L6 18"],
            Icon::Sidebar => &["M6 4h12a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z", "M9.5 4v16"],
            Icon::Check => &["M5 12.5l4.5 4.5L19 7.5"],
            Icon::ChevronDown => &["M7 10l5 5 5-5"],
            Icon::ChevronRight => &["M10 7l5 5-5 5"],
            Icon::Sliders => &["M4 6h9M17 6h3M4 12h3M11 12h9M4 18h11M19 18h1", "M17 6a2 2 0 1 1-4 0a2 2 0 1 1 4 0", "M11 12a2 2 0 1 1-4 0a2 2 0 1 1 4 0", "M19 18a2 2 0 1 1-4 0a2 2 0 1 1 4 0"],
            Icon::External => &["M14 4h6v6M20 4l-9 9", "M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5"],
            Icon::Record => &["M20.5 12a8.5 8.5 0 1 1-17 0a8.5 8.5 0 1 1 17 0", "M15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0", "M13 12a1 1 0 1 1-2 0a1 1 0 1 1 2 0"],
            Icon::Globe => &["M20.5 12a8.5 8.5 0 1 1-17 0a8.5 8.5 0 1 1 17 0", "M3.5 12h17", "M12 3.5c2.5 2.5 3.5 5.5 3.5 8.5s-1 6-3.5 8.5c-2.5-2.5-3.5-5.5-3.5-8.5s1-6 3.5-8.5z"],
            Icon::Trash => &["M5 7h14", "M9.5 7V5h5v2", "M7 7l1 13h8l1-13"],
            Icon::Download => &["M12 4v11", "M7.5 10.5L12 15l4.5-4.5", "M5 19.5h14"],
            Icon::Speaker => &["M11 5L6.5 9H3.5v6h3l4.5 4z", "M15.5 9a4.5 4.5 0 0 1 0 6", "M18.5 6a8.5 8.5 0 0 1 0 12"],
            Icon::Camera => &["M4 8.5h3l1.5-2.5h7L17 8.5h3v10.5H4z", "M15.2 13.5a3.2 3.2 0 1 1-6.4 0a3.2 3.2 0 1 1 6.4 0"],
            Icon::ThumbUp => &["M7.5 10.5v9h-3v-9z", "M7.5 10.5l3.5-6.5c1.2 0 2 .9 1.8 2.1L12.3 9h5.3a1.8 1.8 0 0 1 1.8 2.1l-1.2 6.6a2 2 0 0 1-2 1.8H7.5"],
            Icon::ThumbDown => &["M7.5 13.5v-9h-3v9z", "M7.5 13.5l3.5 6.5c1.2 0 2-.9 1.8-2.1L12.3 15h5.3a1.8 1.8 0 0 0 1.8-2.1l-1.2-6.6a2 2 0 0 0-2-1.8H7.5"],
            Icon::Waves => &["M4 10v4", "M8 7v10", "M12 4v16", "M16 7v10", "M20 10v4"],
            Icon::Sun => &["M15.5 12a3.5 3.5 0 1 1-7 0a3.5 3.5 0 1 1 7 0", "M12 3v2M12 19v2M3 12h2M19 12h2M5.6 5.6l1.4 1.4M17 17l1.4 1.4M5.6 18.4L7 17M17 7l1.4-1.4"],
            Icon::Clock => &["M20.5 12a8.5 8.5 0 1 1-17 0a8.5 8.5 0 1 1 17 0", "M12 7.5V12l3 2"],
            Icon::Image => &["M4 5h16v14H4z", "M4 16l4.5-4.5 3.5 3.5 2.5-2.5L20 18", "M16.5 9a1.5 1.5 0 1 1-3 0a1.5 1.5 0 1 1 3 0"],
            Icon::Palette => &["M12 3.5a8.5 8.5 0 1 0 0 17c1.4 0 2-1 1.5-2.1-.6-1.3.2-2.4 1.6-2.4H17a3.5 3.5 0 0 0 3.5-3.5c0-5-3.8-9-8.5-9z", "M8.6 10.2a.9.9 0 1 1-1.8 0a.9.9 0 1 1 1.8 0", "M12.4 7.6a.9.9 0 1 1-1.8 0a.9.9 0 1 1 1.8 0", "M16.4 9.4a.9.9 0 1 1-1.8 0a.9.9 0 1 1 1.8 0"],
        }
    }

    /// Draw it at `at` (top left), `size` pixels wide.
    pub fn draw(self, f: &mut Frame, at: Point, size: f32, color: Color) {
        f.with_save(|f| {
            f.translate(Vector::new(at.x, at.y));
            f.scale(size / 24.0);
            let p = Path::new(|b| {
                for d in self.d() {
                    svgpath::add(b, d);
                }
            });
            // Bold line icons: 2.1, round ends, no fill (Duskfall 2.0).
            f.stroke(&p, stroke(color, 2.1));
        });
    }
}

/// One icon as a small canvas.
pub struct IconArt {
    pub icon: Icon,
    pub color: Color,
}

impl<M> canvas::Program<M> for IconArt {
    type State = Kept;
    fn draw(&self, kept: &Kept, renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        let key = fx::key_of((self.icon, fx::color_key(self.color)));
        vec![kept.draw(renderer, bounds.size(), key, |f| {
            let s = bounds.width.min(bounds.height);
            self.icon.draw(f, Point::new((bounds.width - s) / 2.0, (bounds.height - s) / 2.0), s, self.color);
        })]
    }
}
