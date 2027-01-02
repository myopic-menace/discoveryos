# How to write a COSMIC app with this kit

The app is `src/app.rs`. It holds the state (`App`), everything that can happen
(`Msg`), `update` (a message changes the state) and `view` (draws the state).
Never change the screen by hand: change the state, and `view` is drawn again.
`src/main.rs` holds the window and `saved`/`save`; leave it alone. Put more code
in new files: `src/app/rules.rs`, with `mod rules;` at the top of `app.rs`.

- Every button and field sends a `Msg`. Add one to the enum, then handle it in
  `update`. `Msg` must be `Clone` and `Debug`.
- `view` only reads `self`. It returns `Element<'_, Msg>`; end a widget with
  `.into()` to make it one.
- Text borrowed from the state: `text::body(t.name.as_str())`. Made on the spot:
  `text::body(format!("{n} left"))`.
- In a closure inside a loop write `move |x| Msg::Done(i, x)`.
- Keep numbers typed in a field as `String` in the state; parse them when saving.
- Colors, fonts and corners come from the desktop. Don't set your own.

## Imports

```rust
use cosmic::app::Task;
use cosmic::iced::{Alignment, Length, Subscription};
use cosmic::widget::{button, checkbox, column, container, dropdown, icon, row, scrollable, settings, slider, space, spin_button, text, text_input, toggler};
use cosmic::{Element, theme};
```

## Putting things beside and under each other

```rust
# use cosmic::{Element, theme, iced::{Alignment, Length}, widget::{column, container, row, space, scrollable, text, flex_row}};
# #[derive(Clone, Debug)] enum Msg {}
fn layout<'a>() -> Element<'a, Msg> {
    let s = theme::spacing(); // space_xxs, space_xs, space_s, space_m, space_l
    let line = row::with_capacity(3)
        .push(text::body("left"))
        .push(space::horizontal()) // takes the room between
        .push(text::body("right"))
        .spacing(s.space_s)
        .align_y(Alignment::Center);
    let page = column::with_capacity(2)
        .push(line)
        .push(text::body("under it").width(Length::Fill))
        .spacing(s.space_m)
        .padding(s.space_m)
        .width(Length::Fill);
    scrollable(page).height(Length::Fill).into()
}

/// One thing in the middle of the window.
fn middle<'a>() -> Element<'a, Msg> {
    container(text::title2("Hello")).center(Length::Fill).into()
}

/// Many small things that wrap onto new lines.
fn wrapped<'a>(words: Vec<Element<'a, Msg>>) -> Element<'a, Msg> {
    flex_row(words).spacing(8).into()
}
```

`Length::Fill` takes all the room, `Length::Shrink` as little as it needs,
`Length::Fixed(200.0)` exactly that. A `Fill` height inside a `scrollable` is a
mistake.

## Words, icons, progress

```rust
# use cosmic::{Element, widget::{column, icon, text, divider, determinate_linear, indeterminate_circular}};
# #[derive(Clone, Debug)] enum Msg {}
fn words<'a>() -> Element<'a, Msg> {
    column::with_capacity(8)
        .push(text::title2("Biggest")) // title1 to title4
        .push(text::heading("Heading"))
        .push(text::body("Usual"))
        .push(text::caption("Small"))
        .push(text::monotext("1234")) // every letter as wide
        .push(icon::from_name("edit-symbolic").size(16).icon())
        .push(divider::horizontal::default())
        .push(determinate_linear(0.4)) // 0.0 to 1.0
        .push(indeterminate_circular())
        .into()
}
```

## Buttons

```rust
# use cosmic::{Element, widget::{button, icon, row}};
# #[derive(Clone, Debug)] enum Msg { Save, Close, Remove, Edit }
fn buttons<'a>(ready: bool) -> Element<'a, Msg> {
    row::with_capacity(5)
        .push(button::suggested("Save").on_press_maybe(ready.then_some(Msg::Save))) // grey until ready
        .push(button::standard("Close").on_press(Msg::Close))
        .push(button::destructive("Remove").on_press(Msg::Remove))
        .push(button::text("Quiet").on_press(Msg::Close))
        .push(button::icon(icon::from_name("edit-symbolic")).on_press(Msg::Edit))
        .spacing(8)
        .into()
}
```

Icon names: list-add-symbolic, list-remove-symbolic, edit-delete-symbolic,
edit-symbolic, go-previous-symbolic, go-next-symbolic,
media-playback-start-symbolic, media-playback-pause-symbolic,
media-playback-stop-symbolic, view-refresh-symbolic, object-select-symbolic,
window-close-symbolic, emblem-system-symbolic.

## Fields and choices

```rust
# use cosmic::{Element, iced::Length, widget::{checkbox, dropdown, radio, settings, slider, spin_button, text, text_input, toggler}};
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Size { Small, Big }
#[derive(Clone, Debug)]
enum Msg { Name(String), Send, On(bool), Tick(bool), Loud(f32), Count(i32), Kind(usize), Size(Size) }
struct App { name: String, on: bool, tick: bool, loud: f32, count: i32, kind: usize, size: Size }
const KINDS: [&str; 2] = ["Home", "Work"];

impl App {
    fn fields(&self) -> Element<'_, Msg> {
        settings::section()
            .title("Details")
            .add(settings::item("Name", text_input("What to type here", &self.name).on_input(Msg::Name).on_submit(|_| Msg::Send).width(Length::Fixed(260.0))))
            .add(settings::item("On or off", toggler(self.on).on_toggle(Msg::On)))
            .add(checkbox(self.tick).label("Tick me").on_toggle(Msg::Tick))
            .add(settings::item("Loudness", slider(0.0..=1.0, self.loud, Msg::Loud).step(0.05_f32).width(Length::Fixed(200.0))))
            .add(settings::item("How many", spin_button(self.count.to_string(), "How many", self.count, 1, 0, 99, Msg::Count)))
            .add(settings::item("Kind", dropdown(&KINDS, Some(self.kind), Msg::Kind)))
            .add(radio(text::body("Small"), Size::Small, Some(self.size), Msg::Size))
            .add(radio(text::body("Big"), Size::Big, Some(self.size), Msg::Size))
            .into()
    }
}
```

## A list, and something chosen in it

`settings::section()` is a card with rows; add one row per thing in a `for`
loop with its place `i`, as `list_page` in `app.rs` does. Remove with
`if i < self.things.len() { self.things.remove(i); }`. Show words like "Nothing
here yet" when it is empty.

## More pages

One `enum Page` in the state, and a `match` in `view`, as in `app.rs`.

## A side menu, buttons in the title bar, a dialog

These go in `impl crate::Extras for App` in `app.rs`. Write only the ones the
app uses; `main.rs` does the rest.

```rust
# use cosmic::{Element, app::Task, widget::{button, dialog, icon, text_input}};
# #[derive(Clone, Debug)] enum Msg { New, Name(String), Add, Close }
# trait Extras { fn places(&self) -> Vec<(String, &'static str)>; fn place(&self) -> usize; fn go(&mut self, place: usize) -> Task<Msg>; fn header(&self) -> Vec<Element<'_, Msg>>; fn dialog(&self) -> Option<Element<'_, Msg>>; fn escape(&mut self) -> Task<Msg>; }
struct App { place: usize, new_name: Option<String> }
impl crate::Extras for App {
    fn places(&self) -> Vec<(String, &'static str)> {
        vec![("My list".into(), "emblem-default-symbolic"), ("Settings".into(), "emblem-system-symbolic")]
    }
    fn place(&self) -> usize { self.place }
    fn go(&mut self, place: usize) -> Task<Msg> { self.place = place; Task::none() }
    fn header(&self) -> Vec<Element<'_, Msg>> {
        vec![button::icon(icon::from_name("list-add-symbolic")).on_press(Msg::New).into()]
    }
    /// A question in front of everything while there is one.
    fn dialog(&self) -> Option<Element<'_, Msg>> {
        let name = self.new_name.as_ref()?;
        Some(dialog()
            .title("A new list")
            .body("What is it called?")
            .control(text_input("Name", name).on_input(Msg::Name).on_submit(|_| Msg::Add))
            .primary_action(button::suggested("Add").on_press(Msg::Add))
            .secondary_action(button::standard("Cancel").on_press(Msg::Close))
            .into())
    }
    fn escape(&mut self) -> Task<Msg> { self.new_name = None; Task::none() }
}
# fn main() {}
```

## Saving

```rust,ignore
self.things = crate::saved("things.json");     // in App::new; empty the first time
crate::save("things.json", &self.things);      // after every change to keep
let file = crate::folder().join("picture.png"); // other files belong there too
```

What is saved derives `Serialize, Deserialize, Clone, Default`, with `#[serde(default)]` under the derive of each struct: then it may gain a field later. Never rename a saved field or change its type: what the person entered before couldn't be read.

## A clock, and keys

```rust
# use cosmic::iced::{Subscription, keyboard::{self, Key, key::Named}, time};
# use std::time::Duration;
# #[derive(Clone, Debug)] enum Msg { Tick, Key(Named), Nothing }
# struct App { running: bool }
impl App {
    pub fn subscription(&self) -> Subscription<Msg> {
        let ticks = if self.running { time::every(Duration::from_secs(1)).map(|_| Msg::Tick) } else { Subscription::none() };
        let keys = keyboard::listen().map(|e| match e {
            keyboard::Event::KeyPressed { key: Key::Named(k), .. } => Msg::Key(k), // Named::ArrowLeft, Named::Enter; the space bar is Key::Character(" ")
            _ => Msg::Nothing,
        });
        Subscription::batch([ticks, keys])
    }
}
```

Count time with `std::time::Instant`, not by counting ticks.

## Slow work

`update` must return at once. Give slow work to the background; its answer
comes back as a message.

```rust
# use cosmic::app::Task;
#[derive(Clone, Debug)]
enum Msg { Read(String), HasRead(Result<String, String>) }

fn read(path: String) -> Task<Msg> {
    cosmic::task::future(async move {
        let r = tokio::task::spawn_blocking(move || std::fs::read_to_string(path)).await;
        Msg::HasRead(r.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string())))
    })
}
```

This one needs `tokio = { version = "1", features = ["full"] }` in Cargo.toml.

## Drawing: games, charts, boards

```rust
use cosmic::iced::widget::canvas::{self, Canvas, Frame, Geometry, Path, Stroke, Text};
use cosmic::iced::{Color, Length, Point, Rectangle, Size, mouse};
use cosmic::{Element, Renderer, Theme};
# #[derive(Clone, Debug)] enum Msg { Pressed(f32, f32) }

struct Board<'a> { bars: &'a [f32] }

impl canvas::Program<Msg, Theme, Renderer> for Board<'_> {
    type State = ();

    /// Presses on the drawing, from its top left corner.
    fn update(&self, _: &mut (), event: &canvas::Event, area: Rectangle, mouse: mouse::Cursor) -> Option<canvas::Action<Msg>> {
        let canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event else { return None };
        let at = mouse.position_in(area)?;
        Some(canvas::Action::publish(Msg::Pressed(at.x, at.y)).and_capture())
    }

    fn draw(&self, _: &(), renderer: &Renderer, theme: &Theme, area: Rectangle, _: mouse::Cursor) -> Vec<Geometry<Renderer>> {
        let mut f = Frame::new(renderer, area.size());
        let c = theme.cosmic();
        let (accent, ink): (Color, Color) = (c.accent_color().into(), c.on_bg_color().into());
        let wide = area.width / self.bars.len().max(1) as f32;
        for (i, b) in self.bars.iter().enumerate() {
            let tall = b * area.height; // each from 0.0 to 1.0
            f.fill_rectangle(Point::new(i as f32 * wide + 2.0, area.height - tall), Size::new(wide - 4.0, tall), accent);
        }
        f.fill(&Path::circle(Point::new(20.0, 20.0), 6.0), accent);
        f.stroke(&Path::line(Point::new(0.0, area.height), Point::new(area.width, area.height)), Stroke::default().with_color(ink).with_width(2.0));
        f.fill_text(Text { content: "Sales".into(), position: Point::new(34.0, 12.0), color: ink, size: 14.0.into(), ..Text::default() });
        vec![f.into_geometry()]
    }
}

fn board(bars: &[f32]) -> Element<'_, Msg> {
    Canvas::new(Board { bars }).width(Length::Fill).height(Length::Fixed(240.0)).into()
}
```

## Pictures

```rust
# use cosmic::{Element, iced::Length, widget::image};
# #[derive(Clone, Debug)] enum Msg {}
fn picture<'a>(file: std::path::PathBuf) -> Element<'a, Msg> {
    image(image::Handle::from_path(file)).width(Length::Fixed(320.0)).into()
}
```

## Common mistakes

- "expected `Element`": put `.into()` after the last call.
- "borrowed data escapes": the function needs `<'_, Msg>` in its return type.
- "`Msg` doesn't implement `Clone`" or "`Debug`": derive both, also on what it holds.
- A crate that can't be found: it isn't in the kit. Do it with the standard
  library or with a crate from the kit's list; nothing can be downloaded.
- `unwrap()` on something the person typed or a file: the app would close.
  Use `if let`, `match` or `unwrap_or_default()`.
