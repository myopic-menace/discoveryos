//! Every part of Local AI, on a computer in use (see looks.rs).
use super::*;
use crate::looks;

const ANSWER: &str = "## What to do\n\nIt depends on the *weather*, and on **how much time** you have. See [the guide](https://example.org) and `discovery doctor`.\n\n1. Turn it off\n2. Take the back off, slowly:\n   - four screws\n     - one is under the sticker\n   - a cable\n3. Run this:\n   ```bash\n   sudo journalctl -b -1 -p warning --no-pager | grep -v 'some very long pattern to look for' | tail -n 200\n   ```\n10. Done\n\n| Item | Price | Where |\n|---|---:|---|\n| Battery | $41.00 | https://example.org/a/very/long/address/that/does/not/break/anywhere/at-all |\n| Screws | $2 | Shop |\n\nhttps://example.org/a/very/long/address/that/does/not/break/anywhere/at-all/and/goes/on/and/on";

fn used(name: &str) -> App {
    let mut a = super::tests::app(name);
    a.loaded = true;
    a.models = vec![
        Model { id: "qwen4:35b-a3b".into(), name: "Qwen4".into(), size: "35B".into(), think: true, tools: true, bytes: 22 << 30, ..Default::default() },
        Model { id: "hf.co/someone/A-Model-With-A-Very-Long-Name-Instruct:Q4".into(), name: "A Model With A Very Long Name Instruct".into(), size: "7.6B".into(), bytes: 4 << 30, ..Default::default() },
    ];
    a.chat.model = "qwen4:35b-a3b".into();
    for (n, title) in ["Fix the sound after waking", "A very long title that says everything there is to say about the holiday in the mountains", "Recipe"].iter().cycle().take(40).enumerate() {
        a.chats.push(ChatInfo { id: format!("c{n}"), title: title.to_string(), pinned: n < 2, project: String::new(), updated: 0 });
    }
    for (n, p) in ["Garden", "The house renovation, second floor and the roof", "Work"].iter().enumerate() {
        a.projects.push(Project { id: format!("p{n}"), name: p.to_string(), color: n as u8, ..Default::default() });
    }
    a
}

fn talked(name: &str) -> App {
    let mut a = used(name);
    a.chat.id = "c0".into();
    for _ in 0..2 {
        a.chat.msgs.push(Turn { user: true, text: "My laptop won't wake up.\nWhat now?".into(), ..Default::default() });
        a.chat.msgs.push(Turn { text: ANSWER.into(), thinking: "The person wants steps.".into(), by: "A Model With A Very Long Name Instruct 7.6B".into(), files: vec!["Budget for the holiday in the mountains, second version.xlsx".into()], ..Default::default() });
    }
    a.reparse();
    a
}

/// A lesson being taken, long words and all, at the step that shows.
fn learning(name: &str, at: usize) -> App {
    use discovery_core::localai_lesson::{Kind, Lesson, Step, Stop};
    let mut a = used(name);
    let note = |w: &str| ai::ToolNote { name: "lesson".into(), words: w.into(), ..Default::default() };
    a.chat.msgs = vec![
        Turn { user: true, text: "Lesson 1: What everything is made of".into(), ..Default::default() },
        Turn { text: "\u{201c}What everything is made of\u{201d} is ready. It's made from [Atom](http://127.0.0.1:8089/content/w/Atom) in Wikipedia.".into(), tools: vec![note("Read Atom in Wikipedia"), note("Checked against the page: kept 5 parts, left out 1 it didn't back up")], ..Default::default() },
    ];
    a.reparse();
    let stop = |t: &str, q: &str, p: &str, done: bool| Stop { title: t.into(), question: q.into(), page: p.into(), book: "Wikipedia".into(), link: format!("/content/w/{p}"), done };
    let quote = "The atom is the basic particle of the chemical elements, and the chemical elements are distinguished from each other by the number of protons that are in their atoms.";
    let step = |kind, text: &str, options: &[&str], answer: &str| Step { kind, text: text.into(), quote: quote.into(), options: options.iter().map(|o| o.to_string()).collect(), answer: answer.into(), why: "Change the number of protons and you have a different element, whatever else stays the same.".into() };
    a.chat.lesson = Some(Box::new(Lesson {
        topic: "Chemistry".into(),
        stops: vec![stop("What everything is made of", "If you kept cutting a gold ring in half, when would it stop being gold?", "Atom", true), stop("Why atoms stick together", "What holds a glass of water together?", "Chemical bond", false), stop("Electronegativity and the uncomfortably long names of things", "Why does salt dissolve in water but not in oil, and what would have to change for it to do so?", "Solubility", false)],
        open: Some(0),
        steps: vec![
            step(Kind::Say, "Elements are told apart by one thing: how many protons sit in the middle of their atoms. Gold always has 79.", &[], ""),
            step(Kind::Choice, "What makes an atom gold and not silver?", &["How many neutrons it has", "How many protons it has", "How many electrons are on their way around it at the moment, which also depends on what it is bound to"], "How many protons it has"),
            step(Kind::Fill, "The atom is the basic ____ of the chemical elements.", &[], "particle"),
            step(Kind::Order, "What happens when salt dissolves?", &["Water pulls at the outside of the crystal", "Ions come loose one by one", "They spread out evenly through all the water there is"], ""),
        ],
        turns: vec![0, 1, 2, 3],
        at,
        ..Default::default()
    }));
    a
}

/// Lessons at every step, answered and not.
#[test]
fn a_lesson_looks_right() {
    use super::lesson::Do;
    let mut out = Vec::new();
    for at in 0..5 {
        look(&format!("lesson step {at}"), learning("look-lesson", at), &mut out);
    }
    let l = |d: Do| Msg::Lesson(d);
    look_after("lesson source", learning("look-lesson", 0), l(Do::Where), &mut out);
    look_after("lesson right", learning("look-lesson", 1), l(Do::Pick(1)), &mut out);
    look_after("lesson wrong", learning("look-lesson", 1), l(Do::Pick(2)), &mut out);
    look_after("lesson placing", learning("look-lesson", 3), l(Do::Place(2)), &mut out);
    look_after("lesson list", learning("look-lesson", 1), l(Do::List), &mut out);
    look_after("lesson mode", talked("look-lesson"), l(Do::Mode), &mut out);
    let mut a = learning("look-lesson", 2);
    let _ = a.update(l(Do::Type("molecule".into())));
    look_after("lesson typed wrong", a, l(Do::Check), &mut out);
    looks::none(out);
}

/// A recording that hears nothing, so no test ever listens to the room.
fn recorder(home: &Path) -> sound::Recorder {
    std::env::set_var("DISCOVERY_TEST_MICROPHONE_SOUND", "true");
    std::env::set_var("DISCOVERY_TEST_COMPUTER_SOUND", "true");
    sound::Recorder::start(home).unwrap()
}

fn look(name: &str, a: App, out: &mut Vec<String>) -> App {
    let mut c = looks::in_window(a, Size::new(1366.0, 700.0));
    for size in looks::sizes(6000.0) {
        looks::resize(&mut c, size);
        out.extend(looks::faults(&format!("Local AI {name}"), &c, size));
    }
    let _ = std::fs::remove_dir_all(&c.app.home);
    c.app
}

/// The same after something was pressed, the way the window itself does it:
/// only then does what opens beside the chat really open.
fn look_after(name: &str, a: App, m: Msg, out: &mut Vec<String>) {
    let mut c = looks::in_window(a, Size::new(1366.0, 700.0));
    let _ = c.update(cosmic::Action::App(m));
    std::thread::sleep(std::time::Duration::from_millis(300));
    for size in looks::sizes(6000.0) {
        looks::resize(&mut c, size);
        out.extend(looks::faults(&format!("Local AI {name}"), &c, size));
    }
    let _ = std::fs::remove_dir_all(&c.app.home);
}

/// Following an answer down means finding the chat by its name, also when it
/// has just taken the place of an empty one.
#[test]
fn the_chat_is_found_by_its_name() {
    let size = Size::new(1100.0, 760.0);
    let mut c = looks::in_window(used("look-name"), size);
    let mut cat = looks::Cat::new(1);
    assert!(!cat.finds(&c, size, "chat"));
    let b = talked("look-name-2");
    c.app.chat = b.chat.clone();
    c.app.reparse();
    assert!(cat.finds(&c, size, "chat"));
    for home in [&c.app.home, &b.home] {
        let _ = std::fs::remove_dir_all(home);
    }
}

/// Where the models are kept: before, asked, and on the way.
#[test]
fn where_models_are_kept_looks_right() {
    use super::place::{Place, PlaceMsg};
    use super::tests::{found, picked};
    use discovery_core::localai_place::Reinstall;
    let mut out = Vec::new();
    let go = |name: &str, steps: Vec<PlaceMsg>, out: &mut Vec<String>| {
        let mut a = used("look-place");
        a.pull_name = "Mistral 5".into();
        let _ = a.update(Msg::OpenSettingsAt(Tab::Models));
        for s in steps {
            let _ = a.update(Msg::Place(s));
        }
        look(name, a, out);
    };
    let kept = |shown: &str, reinstall| Place { shown: shown.into(), models: 7, bytes: 143_000_000_000, free: 812_000_000_000, reinstall: Some(reinstall), ..Default::default() };
    go("place usual", vec![PlaceMsg::Read(kept("/var/lib/ollama", Reinstall::Gone))], &mut out);
    go("place moved", vec![PlaceMsg::Read(kept("/mnt/Big/AI Models", Reinstall::Kept))], &mut out);
    go("place fresh", vec![PlaceMsg::Read(Place { models: 0, bytes: 0, others: vec![found(6)], left: Some(("/mnt/Old/Ollama".into(), 4_000_000_000)), ..kept("/var/lib/ollama", Reinstall::Gone) })], &mut out);
    go("place gone", vec![PlaceMsg::Read(Place { missing: Some("Your models are on the drive \u{201c}Big\u{201d}, which isn't connected. Connect it and they're back, or pick another folder below.".into()), ..kept("/mnt/Big/AI Models", Reinstall::Kept) })], &mut out);
    go("place ask", vec![PlaceMsg::Looked("/mnt/Big".into(), Ok(picked(5, 2, 900_000_000_000)))], &mut out);
    go("place full", vec![PlaceMsg::Looked("/mnt/Big".into(), Ok(picked(0, 7, 9_000_000_000)))], &mut out);
    go("place moving", vec![PlaceMsg::Looked("/mnt/Big".into(), Ok(picked(0, 7, u64::MAX))), PlaceMsg::Go, PlaceMsg::Progress(40_000_000_000, 140_000_000_000, "Copying".into())], &mut out);
    looks::none(out);
}

/// Forge's page in use: `busy` while code is saved and somebody signs in.
fn forge(name: &str, busy: bool) -> App {
    use discovery_core::localai_build::{Kind, Piece, Point, Project, Stage, State};
    use discovery_core::localai_code::{PhoneApp, Went};
    let mut a = used(name);
    let _ = a.update(Msg::OpenSettingsAt(Tab::Forge));
    let app = |id: &str, name: &str, kind, done: usize, of: usize| {
        let mut p = Project::default();
        (p.id, p.name, p.kind, p.stage, p.updated) = (id.into(), name.into(), kind, Stage::Going, 1_798_000_000);
        p.made = if done == of { "/home/x/App.html".into() } else { String::new() };
        p.pieces = (0..of).map(|n| Piece { n: n as u32 + 1, title: "A piece".into(), state: if n < done { State::Done } else { State::Todo }, ..Default::default() }).collect();
        p
    };
    let f = &mut a.forge;
    f.apps = vec![app("a", "Health Log", Kind::Desktop, 9, 9), app("b", "A Knitting Chart Reader With A Long Name", Kind::Native, 3, 14), app("c", "Lumen", Kind::Own, 2, 2)];
    f.open = Some("a".into());
    f.points = ["Today, with weight, water and sleep", "Charts over a week or a month with an average for each of them, and goals", "Before: also log my mood"].iter().enumerate().map(|(n, w)| Point { n: n as u32 + 1, words: w.to_string(), at: 1_798_000_000 + n as i64 * 900 }).collect();
    f.settings.github = "somebody".into();
    f.here = vec![("lumen".into(), 2), ("folio".into(), 0), ("an-app-with-a-long-name".into(), 0)];
    f.phone = vec![PhoneApp { name: "lumen".into(), package: "a.b".into(), cert: None, has_key: true }, PhoneApp { name: "an-app-with-a-long-name".into(), package: "a.c".into(), cert: None, has_key: false }];
    f.key = Some(("an-app-with-a-long-name".into(), "/home/x/a-key-file-with-quite-a-long-name.p12".into(), String::new()));
    f.went = vec![("folio".into(), Went::New), ("lumen".into(), Went::Beside("lumen (from GitHub)".into()))];
    if busy {
        f.saving = Some(("an-app-with-a-long-name, 7 of 14".into(), Default::default()));
        f.sign_in = Some("ABCD-1234".into());
        f.key.as_mut().unwrap().2 = "word".into();
        f.key_error = Some("This key opens, but it isn't the one an-app-with-a-long-name is signed with, so the phone would refuse an update made with it. Look for another file.".into());
        f.error = Some("GitHub couldn't be reached. Are you online?".into());
    }
    a
}

#[test]
fn forge_looks_right() {
    let mut out = Vec::new();
    look("forge", forge("look-forge", false), &mut out);
    look("forge busy", forge("look-forge", true), &mut out);
    looks::none(out);
}

/// Tidy movies: nothing yet, a list, a question, at work, and done.
#[test]
fn tidy_movies_looks_right() {
    use super::movies::MoviesMsg as M;
    use discovery_core::localai_movies as mv;
    let name = |t: &str, y| mv::Name { title: t.into(), year: y, ..Default::default() };
    let movie = |f: &str, n: mv::Name, sure: bool, why: &str| mv::Movie { path: format!("/m/{f}").into(), name: n, sure, why: why.into(), bytes: 1, ..Default::default() };
    let found = || {
        let mut unclear = movie("heat.mkv", name("Heat", None), false, "Which one is it?");
        unclear.maybe = vec![name("Heat", Some(1995)), name("Heat", Some(1986)), name("Heat", Some(1972))];
        mv::Found {
            movies: vec![
                movie("The.Matrix.1999.1080p.BluRay.x264-GROUP.mkv", name("The Matrix", Some(1999)), true, ""),
                movie("Dr.Strangelove.or.How.I.Learned.to.Stop.Worrying.and.Love.the.Bomb.1964.REMASTERED.2160p.UHD.BluRay.x265.10bit.HDR-GROUP.mkv", name("Dr. Strangelove or How I Learned to Stop Worrying and Love the Bomb", Some(1964)), true, ""),
                unclear,
                movie("Christmas 2023.mp4", name("Christmas", Some(2023)), false, "It may be another kind of video"),
            ],
            episodes: 12,
            ..Default::default()
        }
    };
    let mut out = Vec::new();
    let go = |what: &str, steps: Vec<M>, out: &mut Vec<String>| {
        let mut a = used("look-movies");
        std::fs::create_dir_all(a.home.join("Videos")).unwrap();
        let _ = a.update(Msg::Sheet(Sheet::Movies));
        for s in steps {
            let _ = a.update(Msg::Movies(s));
        }
        look_after(what, a, Msg::Focus(true), out);
    };
    let list = || vec![M::Found(1, Ok(found())), M::Inside(1, vec![])];
    let with = |more: Vec<M>| { let mut l = list(); l.extend(more); l };
    let done = mv::Report { id: "x".into(), renamed: 2, subtitles: 1, problems: vec![("Dr. Strangelove or How I Learned to Stop Worrying (1964)".into(), "No subtitles were found that surely fit.".into())], stopped: false };
    go("movies none", vec![M::Found(1, Ok(mv::Found::default()))], &mut out);
    go("movies list", list(), &mut out);
    go("movies key", with(vec![M::Online(true), M::Key("abcdefghijklmnopqrstuvwxyz".into())]), &mut out);
    go("movies name", with(vec![M::Edit("/m/heat.mkv".into())]), &mut out);
    go("movies working", with(vec![M::Go, M::Progress("Writing subtitles: Dr. Strangelove or How I Learned to Stop Worrying and Love the Bomb (1964)".into(), 0.4)]), &mut out);
    go("movies done", with(vec![M::Go, M::Done(done), M::Found(2, Ok(found())), M::Inside(2, vec![])]), &mut out);
    looks::none(out);
}

/// Every part and every menu, on a new computer and on one in use.
#[test]
fn every_part_looks_right() {
    let mut out = Vec::new();
    look("new", super::tests::app("look-new"), &mut out);
    let mut a = super::tests::app("look-no-models");
    a.models.clear();
    a.loaded = true;
    look("no models", a, &mut out);
    look("chat", talked("look-used"), &mut out);
    for (t, name, _) in TABS {
        let mut a = used("look-tab");
        let _ = a.update(Msg::OpenSettingsAt(t));
        look(&format!("Settings {name}"), a, &mut out);
    }
    for g in discovery_core::localai_tools::SWITCHES.iter().map(|t| t.0) {
        let mut a = used("look-tool");
        let _ = a.update(Msg::OpenSettingsAt(Tab::Tools));
        let _ = a.update(Msg::ToolPage(Some(g)));
        look(&format!("Settings tool {g}"), a, &mut out);
    }
    for (name, m) in [
        ("search", Msg::Sheet(Sheet::Search)),
        ("today", Msg::Sheet(Sheet::Today)),
        ("movies", Msg::Sheet(Sheet::Movies)),
        ("project", Msg::Sheet(Sheet::Project("p1".into()))),
        ("models menu", Msg::Popup(Popup::Model)),
        ("tools menu", Msg::Popup(Popup::Tools)),
        ("voice menu", Msg::Popup(Popup::Voice)),
        ("add menu", Msg::Popup(Popup::Add)),
        ("a tool off", Msg::ChatTool("search", false)),
        ("offline", Msg::PrefOffline(true)),
        ("ask other", Msg::Popup(Popup::AskOther)),
        ("chat menu", Msg::ChatMenu(Some("c1".into()))),
        ("research", Msg::Research),
        ("question", sure("Delete the project \u{201c}The house renovation, second floor and the roof\u{201d}?", "Its instructions and files are gone for good.", "Delete", Msg::ProjDelete)),
        ("big download", Msg::Pull("mistral-5-nano:95b-a7b".into())),
        ("a name", Msg::PullName("hf.co/someone/A-Model-With-A-Very-Long-Name:Q4".into())),
        ("adding online models", Msg::AddOnline),
    ] {
        look_after(name, talked("look-open"), m, &mut out);
    }
    looks::none(out);
}

/// With only a keyboard: Tab goes through every page, and what it is on can
/// always be seen; in a menu the arrows go through it and come round again.
#[test]
fn the_keyboard_gets_everywhere() {
    use cosmic::iced::advanced::widget::operation::focusable::focus_next;
    let size = Size::new(910.0, 480.0);
    let mut out = Vec::new();
    for (t, name, _) in TABS {
        let mut a = used("look-keys");
        let _ = a.update(Msg::OpenSettingsAt(t));
        let c = looks::in_window(a, size);
        let (mut cache, mut seen) = (Default::default(), Vec::new());
        for _ in 0..200 {
            let (next, at) = looks::act(&c, size, cache, vec![Box::new(focus_next::<()>()), Box::new(keys::Show::default())]);
            cache = next;
            let Some((b, shown)) = at else { continue };
            if !shown {
                out.push(format!("Settings {name}: Tab goes to something out of sight at {b:?}"));
            }
            // Round once.
            if seen.first() == Some(&b) {
                break;
            }
            seen.push(b);
        }
        assert!(seen.len() > TABS.len(), "Settings {name}: Tab reaches only {}", seen.len());
        let _ = std::fs::remove_dir_all(&c.app.home);
    }
    for (name, m) in [("models", Msg::Popup(Popup::Model)), ("tools", Msg::Popup(Popup::Tools)), ("voice", Msg::Popup(Popup::Voice)), ("add", Msg::Popup(Popup::Add)), ("chat", Msg::ChatMenu(Some("c1".into())))] {
        let mut a = talked("look-keys-menu");
        let _ = a.update(m);
        let c = looks::in_window(a, size);
        let (mut cache, mut seen) = (Default::default(), Vec::<iced::Rectangle>::new());
        for _ in 0..60 {
            let (next, at) = looks::act(&c, size, cache, vec![Box::new(keys::walking(true))]);
            cache = next;
            let Some((b, shown)) = at else { panic!("{name} menu: the arrows reach nothing") };
            if !shown {
                out.push(format!("{name} menu: the arrows go out of sight at {b:?}"));
            }
            if seen.first() == Some(&b) {
                break;
            }
            seen.push(b);
        }
        assert!((3..60).contains(&seen.len()), "{name} menu: {} parts", seen.len());
        let _ = std::fs::remove_dir_all(&c.app.home);
    }
    looks::none(out);
}

/// A short chat: two questions, two answers.
fn short(name: &str) -> App {
    let mut a = used(name);
    a.chat.id = "c0".into();
    for n in ["one", "two"] {
        a.chat.msgs.push(Turn { user: true, text: format!("Question {n}"), ..Default::default() });
        a.chat.msgs.push(Turn { text: format!("Answer {n}"), ..Default::default() });
    }
    // A card with a button of the same kind, always drawn.
    a.chat.skill_offer = true;
    a.reparse();
    a
}

/// The buttons under a message are seen while it is pointed at, with the
/// mouse, the keyboard or a finger, and nothing moves when they come and go.
#[test]
fn a_message_shows_its_buttons_when_pointed_at() {
    use cosmic::iced::advanced::widget::operation::focusable::focus_next;
    use cosmic::iced::{mouse, touch, Event, Point};
    let c = looks::in_window(short("look-near"), Size::new(1100.0, 760.0));
    let mut w = looks::Seen::new(Size::new(1100.0, 760.0));
    let away = mouse::Cursor::Unavailable;
    // Where no font is installed (the ISO is built there) words aren't drawn.
    let (_, other) = w.after(&c, &[], away, None, "Not now");
    if !w.drawn(other[0]) {
        return;
    }
    let (_, copies) = w.after(&c, &[], away, None, "Copy");
    assert_eq!(copies.len(), 4);
    let seen = |w: &looks::Seen| copies.iter().map(|b| w.drawn(*b)).collect::<Vec<_>>();
    assert_eq!(seen(&w), [false; 4]);
    // The mouse on each message, well away from the buttons themselves.
    for (n, b) in copies.iter().enumerate() {
        let p = Point::new(550.0, b.y - 18.0);
        let (_, now) = w.after(&c, &[Event::Mouse(mouse::Event::CursorMoved { position: p })], mouse::Cursor::Available(p), None, "Copy");
        assert_eq!(now, copies, "something moved");
        assert_eq!(seen(&w), [0, 1, 2, 3].map(|x| x == n));
    }
    let _ = w.after(&c, &[Event::Mouse(mouse::Event::CursorLeft)], away, None, "Copy");
    assert_eq!(seen(&w), [false; 4]);
    // Tab reaches every message in turn.
    let mut order = Vec::new();
    for _ in 0..150 {
        let _ = w.after(&c, &[], away, Some(Box::new(focus_next::<()>())), "Copy");
        let on: Vec<usize> = seen(&w).iter().enumerate().filter(|x| *x.1).map(|x| x.0).collect();
        assert!(on.len() < 2);
        order.extend(on);
    }
    order.dedup();
    assert!(order.starts_with(&[0, 1, 2, 3]), "Tab went {order:?}");
    // The first tap brings them, the second one presses.
    let mut w = looks::Seen::new(w.size);
    let _ = w.after(&c, &[], away, None, "Copy");
    let p = copies[1].center();
    let tap = [Event::Touch(touch::Event::FingerPressed { id: touch::Finger(0), position: p }), Event::Touch(touch::Event::FingerLifted { id: touch::Finger(0), position: p })];
    for pressed in [false, true] {
        let (msgs, _) = w.after(&c, &tap, mouse::Cursor::Available(p), None, "Copy");
        assert_eq!(seen(&w), [false, true, false, false]);
        assert_eq!(msgs.iter().any(|m| matches!(m, cosmic::Action::App(Msg::CopyTurn(1)))), pressed);
    }
    let _ = std::fs::remove_dir_all(&c.app.home);
}

/// An answer that was cut off keeps the way to go on in sight.
#[test]
fn an_answer_that_stopped_keeps_its_buttons() {
    let mut a = short("look-stay");
    a.chat.msgs[3].stopped = true;
    let c = looks::in_window(a, Size::new(1100.0, 760.0));
    let mut w = looks::Seen::new(Size::new(1100.0, 760.0));
    let away = iced::mouse::Cursor::Unavailable;
    let (_, other) = w.after(&c, &[], away, None, "Not now");
    let fonts = w.drawn(other[0]);
    let (_, on) = w.after(&c, &[], away, None, "Continue");
    assert_eq!(w.drawn(on[0]), fonts);
    let _ = std::fs::remove_dir_all(&c.app.home);
}

/// Six ways to begin, and the menu that has the model and the effort.
#[test]
fn starters_get_their_job_ready() {
    let mut a = used("look-start");
    let _ = a.update(Msg::Start(Start::Computer));
    assert_eq!(a.draft.text().trim_end_matches('\n'), "Use my computer to ");
    // Pressed twice it doesn't say it twice, and typed words stay.
    let _ = a.update(Msg::Start(Start::Computer));
    assert_eq!(a.draft.text().matches("Use my").count(), 1);
    a.draft = text_editor::Content::with_text("Dear Sam");
    let _ = a.update(Msg::Start(Start::Writing));
    assert!(a.draft.text().starts_with("Fix the spelling") && a.draft.text().trim_end().ends_with("Dear Sam"));
    for _ in 0..2 {
        let _ = a.update(Msg::Start(Start::Research));
        assert!(a.chat.research);
    }
    let _ = a.update(Msg::Start(Start::Daily));
    assert_eq!(a.tab, Tab::Schedules);
    assert_eq!(a.plan_form.as_ref().map(|f| f.days.len()), Some(7));
    let _ = std::fs::remove_dir_all(&a.home);
}

/// The top says nothing on a usual day, and what is out of the ordinary.
#[test]
fn the_top_is_quiet_until_something_is_unusual() {
    let size = Size::new(1366.0, 760.0);
    let mut c = looks::in_window(used("look-quiet"), size);
    let mut w = looks::Seen::new(size);
    let mut has = |c: &cosmic::app::cosmic::Cosmic<App>, words: &str| !w.after(c, &[], iced::mouse::Cursor::Unavailable, None, words).1.is_empty();
    assert!(!["Online", "On this computer", "Offline only", "Private"].iter().any(|x| has(&c, x)));
    c.app.chat.tools_off = vec!["memory".into()];
    assert!(has(&c, "1 tool off"));
    c.app.models[0].online = true;
    assert!(has(&c, "Online"));
    c.app.models[0].online = false;
    // What the + has goes once it is picked, and Research stays in sight.
    assert!(!has(&c, "Research"));
    let _ = c.app.update(Msg::Popup(Popup::Add));
    let _ = c.app.update(Msg::Research);
    assert!(c.app.popup == Popup::None && has(&c, "Research"));
    let _ = c.app.update(Msg::PrefOffline(true));
    assert!(has(&c, "Offline only"));
    let _ = std::fs::remove_dir_all(&c.app.home);
}

#[test]
fn the_model_menu_has_the_effort() {
    let size = Size::new(1100.0, 760.0);
    let mut c = looks::in_window(used("look-effort"), size);
    let _ = c.app.update(Msg::Popup(Popup::Model));
    let mut w = looks::Seen::new(size);
    let _ = w.after(&c, &[], iced::mouse::Cursor::Unavailable, None, "");
    let mut has = |c: &cosmic::app::cosmic::Cosmic<App>, words: &str| w.after(c, &[], iced::mouse::Cursor::Unavailable, None, words).1.len();
    assert_eq!((has(&c, "How hard it thinks"), has(&c, "Think hard")), (1, 1));
    // The menu stays, so its line can be read, and the header says it too.
    let _ = c.app.update(Msg::PickEffort(EFFORTS[2]));
    assert!(c.app.popup == Popup::Model && c.app.chat.effort == 2);
    assert_eq!(has(&c, "Think hard"), 2);
    // A model that can't think has nothing to choose.
    c.app.chat.model = c.app.models[1].id.clone();
    assert_eq!((has(&c, "How hard it thinks"), has(&c, "Think hard")), (0, 0));
    let _ = std::fs::remove_dir_all(&c.app.home);
}

/// What is new in 5.150, held against the same chat without it.
#[test]
fn using_the_computer_looks_right() {
    let mut before = Vec::new();
    // What these screens had to say before any of this.
    let mut plain = talked("look-chat-2");
    plain = look("computer", plain, &mut before);
    plain.prefs.computer = true;
    plain = look("computer", plain, &mut before);
    plain.sheet = Sheet::Settings;
    look("computer", plain, &mut before);
    let known: HashSet<String> = before.into_iter().collect();
    let mut out = Vec::new();
    let mut a = talked("look-computer");
    a.offer_computer = true;
    a = look("computer", a, &mut out);
    a.offer_computer = false;
    a.prefs.computer = true;
    let step = pc::Step { action: "click".into(), target: "the Send button of the message to the whole neighborhood".into(), app: "Thunderbird".into(), ..Default::default() };
    for s in [
        pc::Session { task: "Write to the neighbors".into(), waiting: Some(step), ..Default::default() },
        pc::Session { task: "Write to the neighbors".into(), paused: true, ..Default::default() },
        pc::Session { task: "Write to the neighbors, then put the date in the calendar and tell me when it is".into(), to_start: true, ..Default::default() },
    ] {
        a.computer = Some(s);
        a = look("computer", a, &mut out);
    }
    a.computer = None;
    a.sheet = Sheet::Settings;
    a.tool_page = Some("computer");
    look("computer", a, &mut out);
    out.retain(|f| !known.contains(f));
    looks::none(out);
}

#[test]
fn recording_looks_right() {
    let mut before = Vec::new();
    look("", talked("look-chat"), &mut before);
    let known: HashSet<String> = before.into_iter().collect();
    let mut out = Vec::new();
    let mut a = talked("look-recording");
    a.recording = Some(recorder(&a.home));
    a = look("", a, &mut out);
    a.recording_trouble = Some(discovery_core::mic::Problem::Unplugged.what());
    a.recording_sure = true;
    a = look("", a, &mut out);
    a.recording = None;
    a.recording_kept = true;
    a = look("", a, &mut out);
    a.recording_kept = false;
    a.recorded = Some(Box::new(Chat::new("", "", 1)));
    a = look("", a, &mut out);
    a.recorded = None;
    a.chat.msgs[2].attachments = vec![ai::Attachment { name: "Recording, Thursday 24 December, 2:05 PM.mp3".into(), path: "/x/r.mp3".into(), image: false }];
    a.chat.msgs[3].text = "## In short\n\nThe hall is free.\n\n## To do\n\n- **Sam**: call the bank\n- **You**: pick up the boxes before five".into();
    a.reparse();
    a = look("", a, &mut out);
    a.pending = ["Lease agreement for the flat above the bakery.pdf", "Photo.jpg"].map(|n| ai::Attachment { name: n.into(), path: format!("/x/{n}"), image: n.ends_with("jpg") }).into();
    a = look("", a, &mut out);
    a.pending = vec![ai::Attachment { name: "Call.mp3".into(), path: "/x/Call.mp3".into(), image: false }];
    look("", a, &mut out);
    out.retain(|f| !known.contains(f));
    looks::none(out);
}

/// What is new in 5.151: the skill card in a chat, and Schedules.
#[test]
fn skills_and_schedules_look_right() {
    let mut before = Vec::new();
    look("", talked("look-chat-2"), &mut before);
    let known: HashSet<String> = before.into_iter().collect();
    let mut out = Vec::new();
    let mut a = talked("look-skill");
    a.chat.skill_offer = true;
    a = look("skill offer", a, &mut out);
    a.skill_writing = Some(a.chat.id.clone());
    a = look("skill offer", a, &mut out);
    a.skill_writing = None;
    a.skill_draft = Some((a.chat.id.clone(), sk::Draft { name: "Compare bills".into(), when: "When I ask which bill went up, or why".into(), steps: "1. Find both bills.\n2. Compare them line by line.".into() }));
    look("skill offer", a, &mut out);
    out.retain(|f| !known.contains(&f.replace("skill offer", "")));
    let mut a = talked("look-skill-form");
    a.chat.skill_offer = true;
    a.skill_draft = Some((a.chat.id.clone(), sk::Draft { name: "Compare bills".into(), when: "When I ask which bill went up, or why".into(), steps: "1. Find both bills.\n2. Compare them line by line.".into() }));
    let _ = a.update(Msg::SkillLook);
    look("skill form", a, &mut out);
    let mut a = used("look-shown");
    let k = sk::save(&a.home, "Monthly report", "When I ask for my monthly report", "1. Open Files.").unwrap();
    show::looked_over(&a.home, &k).unwrap();
    let _ = a.update(Msg::OpenSettingsAt(Tab::Skills));
    a.showing = Some(Showing { over: Default::default(), stop: Default::default(), writing: true, words: "Looking at what you did, 3 of 12".into() });
    a = look("shown skills", a, &mut out);
    let _ = a.update(Msg::ShowWritten(Ok(sk::Draft { name: "Job in Files".into(), when: "When I ask for it".into(), steps: "1. Open Files.\n2. Type the month (this time it was March).".into() })));
    look("shown form", a, &mut out);
    let mut a = used("look-schedules");
    let _ = a.update(Msg::OpenSettingsAt(Tab::Schedules));
    a = look("no schedules", a, &mut out);
    for (n, w) in [jobs::When { time: 1020, days: vec![4], every_other: Some(0), ..Default::default() }, jobs::When { time: 485, days: vec![0, 1, 2, 4], ..Default::default() }, jobs::When { time: 720, month_day: 31, ..Default::default() }].into_iter().enumerate() {
        let name = ["Weekly review", "The news about the things I follow, in a few short lines", "Bills"][n];
        jobs::save(&a.home, "", name, "Do it", w, "").unwrap();
    }
    // look() clears the home after itself: the list is read while it draws.
    let list = std::fs::read(ai::data_dir(&a.home).join("schedules.json")).unwrap();
    a = look("schedules", a, &mut out);
    std::fs::create_dir_all(ai::data_dir(&a.home)).unwrap();
    std::fs::write(ai::data_dir(&a.home).join("schedules.json"), list).unwrap();
    for kind in [Repeat::Week, Repeat::OtherWeek, Repeat::Month, Repeat::Once] {
        let _ = a.update(Msg::PlanNew);
        let _ = a.update(Msg::PlanKind(kind));
        let _ = a.update(Msg::PlanDays(vec![4]));
        let _ = a.update(Msg::PlanTime("5 PM".into()));
        a = look("schedule form", a, &mut out);
    }
    looks::none(out);
}

/// What is new in 5.161: the drop folder, off, on, and with a list.
#[test]
fn the_drop_folder_looks_right() {
    let mut out = Vec::new();
    let mut a = used("look-drop");
    let _ = a.update(Msg::OpenSettingsAt(Tab::Drop));
    a = look("drop folder off", a, &mut out);
    let fill = |a: &App| {
        drop::switch(&a.home, true).unwrap();
        let e = |name: &str, state: drop::State, words: &str| drop::Entry { name: name.into(), at: 1, state, words: words.into(), place: a.home.clone() };
        let list = [
            e("Meeting with the roofers about the flat above the bakery, second part.m4a", drop::State::Done, "Its notes and every word are ready"),
            e("Voice memo.mp3", drop::State::Waiting, "To hear a recording, Local AI needs its voice. Get it in Settings \u{203a} Voice; the file is done after that."),
            e("holiday.zip", drop::State::NotDone, "A .zip file fits no job that is on."),
        ];
        let f = ai::data_dir(&a.home).join("drop.json");
        std::fs::write(f, serde_json::json!({ "on": true, "list": list }).to_string()).unwrap();
    };
    fill(&a);
    look("drop folder", a, &mut out);
    looks::none(out);
}

/// Thousands of random presses in every part: nothing may crash,
/// and Esc always leads back to the chat (`looks::Cat`).
#[test]
#[ignore = "run by itself: tests/run-all.sh"]
fn pressing_everything_in_local_ai() {
    let dir = looks::somewhere_safe("localai");
    let mut out = Vec::new();
    let starts: Vec<Option<Msg>> = [None, Some(Msg::RecordKeep), Some(Msg::Sheet(Sheet::Search)), Some(Msg::Sheet(Sheet::Today)), Some(Msg::Sheet(Sheet::Movies)), Some(Msg::Sheet(Sheet::Project("p1".into())))]
        .into_iter()
        .chain(TABS.iter().map(|t| Some(Msg::OpenSettingsAt(t.0))))
        .collect();
    for seed in 0..looks::rounds(2) {
        for (n, start) in starts.iter().enumerate() {
            let mut cat = looks::Cat::new(seed * 1000 + n as u64);
            let size = [Size::new(1366.0, 700.0), Size::new(910.0, 480.0), Size::new(400.0, 620.0)][cat.dice.roll(3)];
            // Forge with apps in it, and a paused download under Models.
            let mut of = if matches!(start, Some(Msg::OpenSettingsAt(Tab::Forge))) { forge("pressing", seed % 2 == 1) } else { talked("pressing") };
            of.halves = vec![ai::Half { id: "gemma4:12b".into(), done: 3_100_000_000, total: 9_000_000_000, files: Vec::new() }];
            let mut c = looks::in_window(of, size);
            let tell = |c: &mut cosmic::app::cosmic::Cosmic<App>, m: Msg| {
                let _ = c.update(cosmic::Action::App(m));
            };
            if matches!(start, Some(Msg::RecordKeep)) {
                c.app.recording = Some(recorder(&c.app.home));
            }
            if let Some(m) = start {
                tell(&mut c, m.clone());
            }
            let mut last = std::collections::VecDeque::new();
            for _ in 0..40 {
                for m in cat.press(&c, size) {
                    last.push_back(match &m {
                        cosmic::Action::App(m) => format!("{m:?}").chars().take(80).collect::<String>(),
                        _ => "a button of COSMIC's own".into(),
                    });
                    if last.len() > 6 {
                        last.pop_front();
                    }
                    looks::doing(&format!("Local AI, start {n}, seed {seed}: {last:?}"));
                    let _ = c.update(m);
                }
            }
            for _ in 0..6 {
                tell(&mut c, Msg::Escape);
            }
            let a = &c.app;
            if a.sheet != Sheet::None || a.popup != Popup::None || a.editing.is_some() || a.chat_menu.is_some() {
                out.push(format!("Esc does not lead back to the chat from {:?} {:?} after {last:?}", a.sheet, a.popup));
            }
            let _ = std::fs::remove_dir_all(&a.home);
        }
    }
    let _ = std::fs::remove_dir_all(dir);
    looks::none(out);
}


/// Pictures of every screen the way the person's own desktop draws it:
/// DRAW=folder, and a HOME that has the shipped look in it. ONLY=word draws
/// just the screens with that word in their name.
#[test]
#[ignore = "pictures"]
fn draw_every_screen() {
    let out = std::path::PathBuf::from(std::env::var("DRAW").unwrap());
    let only = std::env::var("ONLY").unwrap_or_default();
    std::fs::create_dir_all(&out).unwrap();
    type Make = Box<dyn Fn() -> App>;
    let mut all: Vec<(String, Make, Option<Msg>)> = vec![
        ("new".into(), Box::new(|| super::tests::app("draw")), None),
        ("empty".into(), Box::new(|| used("draw")), None),
        ("nomodels".into(), Box::new(|| { let mut a = super::tests::app("draw"); a.models.clear(); a.loaded = true; a }), None),
        ("chat".into(), Box::new(|| talked("draw")), None),
        ("at-chat".into(), Box::new(|| talked("draw")), None),
        ("quick-model".into(), Box::new(|| { let mut a = used("draw"); a.chat.model = a.models[1].id.clone(); a }), Some(Msg::Popup(Popup::Model))),
        ("odd".into(), Box::new(|| { let mut a = used("draw"); a.models[0].online = true; a.chat.research = true; a.chat.tools_off = vec!["memory".into(), "weather".into()]; a }), None),
        ("private".into(), Box::new(|| used("draw")), Some(Msg::TempChat)),
        ("inproject".into(), Box::new(|| used("draw")), Some(Msg::OpenProject("p1".into()))),
    ];
    for (n, d) in [("say", None), ("ask", None), ("gap", None), ("order", None), ("end", None)].into_iter().enumerate().map(|(n, x): (usize, (&str, Option<Msg>))| ((n, x.0), x.1)) {
        all.push((format!("lesson-{}", n.1), Box::new(move || learning("draw", n.0)), d));
    }
    {
        use super::lesson::Do;
        all.push(("lesson-source".into(), Box::new(|| learning("draw", 0)), Some(Msg::Lesson(Do::Where))));
        all.push(("lesson-right".into(), Box::new(|| learning("draw", 1)), Some(Msg::Lesson(Do::Pick(1)))));
        all.push(("lesson-wrong".into(), Box::new(|| learning("draw", 1)), Some(Msg::Lesson(Do::Pick(0)))));
        all.push(("lesson-list".into(), Box::new(|| learning("draw", 1)), Some(Msg::Lesson(Do::List))));
        all.push(("lesson-mode".into(), Box::new(|| used("draw")), Some(Msg::Lesson(Do::Mode))));
    }
    for (t, name, _) in TABS {
        all.push((format!("set-{name}"), Box::new(|| used("draw")), Some(Msg::OpenSettingsAt(t))));
    }
    all.push(("drop-used".into(), Box::new(|| {
        let mut a = used("draw");
        drop::switch(&a.home, true).unwrap();
        let e = |name: &str, state: drop::State, words: &str| drop::Entry { name: name.into(), at: 1, state, words: words.into(), place: a.home.clone() };
        let list = [e("holiday.zip", drop::State::NotDone, "A .zip file fits no job that is on."), e("Team meeting.m4a", drop::State::Done, "Its notes and every word are ready")];
        std::fs::write(ai::data_dir(&a.home).join("drop.json"), serde_json::json!({ "on": true, "list": list }).to_string()).unwrap();
        let _ = a.update(Msg::OpenSettingsAt(Tab::Drop));
        a
    }), None));
    // The model library on a computer with a 16 GB card, in its states.
    let lib = |set: fn(&mut App)| -> Make {
        Box::new(move || {
            let mut a = used("draw");
            (a.room, a.run_room) = (16_000_000_000, 90_000_000_000);
            let _ = a.update(Msg::OpenSettingsAt(Tab::Models));
            set(&mut a);
            a
        })
    };
    let getting = |a: &mut App| a.pulling = Some(("gemma4:12b".into(), 3_100_000_000, 9_000_000_000, Default::default()));
    all.push(("lib-usual".into(), lib(|_| {}), None));
    all.push(("lib-getting".into(), lib(getting), Some(Msg::ModelOpen("qwen4:35b-a3b".into()))));
    let paused = |a: &mut App| a.halves = vec![ai::Half { id: "gemma4:12b".into(), done: 3_100_000_000, total: 9_000_000_000, files: Vec::new() }, ai::Half { id: "hf.co/someone/A-Model-With-A-Very-Long-Name:Q4".into(), ..Default::default() }];
    all.push(("lib-paused".into(), lib(paused), None));
    all.push(("lib-ask".into(), lib(|_| {}), Some(Msg::Pull("mistral-5-nano:95b-a7b".into()))));
    all.push(("lib-name".into(), lib(|_| {}), Some(Msg::PullName("phi9:14b".into()))));
    all.push(("lib-found".into(), lib(|_| {}), Some(Msg::PullName("gemma".into()))));
    all.push(("lib-online".into(), lib(|_| {}), Some(Msg::AddOnline)));
    all.push(("lib-note".into(), lib(|_| {}), Some(Msg::Note("There isn't room for this model: it needs about 53 GB and the drive has 40 GB free. Remove a model you don't use, or make room, then try again.".into()))));
    for g in discovery_core::localai_tools::SWITCHES.iter().map(|t| t.0) {
        all.push((format!("tool-{g}"), Box::new(move || { let mut a = used("draw"); let _ = a.update(Msg::OpenSettingsAt(Tab::Tools)); a }), Some(Msg::ToolPage(Some(g)))));
    }
    // A kit's card: on its way, being made ready, and with only that left.
    let kit = |set: fn(&mut App)| -> Make {
        Box::new(move || {
            let mut a = used("draw");
            let _ = a.update(Msg::OpenSettingsAt(Tab::Forge));
            set(&mut a);
            a
        })
    };
    all.push(("kit-getting".into(), kit(|a| a.addon = Some(("rust", 120_000_000, 290_000_000, Default::default()))), None));
    all.push(("kit-making".into(), kit(|a| a.addon = Some(("rust", 290_000_000, 290_000_000, Default::default()))), None));
    all.push(("kit-begun".into(), kit(|a| {
        for p in discovery_core::localai_addons::kit("rust").unwrap().parts {
            let n = p.url.rsplit('/').next().unwrap().to_string();
            let into = match p.unpack { discovery_core::localai_addons::Unpack::Merge { into, .. } => into, _ => unreachable!() };
            let d = discovery_core::localai_addons::dir(&a.home, "rust").join(".got");
            std::fs::create_dir_all(&d).unwrap();
            if into != "app" { std::fs::write(d.join(format!("{into}@{n}")), b"").unwrap(); }
        }
    }), None));
    all.push(("forge-used".into(), Box::new(|| forge("draw", false)), None));
    all.push(("forge-busy".into(), Box::new(|| forge("draw", true)), None));
    for (name, m) in [
        ("search", Msg::Sheet(Sheet::Search)), ("today", Msg::Sheet(Sheet::Today)), ("project", Msg::Sheet(Sheet::Project("p1".into()))),
        ("m-model", Msg::Popup(Popup::Model)), ("m-add", Msg::Popup(Popup::Add)), ("m-tools", Msg::Popup(Popup::Tools)), ("m-voice", Msg::Popup(Popup::Voice)), ("m-other", Msg::Popup(Popup::AskOther)),
        ("m-chat", Msg::ChatMenu(Some("c1".into()))), ("research", Msg::Research), ("edit", Msg::EditStart(0)), ("rename", Msg::RenameStart("c1".into())), ("sure", sure("Delete the project \u{201c}Garden\u{201d}?", "Its instructions and files are gone for good. Its chats stay in the list.", "Delete", Msg::ProjDelete)), ("note", Msg::Note("The answer was copied.".into())),
    ] {
        all.push((name.into(), Box::new(|| talked("draw")), Some(m)));
    }
    let shown = || { let mut a = used("draw"); let k = sk::save(&a.home, "Monthly report", "When I ask for my monthly report", "1. Open Files.").unwrap(); show::looked_over(&a.home, &k).unwrap(); let _ = a.update(Msg::OpenSettingsAt(Tab::Skills)); a };
    all.push(("shown-list".into(), Box::new(shown), None));
    all.push(("shown-writing".into(), Box::new(move || { let mut a = shown(); a.showing = Some(Showing { over: Default::default(), stop: Default::default(), writing: true, words: "Looking at what you did, 3 of 12".into() }); a }), None));
    all.push(("shown-form".into(), Box::new(move || { let mut a = shown(); a.showing = Some(Showing { over: Default::default(), stop: Default::default(), writing: true, words: String::new() }); a }), Some(Msg::ShowWritten(Ok(sk::Draft { name: "Household costs".into(), when: "When I ask to add this month to the household costs".into(), steps: "1. Open Firefox and type the month (this time it was December 2026) into the box Month.\n2. Click Download statement.\n3. Open Calc and click Insert row.\n4. Type the month, the rent and the food into the new row (this time it was December, 900 and 431).\n5. Click Save.".into() })))));
    // PART=2/4 draws every fourth screen, to share the work between several runs.
    let (part, of) = std::env::var("PART").ok().and_then(|p| p.split_once('/').map(|(a, b)| (a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap()))).unwrap_or((0, 1));
    for (_, (name, make, then)) in all.iter().filter(|x| x.0.contains(&only)).enumerate().filter(|(n, _)| n % of == part) {
        for (w, h, scale, light) in [(1366.0, 860.0, 1.0, false), (1366.0, 860.0, 1.0, true), (1100.0, 760.0, 1.0, false), (683.0, 700.0, 1.0, false), (400.0, 700.0, 1.4, false)] {
            let mut a = make();
            a.prefs.text_scale = scale;
            ui::set_text_size(scale);
            let at = if name.starts_with("at-") { iced::mouse::Cursor::Available(iced::Point::new(w * 0.6, 160.0)) } else { iced::mouse::Cursor::Unavailable };
            looks::draw(a, then.clone(), Size::new(w, h), 1.0, light, at, &out.join(format!("{}-{w}-{}.png", name.replace(' ', "_"), if light { "light" } else { "dark" })));
        }
    }
    ui::set_text_size(1.0);
}
