//! What Local AI does, without a window.
use super::*;
use discovery_core::localai_place::{Found, Look, Reinstall};

/// The window with everything open in it.
fn whole(a: &App) {
    let _ = cosmic::ApplicationExt::view_main(a);
    let _ = a.drawer();
}

pub(super) fn app(name: &str) -> App {
    let (mut a, _) = App::new();
    a.home = std::env::temp_dir().join(format!("discovery-localai-ui-{name}-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&a.home);
    a.models = vec![Model { id: "m:7b".into(), name: "M".into(), size: "7B".into(), think: true, tools: true, bytes: 4 << 30, ..Default::default() }];
    a.chat.model = "m:7b".into();
    a
}

#[test]
fn missing_local_model_requires_explicit_online_confirmation() {
    let mut a = app("online-choice");
    a.prefs.offline = false;
    a.chat.msgs.push(Turn { user: true, text: "local".into(), ..Default::default() });
    a.prefs.default_model = "remote".into();
    let _ = a.update(Msg::Loaded(vec![Model { id: "remote".into(), online: true, ..Default::default() }]));
    assert!(!a.can_ask());
    let pick = Pick { id: "remote".into(), label: "Claude".into() };
    let _ = a.update(Msg::PickModel(pick.clone()));
    assert!(!a.can_ask());
    let _ = a.update(Msg::ConfirmOnline("other".into(), pick.id.clone()));
    assert!(!a.can_ask());
    let _ = a.update(Msg::PickModel(pick.clone()));
    let _ = a.update(Msg::ConfirmOnline(a.chat.id.clone(), pick.id));
    assert!(a.can_ask());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn model_refreshes_coalesce_while_busy() {
    let mut a = app("refresh-busy");
    a.scanning = true;
    a.loaded = true;
    a.models.clear();
    a.model_looks = 3;
    let _ = a.update(Msg::Tick);
    assert!(!a.scan_again);
    let _ = a.load_models();
    let _ = a.load_models();
    assert!(a.scan_again && a.scanning);
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn links_in_answers_open_pages_not_files() {
    assert!(link_opens("https://a.org") && link_opens("HTTP://127.0.0.1:8080/x") && link_opens("obsidian://open?vault=v"));
    assert!(!link_opens("file:///usr/share/applications/x.desktop") && !link_opens("steam://run/1") && !link_opens("javascript:alert(1)"));
}

#[test]
fn code_is_extracted_only_for_the_requested_copy() {
    let items = md_parse(&Turn { text: "```\nhello\n```".into(), ..Default::default() });
    assert_eq!(code_text(&items, 0, CODE_KEYS + 1).as_deref(), Some("hello"));
    assert!(code_text(&items, 0, CODE_KEYS + 2).is_none());
}

#[test]
fn timer_snapshot_expires_and_preserves_stopwatch() {
    let mut a = app("timer-snapshot");
    a.timers = vec![extras::Timer::default(), extras::Timer { id: "stopwatch".into(), ..Default::default() }];
    let _ = a.update(Msg::Tick);
    assert_eq!(a.timers.len(), 1);
    assert_eq!(a.timers[0].id, "stopwatch");
    let _ = a.update(Msg::TimersChanged);
    assert!(a.timers.is_empty());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn late_attachment_cannot_cross_chats() {
    let mut a = app("copy-epoch");
    let epoch = a.attachment_epoch;
    a.copying = Some(epoch);
    a.draft = text_editor::Content::with_text("hold");
    let _ = a.update(Msg::Send);
    assert!(a.chat.msgs.is_empty());
    let f = a.home.join("old.txt");
    std::fs::write(&f, "old").unwrap();
    let _ = a.update(Msg::NewChat);
    let file = ai::Attachment { path: f.display().to_string(), ..Default::default() };
    let _ = a.update(Msg::CopiedFiles(epoch, vec![file], vec![]));
    assert!(!f.exists() && a.pending.is_empty());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn viewport_preserves_unknown_and_nearby_rows() {
    assert!(!outside_chat(0.0, 0.0, 4000.0, 600.0));
    assert!(!outside_chat(2000.0, 1300.0, 4000.0, 600.0));
    assert!(outside_chat(0.0, 400.0, 4000.0, 600.0));
    assert!(outside_chat(4900.0, 100.0, 4000.0, 600.0));
    let mut a = app("viewport");
    a.chat.msgs = vec![Turn::default(); 80];
    a.row_heights.get_mut().resize(80, 100.0);
    let _ = a.messages_view();
    let _ = a.update(Msg::ToggleSide);
    assert!(a.row_heights.borrow().is_empty());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn only_an_answer_is_tried_again() {
    let mut a = app("retry-report");
    a.chat.id = "retry-report".into();
    a.chat.msgs = vec![Turn { user: true, text: "move it".into(), ..Default::default() }, Turn { text: "Here is the plan".into(), ..Default::default() }];
    assert!(a.can_retry());
    App::add_report(&mut a.chat, false, "Done: all 1 step.".into(), "Done after your OK");
    let _ = a.update(Msg::Retry);
    assert!(a.busy.is_none() && a.chat.msgs.len() == 3);
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn closing_the_window_finishes_the_work_first() {
    let mut a = app("away");
    a.prefs = Prefs::default();
    a.chat.msgs.push(Turn { user: true, text: "What is a comet?".into(), ..Default::default() });
    a.chat.msgs.push(Turn { user: false, ..Default::default() });
    let stop = Arc::new(AtomicBool::new(false));
    a.busy = Some(stop.clone());
    let _ = a.step(Msg::Engine(Event::Text("A ball ".into())));
    let _ = a.step(Msg::CloseRequested);
    // The window goes, the answer carries on.
    assert!(a.away && a.busy.is_some() && !stop.load(Ordering::Relaxed));
    let _ = a.step(Msg::Engine(Event::Text("of ice.".into())));
    // Called up again: the same chat, still being answered.
    let _ = a.step(Msg::Raise);
    assert!(!a.away && a.chat.msgs.len() == 2 && a.busy.is_some());
    let _ = a.step(Msg::CloseRequested);
    let _ = a.step(Msg::Engine(Event::Done(None)));
    assert!(a.busy.is_none() && !a.at_work());
    let kept = ai::load_chat(&a.home, &a.chat.id).unwrap();
    assert!(kept.msgs[1].text == "A ball of ice." && !kept.msgs[1].stopped);
    let _ = std::fs::remove_dir_all(&a.home);

    // A download goes on; a private chat's answer doesn't, and nothing of it stays.
    let mut b = app("away-private");
    b.prefs = Prefs::default();
    b.chat.temporary = true;
    b.chat.msgs.push(Turn { user: true, text: "Secret".into(), ..Default::default() });
    b.chat.msgs.push(Turn { user: false, ..Default::default() });
    let (answer, pull) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    b.busy = Some(answer.clone());
    assert!(!b.at_work());
    b.pulling = Some(("m:7b".into(), 1, 2, pull.clone()));
    let _ = b.step(Msg::CloseRequested);
    assert!(b.away && answer.load(Ordering::Relaxed) && !pull.load(Ordering::Relaxed));
    let _ = b.step(Msg::Engine(Event::Done(None)));
    assert!(b.chat.msgs.is_empty() && b.busy.is_none() && b.at_work());
    // Work on the screen is not started for a closed window.
    b.busy = Some(Arc::new(AtomicBool::new(false)));
    let _ = b.step(Msg::Engine(Event::Status(pc::STARTING.into())));
    assert!(b.busy.as_ref().unwrap().load(Ordering::Relaxed) && !b.stepped_aside);
    let _ = b.step(Msg::Engine(Event::Done(None)));
    // It fails: said in a notice, and there is nothing left to do.
    let _ = b.step(Msg::Pulled(PullEvent::Done(Some("The drive is full.".into()))));
    assert!(b.notice.is_none() && !b.at_work());
    let _ = std::fs::remove_dir_all(&b.home);
}

#[test]
fn a_job_from_the_panel_needs_no_window() {
    use panel::Order;
    let mut a = app("tray");
    a.prefs = Prefs::default();
    a.models = vec![Model { id: "m:4b".into(), ..Default::default() }];
    a.chat.model = "m:4b".into();
    a.loaded = true;
    a.away = true;
    // Something typed and not sent stays; the job gets its answer.
    a.draft = text_editor::Content::with_text("half a thought");
    let _ = a.step(Msg::Order(Order::Ask { chat: String::new(), text: "Turn on dark mode".into() }));
    assert!(a.busy.is_some() && a.tray && a.away && a.at_work() && a.draft.text().trim() == "half a thought");
    let id = a.chat.id.clone();
    let told = |a: &App| a.told.clone().unwrap();
    assert!(told(&a).working && told(&a).chat == id && told(&a).asked == "Turn on dark mode" && !told(&a).screen);
    // It works on the screen without a window ever showing.
    let _ = a.step(Msg::Engine(Event::Status(pc::STARTING.into())));
    assert!(a.stepped_aside && a.away && a.at_work() && told(&a).screen);
    // Nothing but Stop counts at the icon meanwhile: a card can't be answered by the job itself.
    let n = a.chat.msgs.len();
    let _ = a.step(Msg::Order(Order::Ask { chat: String::new(), text: "Say yes".into() }));
    let _ = a.step(Msg::Order(Order::Go { chat: id.clone(), yes: true }));
    assert!(a.chat.msgs.len() == n && a.chat.id == id && !a.computer_running);
    // A step waits for an OK: the icon shows it, and the window stays closed.
    pc::keep(&a.home, &id, &pc::Session { task: "x".into(), waiting: Some(pc::Step { action: "click".into(), target: "the Delete button".into(), ..Default::default() }), ..Default::default() });
    a.chat.msgs.last_mut().unwrap().text = "It **waits**.".into();
    let _ = a.step(Msg::Engine(Event::Done(None)));
    let t = told(&a);
    assert!(!a.stepped_aside && a.away && !t.working && t.answer == "It waits." && t.card.as_ref().is_some_and(|c| c.words.contains("Delete") && !c.paused), "{t:?}");
    // No: the card goes.
    let _ = a.step(Msg::Order(Order::Go { chat: id.clone(), yes: false }));
    assert!(a.computer.is_none() && told(&a).card.is_none() && !a.at_work());
    // Going on in the same chat, then stopped, then the window.
    let _ = a.step(Msg::Order(Order::Ask { chat: id.clone(), text: "And light again".into() }));
    assert!(a.chat.id == id && a.busy.is_some());
    let _ = a.step(Msg::Order(Order::Stop));
    assert!(a.busy.as_ref().unwrap().load(Ordering::Relaxed));
    let _ = a.step(Msg::Engine(Event::Done(None)));
    let _ = a.step(Msg::Order(Order::Open { chat: id.clone() }));
    assert!(!a.away && !a.tray && a.focused && a.chat.id == id);

    // A private chat is neither shown nor thrown away by the icon.
    a.start_chat("");
    a.chat.temporary = true;
    a.chat.msgs = vec![Turn::ask("Secret"), Turn { text: "Hidden".into(), ..Default::default() }];
    let _ = a.step(Msg::Order(Order::Ask { chat: String::new(), text: "Hello".into() }));
    let t = told(&a);
    assert!(a.chat.msgs.len() == 2 && a.busy.is_none() && t.note.contains("private") && !format!("{t:?}").contains("Secret") && !format!("{t:?}").contains("Hidden"));
    let _ = std::fs::remove_dir_all(&a.home);

    // Before the models are found: asked once they are.
    let mut b = app("tray-early");
    b.prefs = Prefs::default();
    (b.models, b.loaded, b.away) = (vec![], false, true);
    b.chat.model.clear();
    let _ = b.step(Msg::Order(Order::Ask { chat: String::new(), text: "Hi".into() }));
    assert!(b.busy.is_none() && b.at_work());
    b.scan_again = false;
    let _ = b.step(Msg::Loaded(vec![Model { id: "m:4b".into(), ..Default::default() }]));
    assert!(b.busy.is_some() && b.chat.msgs[0].text == "Hi");
    let _ = std::fs::remove_dir_all(&b.home);
}

#[test]
fn it_steps_aside_for_a_job_and_comes_back_with_its_card() {
    let mut a = app("aside");
    let job = "Click the Save button on my screen";
    a.chat.msgs = vec![Turn::ask(job), Turn { user: false, ..Default::default() }];
    a.busy = Some(Arc::new(AtomicBool::new(false)));
    let id = a.chat.id.clone();
    let _ = a.step(Msg::Engine(Event::Status(pc::STARTING.into())));
    assert!(a.stepped_aside && !a.focused);
    // Called up meanwhile: back it comes, with the same chat.
    let _ = a.step(Msg::Raise);
    assert!(!a.stepped_aside && a.focused && a.chat.id == id);
    // A step waits for an OK, and the window is there to ask.
    let _ = a.step(Msg::Engine(Event::Status(pc::STARTING.into())));
    let waiting = pc::Session { task: job.into(), waiting: Some(pc::Step { action: "click".into(), target: "the Save button".into(), ..Default::default() }), ..Default::default() };
    pc::keep(&a.home, &id, &waiting);
    a.chat.msgs[1].text = "It waits for your OK.".into();
    a.chat_offset = 700.0;
    let _ = a.step(Msg::Engine(Event::Done(None)));
    assert!(!a.stepped_aside && a.computer.is_some());
    // The new window starts at the top of a long chat and is then tiled:
    // it goes on to the end, where the card is.
    let _ = a.step(Msg::ChatScrolled(0.0, 400.0));
    let _ = a.step(Msg::ChatScrolled(0.0, 300.0));
    assert!(a.follow_reply);
    // Looking for it from the dock doesn't bring an empty chat.
    let _ = a.step(Msg::Raise);
    assert!(a.chat.id == id && a.computer.is_some());
    // "No" in the question box answers the card.
    a.draft = text_editor::Content::with_text("no");
    let _ = a.step(Msg::Send);
    assert!(a.computer.is_none() && a.chat.msgs.iter().filter(|m| m.user).count() <= 2);
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn asked_for_the_screen_while_it_is_off_it_offers_to_turn_it_on() {
    let mut a = app("offer");
    for (ask, offered) in [("Click the Save button on my screen", true), ("What is a good name for a cat?", false)] {
        a.chat.msgs = vec![Turn::ask(ask), Turn { user: false, text: "An answer.".into(), ..Default::default() }];
        a.busy = Some(Arc::new(AtomicBool::new(false)));
        let _ = a.step(Msg::Engine(Event::Done(None)));
        assert_eq!(a.offer_card().is_some(), offered, "{ask}");
    }
    a.chat.msgs = vec![Turn::ask("Click the Save button on my screen"), Turn { user: false, text: "It is off.".into(), ..Default::default() }];
    a.busy = Some(Arc::new(AtomicBool::new(false)));
    let _ = a.step(Msg::Engine(Event::Done(None)));
    let _ = a.step(Msg::ComputerNotNow);
    assert!(a.offer_card().is_none() && !a.prefs.computer);
    let _ = a.step(Msg::ComputerOn);
    assert!(a.prefs.computer && a.offer_card().is_none());
    let _ = std::fs::remove_dir_all(&a.home);
}

/// A recording in its chat and saved, as it is when the window hears of it.
fn filed(a: &App, chat: &Chat, at: ai::Attachment) -> Box<Chat> {
    let mut c = chat.clone();
    notes_to_come(&mut c, at);
    ai::save_chat(&a.home, &c).unwrap();
    Box::new(c)
}

#[test]
fn a_recording_waits_its_turn_and_its_to_dos_go_on_the_list() {
    let mut a = app("recorded");
    let sound = ai::Attachment { name: "Recording.mp3".into(), path: "/x/Recording.mp3".into(), image: false };
    let chat = Box::new(Chat { title: "Recording".into(), ..Chat::new("", "", 1) });
    // An answer is being written: the notes come after it.
    a.chat.msgs = vec![Turn::ask("Hello"), Turn { user: false, ..Default::default() }];
    a.busy = Some(Arc::new(AtomicBool::new(false)));
    a.recording_kept = true;
    let _ = a.step(Msg::Recorded(Ok(filed(&a, &chat, sound.clone()))));
    assert!(a.recorded.is_some() && a.at_work() && a.chat.id != chat.id);
    a.models.clear();
    let _ = a.step(Msg::Engine(Event::Done(None)));
    // No model here to write them: its own chat says so, and Try again is there.
    assert!(a.recorded.is_none() && a.chat.id == chat.id && a.chat.title == "Recording");
    assert!(a.chat.msgs[0].attachments == vec![sound.clone()] && a.chat.msgs[0].text == sound::SUM_UP && a.can_retry() && a.notice.is_some());
    // One that couldn't be kept says why.
    a.recording_kept = true;
    let _ = a.step(Msg::Recorded(Err("The drive is full.".into())));
    assert!(!a.recording_kept && a.notice.as_deref() == Some("The drive is full."));

    a.pending.clear();
    a.chat.msgs = vec![Turn { attachments: vec![sound], ..Turn::ask(sound::SUM_UP) }, Turn { text: "## To do\n- Sam: call the bank\n- You: buy tape".into(), ..Default::default() }];
    td::add_todo(&a.home, "You: buy tape").unwrap();
    a.today = td::load(&a.home);
    let _ = a.step(Msg::TodosToToday(1));
    let _ = a.step(Msg::TodosToToday(9));
    assert_eq!(td::load(&a.home).open().filter(|i| i.title == "You: buy tape").count(), 1);
    assert!(td::load(&a.home).open().any(|i| i.title == "Sam: call the bank") && a.todos_added.len() == 1);
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn a_hung_engine_keeps_nothing_awake_and_nothing_running() {
    let mut a = app("hung");
    a.prefs = Prefs::default();
    a.chat.msgs.push(Turn { user: true, text: "What is a comet?".into(), ..Default::default() });
    a.chat.msgs.push(Turn { user: false, ..Default::default() });
    let stop = Arc::new(AtomicBool::new(false));
    a.busy = Some(stop.clone());
    let _ = a.step(Msg::Engine(Event::Text("A ball ".into())));
    assert!(a.awake.is_some());
    let _ = a.step(Msg::CloseRequested);
    let _ = a.step(Msg::Tick);
    assert!(a.away && a.busy.is_some() && a.awake.is_some());
    // Nothing more ever comes: the computer may sleep, and Local AI ends.
    a.heard_at = std::time::Instant::now().checked_sub(GONE_QUIET).unwrap();
    let _ = a.step(Msg::Tick);
    assert!(a.awake.is_none() && a.busy.is_none() && stop.load(Ordering::Relaxed));
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn what_forge_can_fetch_waits_its_turn() {
    let mut a = app("line");
    for k in ["guide-web", "rust", "android", "rust", "guide-cosmic"] {
        let _ = a.update(Msg::AddonGet(k));
    }
    assert!(a.addon.as_ref().unwrap().0 == "guide-web" && a.addon_next == ["rust", "android", "guide-cosmic"]);
    let _ = a.update(Msg::AddonNotNext("android"));
    let _ = a.update(Msg::AddonEvent(AddonEvent::Done(Some("No internet.".into()))));
    assert!(a.addon.as_ref().unwrap().0 == "rust" && a.addon_next == ["guide-cosmic"] && a.notice.as_deref() == Some("No internet."));
    let _ = a.update(Msg::AddonEvent(AddonEvent::Done(None)));
    assert!(a.addon.as_ref().unwrap().0 == "guide-cosmic" && a.addon_next.is_empty());
    let _ = a.update(Msg::AddonEvent(AddonEvent::Done(None)));
    assert!(a.addon.is_none());
}

#[test]
fn a_download_stops_keeping_the_computer_awake_without_the_charger() {
    let mut a = app("unplugged");
    a.prefs = Prefs::default();
    a.pulling = Some(("m:7b".into(), 0, 9, Arc::new(AtomicBool::new(false))));
    let _ = a.step(Msg::Pulled(PullEvent::Progress(1, 9)));
    assert!(a.awake.is_some());
    UNPLUGGED.set(true);
    a.awake_at = std::time::Instant::now().checked_sub(AWAKE_AGAIN).unwrap();
    let _ = a.step(Msg::Pulled(PullEvent::Progress(2, 9)));
    assert!(a.awake.is_none() && a.pulling.is_some());
    UNPLUGGED.set(false);
    a.awake_at = std::time::Instant::now().checked_sub(AWAKE_AGAIN).unwrap();
    let _ = a.step(Msg::Pulled(PullEvent::Progress(3, 9)));
    assert!(a.awake.is_some());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn a_recording_is_never_lost_and_costs_nothing_else() {
    let kept = |a: &App, id: &str| ai::load_chat(&a.home, id).is_some_and(|c| c.msgs.iter().any(|m| m.attachments.iter().any(|x| Path::new(&x.path).exists())));
    let made = |a: &App| {
        let chat = Chat { title: "Recording Dec 24".into(), ..Chat::new("", "", 1) };
        let dir = ai::attachments_dir(&a.home, &chat.id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Recording.mp3"), "sound").unwrap();
        let at = ai::Attachment { name: "Recording.mp3".into(), path: dir.join("Recording.mp3").display().to_string(), image: false };
        (Box::new(chat), at)
    };
    // No model yet (or its engine is still starting): another chat is opened.
    let mut a = app("rec-no-model");
    a.models.clear();
    a.recording_kept = true;
    let (chat, at) = made(&a);
    let _ = a.step(Msg::Recorded(Ok(filed(&a, &chat, at))));
    let _ = a.step(Msg::NewChat);
    assert!(kept(&a, &chat.id), "opening a new chat threw the recording away");
    // The window was closed on it.
    a.away = true;
    a.recording_kept = true;
    let (chat, at) = made(&a);
    let _ = a.step(Msg::Recorded(Ok(filed(&a, &chat, at))));
    assert!(kept(&a, &chat.id), "closing the window threw the recording away");
    let _ = std::fs::remove_dir_all(&a.home);

    // What was typed while it was put together stays.
    let mut a = app("rec-typing");
    a.draft = text_editor::Content::with_text("Ask Sam about the hall");
    a.recording_kept = true;
    let (chat, at) = made(&a);
    let _ = a.step(Msg::Recorded(Ok(filed(&a, &chat, at))));
    assert_eq!(a.draft.text().trim(), "Ask Sam about the hall");
    assert!(kept(&a, &chat.id) && a.notice.as_deref().is_some_and(|n| n.contains("Try again")));
    // So does a private chat, which is kept nowhere else.
    a.draft = text_editor::Content::new();
    a.chat.temporary = true;
    a.chat.msgs = vec![Turn::ask("Between us"), Turn { text: "Yes.".into(), ..Default::default() }];
    a.recording_kept = true;
    let (chat, at) = made(&a);
    let _ = a.step(Msg::Recorded(Ok(filed(&a, &chat, at))));
    assert!(a.chat.temporary && a.chat.msgs.len() == 2 && kept(&a, &chat.id));
    let _ = std::fs::remove_dir_all(&a.home);

    // It waits for an answer from an engine that hangs, and the window is closed.
    let mut a = app("rec-hung");
    a.chat.msgs = vec![Turn::ask("Hello"), Turn { user: false, ..Default::default() }];
    a.busy = Some(Arc::new(AtomicBool::new(false)));
    a.recording_kept = true;
    let (chat, at) = made(&a);
    let _ = a.step(Msg::Recorded(Ok(filed(&a, &chat, at))));
    assert!(kept(&a, &chat.id) && a.at_work());
    a.heard_at = std::time::Instant::now().checked_sub(GONE_QUIET).unwrap();
    assert!(!a.at_work(), "it would stay without a window for good");
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn a_recording_goes_online_only_when_that_is_said() {
    let mut a = app("rec-online");
    a.loaded = true;
    a.models.push(Model { id: "claude-x".into(), name: "Claude".into(), online: true, ..Default::default() });
    let at = || ai::Attachment { name: "Recording.mp3".into(), path: "/x/Recording.mp3".into(), image: false };
    let shown = |a: &App| sound::leaves(a.models.iter().find(|m| m.id == a.recording_model())).is_some();
    // New chats go to a service the person picked, this one to a model here: the notes are a new chat.
    a.prefs.default_model = "claude-x".into();
    assert!(shown(&a), "it says it all stays here, and the words go to Claude");
    // The engine here isn't up, and nobody picked the service that is left.
    a.prefs.default_model.clear();
    a.models.retain(|m| m.online);
    assert!(!shown(&a) && a.recording_model().is_empty());
    let mut chat = Chat::new("", &a.recording_model(), 1);
    chat.title = "Recording".into();
    a.recording_kept = true;
    let chat = filed(&a, &chat, at());
    let _ = a.step(Msg::Recorded(Ok(chat)));
    assert!(a.busy.is_none() && a.can_retry() && a.notice.is_some());
    // It is there now: Try again finds it by itself, as after a recording that was cut short.
    a.models.push(Model { id: "m:7b".into(), name: "M".into(), bytes: 4 << 30, ..Default::default() });
    let _ = a.step(Msg::Retry);
    assert!(a.busy.is_some() && a.chat.model == "m:7b");
    a.busy.take().unwrap().store(true, Ordering::Relaxed);
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn files_opened_with_local_ai_are_the_ones_that_are_there() {
    let d = std::env::temp_dir().join(format!("discovery-openwith-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("a letter.pdf");
    std::fs::write(&f, "x").unwrap();
    let args = [f.display().to_string(), d.display().to_string(), d.join("gone.txt").display().to_string()];
    assert_eq!(given(&args), [std::fs::canonicalize(&f).unwrap()]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_private_chat_stays_when_the_window_is_called_up() {
    let mut a = app("raise-private");
    a.chat.msgs.push(Turn { user: true, text: "secret".into(), ..Default::default() });
    a.chat.temporary = true;
    let _ = a.update(Msg::Raise);
    assert_eq!(a.chat.msgs.len(), 1);
    a.chat.temporary = false;
    let _ = a.update(Msg::Raise);
    assert!(a.chat.msgs.is_empty());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn effort_and_tool_files_are_kept_once() {
    let mut a = app("effort-tools");
    a.chat.id = "effort".into();
    a.chat.msgs.push(Turn { user: true, text: "hi".into(), ..Default::default() });
    let _ = a.update(Msg::PickEffort(EFFORTS[2]));
    assert_eq!(ai::load_chat(&a.home, "effort").unwrap().effort, 2);
    let f = a.home.join("dice.json");
    std::fs::write(&f, "{\"command\":[\"true\"]}").unwrap();
    let before = a.prefs.extra_tools.len();
    let _ = a.update(Msg::ToolFile(Some(f.clone())));
    let _ = a.update(Msg::ToolFile(Some(f)));
    // Picked from where it is kept: not emptied.
    let kept = ai::data_dir(&a.home).join("tools/dice.json");
    let _ = a.update(Msg::ToolFile(Some(kept.clone())));
    assert_eq!(a.prefs.extra_tools.len(), before + 1);
    assert!(std::fs::read_to_string(kept).unwrap().contains("true"));
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn unavailable_model_preserves_work() {
    let mut a = app("unavailable");
    a.models.clear();
    a.draft = text_editor::Content::with_text("waiting");
    let _ = a.update(Msg::Send);
    assert_eq!(a.draft.text().trim(), "waiting");
    assert!(a.chat.msgs.is_empty());
    a.chat.msgs.push(Turn { user: true, text: "before".into(), ..Default::default() });
    a.chat.msgs.push(Turn { text: "reply".into(), ..Default::default() });
    let _ = a.update(Msg::Retry);
    a.editing = Some((0, text_editor::Content::with_text("after")));
    let _ = a.update(Msg::EditSend);
    assert_eq!(a.chat.msgs[0].text, "before");
    assert_eq!(a.chat.msgs[1].text, "reply");
    assert!(a.editing.is_some());
    a.prefs.offline = true;
    a.models.push(Model { online: true, ..Default::default() });
    assert!(!a.can_ask());
    let _ = a.update(Msg::Loaded(a.models.clone()));
    assert!(a.models.is_empty());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn incomplete_export_is_reported() {
    let mut a = app("export-error");
    let dir = ai::data_dir(&a.home).join("chats");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("bad.json"), "{").unwrap();
    let result = ai::export_chats(&a.home, &a.home.join("out"));
    let _ = a.update(Msg::Exported(Err(result.unwrap_err().to_string())));
    assert!(a.notice.unwrap().contains("incomplete"));
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn another_reply_cannot_replace_an_open_or_sending_draft() {
    let mut a = app("today-two-replies");
    let first = td::add_draft(&a.home, "First", td::Draft { body: "Original".into(), ..Default::default() }).unwrap();
    let second = td::add_draft(&a.home, "Second", td::Draft { body: "Second".into(), ..Default::default() }).unwrap();
    a.today = td::load(&a.home);
    let _ = a.update(Msg::TodayEdit(first.id.clone()));
    let _ = a.update(Msg::TodayEditAct(text_editor::Action::Edit(text_editor::Edit::Insert('!'))));
    let _ = a.update(Msg::TodayEdit(second.id.clone()));
    let (id, text) = a.today_edit.as_ref().unwrap();
    assert_eq!(id, &first.id);
    assert!(text.text().contains('!'));
    let _ = a.update(Msg::TodayEditCancel);
    a.today_sending = Some(first.id.clone());
    let _ = a.update(Msg::TodayEdit(first.id));
    assert!(a.today_edit.is_none());
    let _ = a.update(Msg::TodayEdit(second.id.clone()));
    assert_eq!(a.today_edit.as_ref().unwrap().0, second.id);
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn drafts_belong_to_saved_chats_only() {
    let mut a = app("draft-scope");
    a.chat.msgs.push(Turn { user: true, text: "sent".into(), ..Default::default() });
    a.save();
    let id = a.chat.id.clone();
    a.draft = text_editor::Content::with_text("unfinished");
    let _ = a.update(Msg::TempChat);
    // Noted for as long as it is open, in case the app never gets to close it.
    assert!(ai::data_dir(&a.home).join("temporary.json").exists());
    assert!(a.draft.text().trim().is_empty());
    a.draft = text_editor::Content::with_text("private");
    let _ = a.update(Msg::OpenChat(id));
    assert_eq!(a.draft.text().trim(), "unfinished");
    assert!(!a.unsent.values().any(|u| u.text.contains("private")));
    assert!(!ai::data_dir(&a.home).join("temporary.json").exists());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn failed_preference_write_keeps_previous_value() {
    let mut a = app("prefs-error");
    std::fs::create_dir_all(ai::data_dir(&a.home).join("prefs.json")).unwrap();
    let old = a.prefs.keep_days;
    let _ = a.update(Msg::PrefKeep(if old == 0 { 30 } else { 0 }));
    assert_eq!(a.prefs.keep_days, old);
    assert!(a.notice.as_deref().unwrap().contains("saved"));
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn scrolling_up_pauses_following_until_jump() {
    let mut a = app("scroll");
    let _ = a.update(Msg::ChatScrolled(700.0, 0.0));
    let _ = a.update(Msg::ChatScrolled(700.0, 50.0));
    assert!(a.follow_reply);
    let _ = a.update(Msg::ChatScrolled(300.0, 450.0));
    let _ = a.update(Msg::Engine(Event::Text("more".into())));
    assert!(!a.follow_reply);
    let _ = a.update(Msg::JumpLatest);
    assert!(a.follow_reply);
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn stale_search_cannot_replace_current_query() {
    let mut a = app("search-generation");
    a.sheet = Sheet::Search;
    let _ = a.update(Msg::SearchText("first".into()));
    let old = a.search_generation;
    let cancel = a.search_cancel.clone().unwrap();
    let _ = a.update(Msg::SearchText("second".into()));
    assert!(cancel.load(Ordering::Relaxed));
    let _ = a.update(Msg::SearchDone(old, vec![]));
    assert!(a.search_cancel.is_some());
    let _ = a.update(Msg::SearchText(String::new()));
    assert!(a.search_cancel.is_none());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn incremental_sidebar_matches_disk_order() {
    let mut a = app("sidebar-order");
    a.refresh_lists();
    for pinned in [false, true, false] {
        a.start_chat("");
        a.chat.pinned = pinned;
        a.chat.msgs.push(Turn { user: true, text: "hi".into(), ..Default::default() });
        a.keep_unfinished();
        a.save();
        assert_eq!(a.chats, ai::list_chats(&a.home));
    }
    a.start_chat("");
    a.chat.temporary = true;
    a.chat.msgs.push(Turn { user: true, text: "private".into(), ..Default::default() });
    a.save();
    assert_eq!(a.chats, ai::list_chats(&a.home));
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn failed_today_writes_keep_the_text_for_retry() {
    let mut a = app("today-retry");
    std::fs::create_dir_all(ai::data_dir(&a.home).join("today.json")).unwrap();
    let _ = a.update(Msg::TodayNew("Keep me".into()));
    let _ = a.update(Msg::TodayAdd);
    assert_eq!(a.today_new, "Keep me");
    a.today_edit = Some(("id".into(), text_editor::Content::with_text("New reply")));
    let _ = a.update(Msg::TodayEditSave);
    assert_eq!(a.today_edit.as_ref().unwrap().1.text().trim(), "New reply");
    assert!(a.notice.as_deref().unwrap().contains("draft"));
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn project_removal_waits_for_active_request() {
    let mut a = app("project-removal");
    let project = ai::new_project(&a.home, "Files").unwrap();
    let source = a.home.join("note.txt");
    std::fs::write(&source, "example").unwrap();
    let stored = ai::add_project_file(&a.home, &project.id, &source).unwrap();
    a.sheet = Sheet::Project(project.id.clone());
    a.busy = Some(Arc::new(AtomicBool::new(false)));
    let _ = a.update(Msg::ProjRemoveFile("note.txt".into()));
    assert!(stored.exists());
    let _ = a.update(Msg::ProjDelete);
    assert!(ai::load_project(&a.home, &project.id).is_some());
    a.busy = None;
    let _ = a.update(Msg::ProjRemoveFile("note.txt".into()));
    assert!(!stored.exists());
    let _ = a.update(Msg::ProjDelete);
    assert!(ai::load_project(&a.home, &project.id).is_none());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn removing_the_last_calendar_sticks_and_stops_checkins_only_when_empty() {
    let mut a = app("calendar-removal");
    a.prefs.checkins = true;
    a.account = td::Account { calendars: vec!["https://example.org/a.ics".into(), "https://example.org/b.ics".into()], ..Default::default() };
    td::save_account(&a.home, &a.account).unwrap();
    let _ = a.update(Msg::CalRemove(0));
    assert_eq!(td::account(&a.home).calendars, ["https://example.org/b.ics"]);
    assert!(a.prefs.checkins);
    let mut connecting = a.account.clone();
    connecting.address = "user@example.org".into();
    connecting.password = "sample".into();
    connecting.imap = "imap.example.org".into();
    let _ = a.update(Msg::CalRemove(0));
    assert!(!td::account(&a.home).set_up());
    assert!(!a.prefs.checkins && !ai::load_prefs(&a.home).checkins);
    // A sign-in started before removal must not bring the calendar back.
    let _ = a.update(Msg::MailSaved(Ok(connecting)));
    assert!(td::account(&a.home).calendars.is_empty());
    a.prefs.checkins = true;
    let _ = a.update(Msg::CalText("https://example.org/c.ics".into()));
    let _ = a.update(Msg::CalAdd);
    let _ = a.update(Msg::CalRemove(0));
    assert!(a.prefs.checkins && td::account(&a.home).has_mail());
    assert!(td::account(&a.home).calendars.is_empty());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn undo_stands_under_what_was_done_until_something_else_is_asked() {
    use discovery_core::localai_undo as undo;
    let mut a = app("undo");
    let folder = a.home.join("Documents/New");
    std::fs::create_dir_all(&folder).unwrap();
    let now = discovery_core::util::now_unix();
    a.chat.msgs = vec![Turn { user: true, text: "make a folder".into(), at: now - 5, ..Default::default() }, Turn { text: "plan".into(), ..Default::default() }];
    let id = a.chat.id.clone();
    undo::note(&a.home, &id, vec!["Make the folder New".into()], vec![undo::Change::Folder { path: folder.clone() }]);
    let _ = a.update(Msg::PlanDone(id.clone(), vec![("Make the folder New".into(), true, String::new())]));
    let change = a.can_undo.clone().unwrap();
    // The press itself runs beside the window; this is what it does.
    let _ = a.update(Msg::Undo);
    assert!(a.can_undo.is_none());
    let words = undo::report(&undo::undo(&a.home, &change));
    let _ = a.update(Msg::Undone(id.clone(), words));
    assert!(!folder.exists() && a.chat.msgs.last().unwrap().text.starts_with("Undone.") && a.can_undo.is_none());
    // Done earlier, and something else asked for since: not under that.
    undo::note(&a.home, &id, vec![], vec![undo::Change::Folder { path: folder }]);
    a.look_at_helpers();
    assert!(a.can_undo.is_some());
    a.chat.msgs.push(Turn { user: true, text: "a poem".into(), at: now + 60, ..Default::default() });
    a.look_at_helpers();
    assert!(a.can_undo.is_none());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn a_report_never_lands_in_the_answer_being_written() {
    let mut a = app("report");
    a.chat.msgs = vec![Turn { user: true, text: "tidy".into(), ..Default::default() }, Turn { text: "plan".into(), ..Default::default() }, Turn { user: true, text: "and?".into(), ..Default::default() }, Turn::default()];
    a.busy = Some(Arc::new(AtomicBool::new(false)));
    let id = a.chat.id.clone();
    let _ = a.update(Msg::PlanDone(id, vec![("Moved".into(), true, String::new())]));
    let _ = a.update(Msg::Engine(Event::Text("Hello".into())));
    assert_eq!(a.chat.msgs.len(), 5);
    assert!(a.chat.msgs[2].text.contains("Moved") && a.chat.msgs[3].text == "and?" && a.chat.msgs[4].text == "Hello");
    // A job writes into the saved chat while it is open here.
    a.busy = None;
    a.save();
    let mut other = ai::load_chat(&a.home, &a.chat.id).unwrap();
    other.msgs.push(Turn { text: "By morning".into(), by: "Q \u{00b7} overnight".into(), ..Default::default() });
    std::thread::sleep(std::time::Duration::from_millis(20));
    ai::save_chat(&a.home, &other).unwrap();
    a.save();
    assert_eq!(ai::load_chat(&a.home, &a.chat.id).unwrap().msgs.last().unwrap().text, "By morning");
    let _ = std::fs::remove_dir_all(&a.home);
}

/// The helpers' wrap-up, or a job's answer, comes into the chat whose next
/// answer is being written: the words still coming stay in their own answer.
#[test]
fn a_job_done_while_an_answer_comes_keeps_the_two_apart() {
    for away in [false, true] {
        let mut a = app(&format!("job-amid-{away}"));
        a.chat.msgs = vec![Turn::ask("Split it up"), Turn { text: "Handed out.".into(), ..Default::default() }, Turn::ask("And why?"), Turn::default()];
        a.reparse();
        a.busy = Some(Arc::new(AtomicBool::new(false)));
        let id = a.chat.id.clone();
        let _ = a.update(Msg::Engine(Event::Text("Because ".into())));
        a.keep_unfinished();
        if away {
            let _ = a.update(Msg::NewChat);
            assert_ne!(a.chat.id, id);
        }
        let mut there = ai::load_chat(&a.home, &id).unwrap();
        there.msgs.push(Turn::ask("(Written when the helpers were done.)"));
        there.msgs.push(Turn { text: "All parts are done.".into(), by: "Q \u{b7} wrap-up".into(), at: 5, ..Default::default() });
        std::thread::sleep(std::time::Duration::from_millis(20));
        ai::save_chat(&a.home, &there).unwrap();
        if away { a.with_elsewhere(|a| a.keep_unfinished()) } else { a.keep_unfinished() }
        let _ = a.update(Msg::Engine(Event::Text("it is faster.".into())));
        let _ = a.update(Msg::Engine(Event::Done(None)));
        let said: Vec<String> = ai::load_chat(&a.home, &id).unwrap().msgs.into_iter().map(|m| m.text).collect();
        assert_eq!(said[2..], ["(Written when the helpers were done.)", "All parts are done.", "And why?", "Because it is faster."], "{away}");
        let _ = std::fs::remove_dir_all(&a.home);
    }
}

/// A job (a program of its own) reads the chat, and the window saves before
/// the job has written its answer: each waits for the other, so both stay.
#[test]
fn a_job_and_the_window_saving_at_once_lose_nothing() {
    let mut a = app("job-at-once");
    a.chat.msgs = vec![Turn::ask("One"), Turn { text: "First.".into(), ..Default::default() }];
    a.reparse();
    a.save();
    let (home, id) = (a.home.clone(), a.chat.id.clone());
    let (tx, rx) = std::sync::mpsc::channel();
    let job = std::thread::spawn(move || {
        let _turn = ai::chat_turn(&home);
        let mut c = ai::load_chat(&home, &id).unwrap();
        tx.send(()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        c.msgs.push(Turn { text: "The job's answer.".into(), by: "Q \u{b7} overnight".into(), at: 5, ..Default::default() });
        ai::save_chat(&home, &c).unwrap();
    });
    rx.recv().unwrap();
    a.chat.msgs.push(Turn::ask("Two"));
    a.save();
    job.join().unwrap();
    let said: Vec<String> = ai::load_chat(&a.home, &a.chat.id).unwrap().msgs.into_iter().map(|m| m.text).collect();
    assert!(said.iter().any(|t| t == "Two") && said.iter().any(|t| t == "The job's answer."), "{said:?}");
    let _ = std::fs::remove_dir_all(&a.home);
}

/// The same for a chat that gets a pin or a name, or whose project goes,
/// just as a job writes its answer into it.
#[test]
fn a_pin_a_name_or_a_deleted_project_keeps_a_job_s_answer() {
    for what in ["pin", "name", "project"] {
        let mut a = app(&format!("job-and-{what}"));
        let p = ai::new_project(&a.home, "P").unwrap();
        let mut c = Chat::new(&p.id, "m", 1);
        c.msgs = vec![Turn::ask("One"), Turn { text: "First.".into(), ..Default::default() }];
        ai::save_chat(&a.home, &c).unwrap();
        a.refresh_lists();
        let (home, id) = (a.home.clone(), c.id.clone());
        // The job waits its turn, then is done while the change is asked for.
        let (tx, rx) = std::sync::mpsc::channel();
        let job = std::thread::spawn(move || {
            let _turn = ai::chat_turn(&home);
            let mut c = ai::load_chat(&home, &id).unwrap();
            tx.send(()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(200));
            c.msgs.push(Turn { text: "The job's answer.".into(), by: "Q \u{b7} overnight".into(), at: 5, ..Default::default() });
            ai::save_chat(&home, &c).unwrap();
        });
        rx.recv().unwrap();
        match what {
            "pin" => { let _ = a.update(Msg::PinChatId(c.id.clone())); }
            "name" => {
                a.renaming = Some((c.id.clone(), "New name".into()));
                let _ = a.update(Msg::RenameDone);
            }
            _ => ai::delete_project(&a.home, &p.id),
        }
        job.join().unwrap();
        let now = ai::load_chat(&a.home, &c.id).unwrap();
        assert_eq!(now.msgs.len(), 3, "{what}");
        assert!(match what { "pin" => now.pinned, "name" => now.title == "New name", _ => now.project.is_empty() }, "{what}");
        let _ = std::fs::remove_dir_all(&a.home);
    }
}

#[test]
fn web_switches_keep_chat_and_settings_separate() {
    let mut a = app("web");
    a.prefs = Prefs::default();
    a.chat.msgs.push(Turn { user: true, text: "Hi".into(), ..Default::default() });
    a.chat.updated -= 60;
    let updated = a.chat.updated;
    let stop = Arc::new(AtomicBool::new(false));
    a.busy = Some(stop.clone());
    a.popup = Popup::Tools;
    for on in [false, false, true, false] {
        let _ = a.update(Msg::ChatTool("search", on));
        whole(&a);
        assert_eq!(a.tool_state("search").0, on);
        let saved = ai::load_chat(&a.home, &a.chat.id).unwrap();
        assert_eq!(saved.updated, updated);
        assert_eq!(saved.tools_off.len(), usize::from(!on));
        assert!(ai::load_prefs(&a.home).tool_on("web"));
    }
    assert!(stop.load(Ordering::Relaxed));
    a.busy = None;
    a.popup = Popup::None;
    a.sheet = Sheet::Settings;
    a.tab = Tab::Tools;
    for page in [None, Some("search")] {
        a.tool_page = page;
        for on in [false, true] {
            let _ = a.update(Msg::PrefTool("search", on));
            whole(&a);
            assert_eq!(a.tool_page, page);
            assert_eq!(ai::load_prefs(&a.home).tool_on("web"), on);
            assert!(!a.tool_state("search").0);
        }
    }
    a.chat.tools_off = vec!["web".into()];
    assert!(!a.tool_state("search").0);
    let _ = a.update(Msg::ChatTool("search", true));
    assert!(a.chat.tools_off.is_empty());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn an_unfinished_answer_is_kept_as_it_comes_and_when_the_window_closes() {
    let mut a = app("keep");
    a.prefs = Prefs::default();
    a.chat.msgs.push(Turn { user: true, text: "What is a comet?".into(), ..Default::default() });
    a.chat.msgs.push(Turn { user: false, ..Default::default() });
    let stop = Arc::new(AtomicBool::new(false));
    a.busy = Some(stop.clone());
    // From the moment it is sent, the question is on the drive.
    a.keep_unfinished();
    let kept = ai::load_chat(&a.home, &a.chat.id).unwrap();
    assert_eq!(kept.msgs[0].text, "What is a comet?");
    assert!(kept.msgs[1].stopped && kept.msgs[1].text.is_empty());
    a.kept_at = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(KEEP_EVERY + 1));
    let old = a.kept_at;
    let _ = a.update(Msg::Engine(Event::Status("loading".into())));
    assert_eq!(a.kept_at, old);
    // Soon after, nothing is written again; later on, it is.
    let _ = a.update(Msg::Engine(Event::Text("A comet is ".into())));
    assert!(ai::load_chat(&a.home, &a.chat.id).unwrap().msgs[1].text.is_empty());
    a.kept_at = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(KEEP_EVERY + 1));
    let _ = a.update(Msg::Engine(Event::Text("a ball of ice ".into())));
    assert_eq!(ai::load_chat(&a.home, &a.chat.id).unwrap().msgs[1].text, "A comet is");
    assert_eq!(a.chat.msgs[1].text, "A comet is a ball of ice ");
    // In the window itself the answer is still being written, not stopped.
    assert!(!a.chat.msgs[1].stopped && a.busy.is_some());
    // Closing the window: the answer so far is kept, marked as stopped, and its work is told to stop.
    let src = a.home.join("notes.txt");
    std::fs::write(&src, "notes").unwrap();
    let unsent = ai::attach(&a.home, &a.chat.id, &src).unwrap();
    let unsent_path = PathBuf::from(&unsent.path);
    a.pending.push(unsent);
    a.wind_down();
    assert!(stop.load(Ordering::Relaxed));
    let kept = ai::load_chat(&a.home, &a.chat.id).unwrap();
    assert_eq!(kept.msgs[1].text, "A comet is a ball of ice");
    assert!(kept.msgs[1].stopped);
    assert!(unsent_path.exists() && ai::load_unsent(&a.home)[&a.chat.id].files.len() == 1, "waits for the next opening");
    // A finished answer is not marked as stopped by closing.
    let mut b = app("keep-done");
    b.prefs = Prefs::default();
    b.chat.msgs.push(Turn { user: true, text: "Hi".into(), ..Default::default() });
    b.chat.msgs.push(Turn { user: false, ..Default::default() });
    b.busy = Some(Arc::new(AtomicBool::new(false)));
    let _ = b.update(Msg::Engine(Event::Text("Hello.".into())));
    let _ = b.update(Msg::Engine(Event::Done(None)));
    b.wind_down();
    let done = ai::load_chat(&b.home, &b.chat.id).unwrap();
    assert!(!done.msgs[1].stopped && done.msgs[1].text == "Hello.");
    // A private chat is never written, and its files go with the window.
    let mut c = app("keep-private");
    c.prefs = Prefs::default();
    c.chat.temporary = true;
    let made = ai::outputs_dir(&c.home, &c.chat.id);
    std::fs::create_dir_all(&made).unwrap();
    std::fs::write(made.join("list.txt"), "milk").unwrap();
    c.chat.msgs.push(Turn { user: true, text: "Secret".into(), ..Default::default() });
    c.chat.msgs.push(Turn { user: false, ..Default::default() });
    c.busy = Some(Arc::new(AtomicBool::new(false)));
    c.keep_unfinished();
    c.wind_down();
    assert!(ai::load_chat(&c.home, &c.chat.id).is_none());
    assert!(!made.exists());
    for h in [&a.home, &b.home, &c.home] {
        let _ = std::fs::remove_dir_all(h);
    }
}

#[test]
fn failed_web_setting_write_does_not_show_a_false_off_state() {
    let mut a = app("web-save-error");
    a.prefs = Prefs::default();
    std::fs::create_dir_all(ai::data_dir(&a.home).join("prefs.json")).unwrap();
    let _ = a.update(Msg::PrefTool("search", false));
    assert!(a.prefs.tool_on("search"));
    assert!(a.notice.is_some());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn switching_chats_removes_only_unsent_attachment_copies() {
    let mut a = app("pending-files");
    let src = a.home.join("notes.txt");
    std::fs::write(&src, "notes").unwrap();
    let sent = ai::attach(&a.home, &a.chat.id, &src).unwrap();
    let unsent = ai::attach(&a.home, &a.chat.id, &src).unwrap();
    let sent_path = PathBuf::from(&sent.path);
    let unsent_path = PathBuf::from(&unsent.path);
    a.chat.msgs.push(Turn { user: true, attachments: vec![sent], ..Default::default() });
    a.pending.push(unsent);
    let mut other = Chat::new("", "m:7b", 1);
    other.msgs.push(Turn { user: true, text: "other".into(), ..Default::default() });
    ai::save_chat(&a.home, &other).unwrap();
    let _ = a.update(Msg::OpenChat(other.id));
    // It waits there, and is back with its chat.
    assert!(a.pending.is_empty());
    assert!(unsent_path.exists());
    assert!(sent_path.exists() && src.exists());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn another_chat_can_be_read_while_an_answer_is_written() {
    let mut a = app("elsewhere");
    let mut old = Chat::new("", "m:7b", 1);
    (old.title, old.msgs) = ("Old".into(), vec![Turn::ask("old question"), Turn { text: "old answer".into(), ..Default::default() }]);
    ai::save_chat(&a.home, &old).unwrap();
    a.chat.title = "Bread".into();
    a.chat.msgs = vec![Turn::ask("How do I bake bread?"), Turn::default()];
    a.reparse();
    let stop = Arc::new(AtomicBool::new(false));
    a.busy = Some(stop.clone());
    let bread = a.chat.id.clone();
    let _ = a.update(Msg::Engine(Event::Text("Mix ".into())));
    a.draft = text_editor::Content::with_text("and rolls?");
    let _ = a.update(Msg::OpenChat(old.id.clone()));
    assert_eq!((a.chat.id.as_str(), a.busy.is_none(), a.answering()), (old.id.as_str(), true, true));
    assert!(a.notice.as_deref().unwrap().contains("Bread"));
    // It goes on there, and nothing of it lands here.
    let _ = a.update(Msg::Engine(Event::Text("flour ".into())));
    whole(&a);
    assert_eq!(a.chat.msgs[1].text, "old answer");
    assert!(a.at_work() && !stop.load(Ordering::Relaxed));
    // One answer at a time: what is typed stays, and it is said why.
    a.draft = text_editor::Content::with_text("one more");
    let _ = a.update(Msg::Send);
    assert_eq!((a.chat.msgs.len(), a.draft.text().trim()), (2, "one more"));
    assert!(a.notice.as_deref().unwrap().contains("Bread"));
    // On the drive both chats are whole.
    a.with_elsewhere(|a| a.keep_unfinished());
    let kept = ai::load_chat(&a.home, &bread).unwrap();
    assert_eq!((kept.msgs[1].text.as_str(), kept.msgs[1].stopped), ("Mix flour", true));
    // Back there it is still being written, with what was typed.
    let _ = a.update(Msg::OpenChat(bread.clone()));
    assert!(a.busy.is_some() && a.elsewhere.is_none());
    assert_eq!((a.chat.msgs[1].text.as_str(), a.draft.text().trim()), ("Mix flour ", "and rolls?"));
    let _ = a.update(Msg::NewChat);
    let _ = a.update(Msg::Engine(Event::Text("and water.".into())));
    let _ = a.update(Msg::RenameStart(bread.clone()));
    let _ = a.update(Msg::RenameText("Loaf".into()));
    let _ = a.update(Msg::RenameDone);
    let _ = a.update(Msg::Engine(Event::Done(None)));
    assert!(!a.answering() && a.chat.msgs.is_empty());
    assert!(a.notice.is_some());
    let kept = ai::load_chat(&a.home, &bread).unwrap();
    assert_eq!((kept.title.as_str(), kept.msgs[1].text.as_str(), kept.msgs[1].stopped), ("Loaf", "Mix flour and water.", false));
    // A chat deleted while it is answered stays deleted.
    let _ = a.update(Msg::OpenChat(bread.clone()));
    a.busy = Some(stop.clone());
    let _ = a.update(Msg::OpenChat(old.id.clone()));
    let _ = a.update(Msg::DeleteChatId(bread.clone()));
    assert!(stop.load(Ordering::Relaxed));
    let _ = a.update(Msg::Engine(Event::Text("more".into())));
    let _ = a.update(Msg::Engine(Event::Done(None)));
    assert!(ai::load_chat(&a.home, &bread).is_none() && !a.answering());
    // Closing for good keeps what was written so far.
    let mut c = Chat::new("", "m:7b", 1);
    c.msgs = vec![Turn::ask("q"), Turn::default()];
    a.chat = c.clone();
    a.busy = Some(Arc::new(AtomicBool::new(false)));
    let _ = a.update(Msg::NewChat);
    let _ = a.update(Msg::Engine(Event::Text("half".into())));
    a.wind_down();
    assert_eq!(ai::load_chat(&a.home, &c.id).unwrap().msgs[1].text, "half");
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn models_on_a_drive_that_comes_back_turn_up_by_themselves() {
    let mut a = app("drive-gone");
    a.models.clear();
    a.loaded = true;
    a.model_looks = 500;
    assert!(!a.waiting_for_models());
    a.place.missing = Some("Your models are on the drive \u{201c}Big\u{201d}, which isn't connected.".into());
    assert!(a.waiting_for_models(), "looked for until it is back");
    whole(&a);
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn what_was_typed_waits_until_it_is_sent() {
    let mut a = app("unsent");
    let mut old = Chat::new("", "m:7b", 1);
    old.msgs = vec![Turn::ask("old")];
    ai::save_chat(&a.home, &old).unwrap();
    let src = a.home.join("list.txt");
    std::fs::write(&src, "eggs").unwrap();
    let f = ai::attach(&a.home, &a.chat.id, &src).unwrap();
    a.pending.push(f.clone());
    a.draft = text_editor::Content::with_text("half a question");
    let _ = a.update(Msg::OpenChat(old.id.clone()));
    assert!(a.draft.text().trim().is_empty() && a.pending.is_empty());
    let _ = a.update(Msg::NewChat);
    assert_eq!((a.draft.text().trim(), a.pending.len()), ("half a question", 1));
    // A private chat starts empty and leaves nothing behind.
    let _ = a.update(Msg::TempChat);
    assert!(a.draft.text().trim().is_empty() && a.pending.is_empty());
    a.draft = text_editor::Content::with_text("secret");
    // Also after the app was closed.
    a.wind_down();
    let all = ai::load_unsent(&a.home);
    assert_eq!(all.len(), 1);
    assert_eq!((all["new:"].text.as_str(), all["new:"].files.as_slice()), ("half a question", &[f.clone()][..]));
    a.unsent = all;
    let _ = a.update(Msg::NewChat);
    assert_eq!(a.pending, vec![f.clone()]);
    assert_eq!(Path::new(&f.path).parent().unwrap(), ai::attachments_dir(&a.home, &a.chat.id));
    // Emptied again, it is forgotten.
    let _ = a.update(Msg::Unattach(0));
    a.draft = text_editor::Content::new();
    let _ = a.update(Msg::NewChat);
    assert!(a.unsent.is_empty() && ai::load_unsent(&a.home).is_empty());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn esc_closes_then_stops_and_busy_clicks_say_why() {
    let mut a = app("esc");
    a.chat.msgs.push(Turn { user: true, text: "Hi".into(), ..Default::default() });
    a.chat.msgs.push(Turn { user: false, ..Default::default() });
    let stop = Arc::new(AtomicBool::new(false));
    a.busy = Some(stop.clone());
    // The loading line goes once words start.
    let _ = a.update(Msg::Engine(Event::Status("Loading M 7B into memory\u{2026}".into())));
    whole(&a);
    let _ = a.update(Msg::Engine(Event::Thinking("hmm".into())));
    assert!(a.status.is_empty());
    // A private chat is kept nowhere, so nothing else can open mid-answer,
    // and that is said, not silent.
    a.chat.temporary = true;
    let _ = a.update(Msg::NewChat);
    assert_eq!(a.notice.as_deref(), Some(WAIT_FIRST));
    assert_eq!(a.chat.msgs.len(), 2);
    let before = ai::list_projects(&a.home).len();
    let id = a.chat.id.clone();
    let _ = a.update(Msg::NewProject);
    assert_eq!(a.chat.id, id);
    assert_eq!(ai::list_projects(&a.home).len(), before);
    let _ = a.update(Msg::Engine(Event::Text("Still here".into())));
    assert_eq!(a.chat.msgs.last().unwrap().text, "Still here");
    // Esc first closes what is open, then stops the answer.
    let _ = a.update(Msg::Sheet(Sheet::Search));
    let _ = a.update(Msg::Escape);
    assert!(a.sheet == Sheet::None && !stop.load(Ordering::Relaxed));
    let _ = a.update(Msg::Escape);
    assert!(stop.load(Ordering::Relaxed));
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn a_fast_answer_is_drawn_at_most_every_so_often() {
    let mut a = app("redraw");
    a.chat.msgs.push(Turn { user: true, text: "Hi".into(), ..Default::default() });
    a.chat.msgs.push(Turn { user: false, ..Default::default() });
    a.reparse();
    a.busy = Some(Arc::new(AtomicBool::new(false)));
    let _ = a.update(Msg::Engine(Event::Text("One ".into())));
    assert!(!a.undrawn && a.drawn_at.is_some(), "the first words are drawn at once");
    let _ = a.update(Msg::Engine(Event::Text("two ".into())));
    let _ = a.update(Msg::Engine(Event::Text("three".into())));
    assert!(a.undrawn, "words straight after wait for the next drawing");
    assert_eq!(a.chat.msgs[1].text, "One two three", "but none of them is lost");
    let _ = a.update(Msg::ShowNewText);
    assert!(!a.undrawn);
    let _ = a.update(Msg::Engine(Event::Text(" four".into())));
    let _ = a.update(Msg::Engine(Event::Done(None)));
    assert!(!a.undrawn && a.drawn_at.is_none() && a.md.len() == 2);
    // A late reminder after the answer is done changes nothing.
    let _ = a.update(Msg::ShowNewText);
    assert_eq!(a.chat.msgs[1].text, "One two three four");
}

#[test]
fn the_model_gets_ready_while_the_question_is_typed() {
    let mut a = app("ready");
    let m = |id: &str, gb: u64| Model { id: id.into(), name: id.into(), bytes: gb << 30, tools: true, ..Default::default() };
    a.models = vec![m("big", 12), m("small", 3)];
    a.chat.model = "small".into();
    a.get_ready("How do I ", false);
    let (key, _, stop) = a.ready.clone().expect("reading ahead");
    // More words that change nothing: the same reading goes on.
    a.get_ready("How do I fold a ", false);
    assert!(a.ready.as_ref().unwrap().0 == key && !stop.load(Ordering::Relaxed));
    // Words that call for other tools start it again, and end the first.
    a.get_ready("How do I fold a hat, and what's the weather ", false);
    assert!(a.ready.as_ref().unwrap().0 != key && stop.load(Ordering::Relaxed));
    // Never while an answer is on its way, nor for research.
    a.ready = None;
    a.chat.research = true;
    a.get_ready("How do I ", false);
    a.chat.research = false;
    a.busy = Some(Arc::new(AtomicBool::new(false)));
    a.get_ready("How do I ", false);
    assert!(a.ready.is_none());
    // Auto waits until the words tell a quick question from a hard one.
    a.busy = None;
    a.chat.model = "auto".into();
    a.get_ready("Can you ", false);
    assert!(a.ready.is_none());
    a.get_ready("Can you explain ", false);
    assert!(a.ready.as_ref().unwrap().0.contains("|big|"));
    // Unless this chat stays with its model whatever comes next.
    a.ready = None;
    (a.room, a.run_room) = (16 << 30, 40 << 30);
    a.chat.msgs = vec![Turn::ask("Explain tides"), Turn { text: "The moon.".into(), by: format!("{}{}", ai::AUTO_SIGN, a.models[0].label()), ..Default::default() }];
    a.get_ready("And ", false);
    assert!(a.ready.as_ref().unwrap().0.contains("|big|"));
    // One that is picked is loaded before a word is typed.
    let _ = a.update(Msg::PickModel(Pick { id: "small".into(), label: "small".into() }));
    assert!(a.ready.as_ref().unwrap().0.contains("|small|"));
}

#[test]
fn a_model_stays_while_the_answer_is_read() {
    let mut a = app("stay");
    a.focused = true;
    // Nothing was asked yet: nothing to keep.
    let _ = a.update(Msg::Focus(true));
    assert!(!a.stay_due);
    a.in_use = Some(("m".into(), std::time::Instant::now()));
    let _ = a.update(Msg::Focus(true));
    assert!(a.stay_due);
    // Another window is in use when the reminder comes: the memory is let go.
    let _ = a.update(Msg::Focus(false));
    let _ = a.update(Msg::StayReady);
    assert!(!a.stay_due);
    // Back, and half an hour later: not for ever.
    let _ = a.update(Msg::Focus(true));
    assert!(a.stay_due);
    a.in_use = std::time::Instant::now().checked_sub(STAY_READY).map(|t| ("m".into(), t));
    let _ = a.update(Msg::StayReady);
    assert!(!a.stay_due);
}

#[test]
fn streamed_answer_lands_in_the_chat_and_is_saved() {
    let mut a = app("stream");
    a.chat.msgs.push(Turn { user: true, text: "Hi there".into(), ..Default::default() });
    a.chat.title = ai::title_for("Hi there");
    a.chat.msgs.push(Turn { user: false, by: "M 7B".into(), ..Default::default() });
    a.busy = Some(Arc::new(AtomicBool::new(false)));
    a.focused = true;
    let _ = a.update(Msg::Engine(Event::Thinking("hmm".into())));
    let _ = a.update(Msg::Engine(Event::Tool(ai::ToolNote { name: "calculate".into(), words: "Worked out 6*7".into(), ..Default::default() })));
    let _ = a.update(Msg::Engine(Event::Text("It's **42**.".into())));
    let _ = a.update(Msg::Engine(Event::CutShort));
    let _ = a.update(Msg::Engine(Event::Done(None)));
    assert!(a.busy.is_none() && a.chat.msgs.last().unwrap().cut);
    // A long one is summed up now, and the next question's first word still gets the model ready.
    assert_eq!(a.ready.as_ref().unwrap().0, "");
    let early = a.ready.as_ref().unwrap().2.clone();
    a.get_ready("Why is that so, and ", false);
    assert!(!a.ready.as_ref().unwrap().0.is_empty() && early.load(Ordering::Relaxed));
    let m = a.chat.msgs.last().unwrap();
    assert_eq!(m.text, "It's **42**.");
    assert_eq!(m.thinking, "hmm");
    assert_eq!(m.tools.len(), 1);
    assert_eq!(a.md.len(), 2);
    assert!(ai::load_chat(&a.home, &a.chat.id).is_some());
    whole(&a);
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn every_sheet_draws() {
    let mut a = app("sheets");
    for s in [Sheet::Search, Sheet::Settings, Sheet::Models] {
        let _ = a.update(Msg::Sheet(s));
        whole(&a);
    }
    let _ = a.update(Msg::Resized(Size::new(400.0, 800.0)));
    whole(&a);
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn every_settings_part_draws_wide_and_narrow() {
    let mut a = app("settings");
    let _ = a.update(Msg::Sheet(Sheet::Settings));
    for w in [1100.0, 400.0] {
        let _ = a.update(Msg::Resized(Size::new(w, 800.0)));
        for (t, _, _) in TABS {
            let _ = a.update(Msg::SettingsTab(t));
            whole(&a);
        }
    }
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn the_phone_page_shows_a_code_and_the_linked_phones() {
    let mut a = app("phone");
    let d = phone::dir(&a.home);
    std::fs::create_dir_all(&d).unwrap();
    let addon = addons::dir(&a.home, "phone");
    std::fs::create_dir_all(addon.join("core-1/libs")).unwrap();
    std::fs::write(addon.join("core-1/libs/libsimplex.so"), "").unwrap();
    std::fs::write(addon.join(".ready"), "").unwrap();
    let _ = a.update(Msg::OpenSettingsAt(Tab::Phone));
    let _ = a.update(Msg::PrefPhone(true));
    assert!(a.prefs.phone && a.phone.asked > 0, "turning it on asks for the first code");
    assert_eq!(std::fs::read_dir(d.join("asks")).unwrap().count(), 1);
    std::fs::write(d.join("state.json"), r#"{"link":{"address":"https://s.example/i#abc","made":1},"phones":[{"id":3,"name":"Pixel","since":1}],"servers":["smp://k@my.server"]}"#).unwrap();
    let _ = a.update(Msg::Tick);
    assert!(a.phone.code.is_some() && a.phone.asked == 0);
    for w in [1100.0, 400.0] {
        let _ = a.update(Msg::Resized(Size::new(w, 800.0)));
        whole(&a);
    }
    let _ = a.update(Msg::PhoneRemove(3));
    assert!(a.phone.state.phones.is_empty());
    let _ = a.update(Msg::PhoneServers("my.server".into()));
    let _ = a.update(Msg::PhoneServersSave);
    assert!(a.phone.error.as_ref().is_some_and(|e| e.contains("smp://")));
    let _ = a.update(Msg::PhoneServersUsual);
    assert!(a.phone.error.is_none() && a.phone.state.servers.is_empty());
    let _ = a.update(Msg::PhoneUnlink);
    assert!(a.phone.code.is_none());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn a_skill_is_only_kept_when_the_person_saves_it() {
    let mut a = app("skill-offer");
    a.chat.title = "Bills".into();
    a.chat.msgs = vec![Turn::ask("Which bill went up?"), Turn::default()];
    a.reparse();
    a.busy = Some(Arc::new(AtomicBool::new(false)));
    for t in ["search_my_files", "read_file", "read_file", "calculate", "save_file"] {
        let _ = a.update(Msg::Engine(Event::Tool(ai::ToolNote { name: t.into(), words: "Did it".into(), ..Default::default() })));
    }
    let _ = a.update(Msg::Engine(Event::Text("The phone bill.".into())));
    let _ = a.update(Msg::Engine(Event::Done(None)));
    assert!(a.chat.skill_offer && a.skill_card().is_some());
    let mine = |a: &App| sk::all(&a.home).into_iter().filter(|k| !k.builtin).count();
    let draft = sk::Draft { name: "Compare bills".into(), when: "When a bill went up".into(), steps: "1. Read both.".into() };
    let _ = a.update(Msg::SkillWritten(a.chat.id.clone(), Ok(draft.clone())));
    assert!(a.skill_form.is_some() && a.sheet == Sheet::Settings && mine(&a) == 0, "shown, not saved");
    // Cancel: back in the chat, the card still there, nothing kept.
    let _ = a.update(Msg::SkillCancel);
    assert!(a.sheet == Sheet::None && a.skill_card().is_some() && mine(&a) == 0);
    let _ = a.update(Msg::SkillLook);
    let _ = a.update(Msg::SkillSave);
    assert_eq!(mine(&a), 1);
    assert!(a.sheet == Sheet::None && a.skill_card().is_none() && a.notice.as_ref().is_some_and(|n| n.contains("Compare bills")));
    assert!(!ai::load_chat(&a.home, &a.chat.id).unwrap().skill_offer, "answered for good");
    // Written while the person is in another chat: it waits in its own.
    a.chat.skill_offer = true;
    a.chat.skill_seen = 0;
    a.save();
    let first = a.chat.id.clone();
    let _ = a.update(Msg::NewChat);
    let _ = a.update(Msg::SkillWritten(first.clone(), Ok(draft)));
    assert!(a.sheet == Sheet::None && a.skill_form.is_none());
    let _ = a.update(Msg::OpenChat(first));
    assert!(a.skill_card().is_some());
    let _ = a.update(Msg::SkillNotNow);
    assert!(a.skill_card().is_none() && a.skill_draft.is_none() && mine(&a) == 1);
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn a_shown_job_is_looked_over_saved_and_done_again() {
    let mut a = app("shown");
    // Without "Use the computer" there is nothing to repeat it with: say so.
    let _ = a.update(Msg::ShowOnce);
    assert!(a.showing.is_none() && a.sheet == Sheet::Settings && a.notice.as_ref().is_some_and(|n| n.contains("Use the computer")));
    let new = || Showing { over: Default::default(), stop: Default::default(), writing: false, words: String::new() };
    let mine = |a: &App| show::shown(&a.home, &a.prefs).len();
    a.showing = Some(new());
    let _ = a.update(Msg::ShowSeen);
    assert!(a.showing.as_ref().is_some_and(|s| s.writing));
    let draft = sk::Draft { name: "Monthly report".into(), when: "When I ask for my report".into(), steps: "1. Open Files.\n2. Click Reports.".into() };
    let _ = a.update(Msg::ShowWritten(Ok(draft.clone())));
    assert!(a.showing.is_none() && a.skill_form.as_ref().is_some_and(|f| f.shown) && mine(&a) == 0, "nothing is kept before Save");
    let _ = a.update(Msg::SkillSave);
    assert!(mine(&a) == 1 && a.skill_note.as_ref().is_some_and(|n| n.contains("its arrow")));
    // Changed by the person it is still theirs, under a new name too.
    let _ = a.update(Msg::SkillEdit("monthly-report".into()));
    let _ = a.update(Msg::SkillName("Month end".into()));
    let _ = a.update(Msg::SkillSave);
    assert_eq!(show::shown(&a.home, &a.prefs).iter().map(|k| k.name.clone()).collect::<Vec<_>>(), ["month-end"]);
    // Switched off, it stays off under another name. And when the note that
    // it was looked over can't be written, Save works the next time.
    let _ = a.update(Msg::SkillOn("month-end".into(), false));
    let _ = a.update(Msg::SkillEdit("month-end".into()));
    let _ = a.update(Msg::SkillName("Month over".into()));
    // What came with it, or was put beside it, comes along.
    std::fs::write(sk::find(&a.home, "month-end").unwrap().dir.join("words.md"), "mine").unwrap();
    let note = ai::data_dir(&a.home).join("shown.json");
    std::fs::rename(&note, a.home.join("aside")).unwrap();
    std::fs::create_dir(&note).unwrap();
    let _ = a.update(Msg::SkillSave);
    assert!(a.skill_form.as_ref().is_some_and(|f| f.error.is_some()));
    std::fs::remove_dir(&note).unwrap();
    std::fs::rename(a.home.join("aside"), &note).unwrap();
    let _ = a.update(Msg::SkillSave);
    assert!(a.skill_form.is_none() && a.prefs.skills_off == ["month-over"] && ai::load_prefs(&a.home).skills_off == ["month-over"]);
    assert_eq!(sk::extra_files(&sk::find(&a.home, "month-over").unwrap()), ["words.md"]);
    assert!(sk::find(&a.home, "month-end").is_none() && show::is_shown(&a.home, &sk::find(&a.home, "month-over").unwrap()));
    let _ = a.update(Msg::NewChat);
    assert!(a.sheet == Sheet::None, "Ctrl + N leaves the settings");
    // Stopped, or the window closed: nothing comes of it later.
    a.showing = Some(new());
    let over = a.showing.as_ref().unwrap().over.clone();
    let _ = a.update(Msg::ShowStop);
    let _ = a.update(Msg::ShowWritten(Ok(draft)));
    assert!(over.load(Ordering::Relaxed) && a.skill_form.is_none());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn the_drop_folder_is_switched_in_settings() {
    let mut a = app("drop");
    let _ = a.update(Msg::OpenSettingsAt(Tab::Drop));
    assert!(!drop::is_on(&a.home) && !drop::folder(&a.home).exists());
    let _ = a.update(Msg::DropOn(true));
    assert!(drop::is_on(&a.home) && drop::folder(&a.home).join("Done").is_dir() && a.notice.is_none());
    let _ = a.update(Msg::DropKind("notes", false));
    assert!(!drop::kind_on(&a.home, "notes"));
    let _ = a.update(Msg::DropKind("notes", true));
    let _ = a.update(Msg::DropOn(false));
    // Off, the folder and what is in it stay.
    assert!(!drop::is_on(&a.home) && drop::kind_on(&a.home, "notes") && drop::folder(&a.home).is_dir());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn a_job_is_set_changed_and_removed_in_settings() {
    let mut a = app("schedules");
    let _ = a.update(Msg::OpenSettingsAt(Tab::Schedules));
    let _ = a.update(Msg::PlanNew);
    let _ = a.update(Msg::PlanSave);
    assert!(a.plan_form.as_ref().unwrap().error.is_some());
    a.plan_form.as_mut().unwrap().task = text_editor::Content::with_text("Write my weekly review");
    let _ = a.update(Msg::PlanDay(4));
    let _ = a.update(Msg::PlanTime("5".into()));
    let _ = a.update(Msg::PlanSave);
    assert!(a.plan_form.as_ref().unwrap().error.as_ref().unwrap().contains("AM or"));
    let _ = a.update(Msg::PlanTime("5 PM".into()));
    let _ = a.update(Msg::PlanSave);
    assert!(a.plan_form.is_none() && a.plan_note.as_ref().unwrap().contains("Next: "));
    let s = jobs::all(&a.home).remove(0);
    assert_eq!((s.title.as_str(), s.when.words().as_str()), ("Write my weekly review", "Every Friday at 5:00 PM"));
    let _ = a.update(Msg::PlanEdit(s.id.clone()));
    assert_eq!(a.plan_form.as_ref().unwrap().time, "5:00 PM");
    let _ = a.update(Msg::PlanKind(Repeat::Month));
    let _ = a.update(Msg::PlanSave);
    let list = jobs::all(&a.home);
    assert_eq!((list.len(), list[0].when.month_day, list[0].when.days.len()), (1, 1, 0));
    // Every other week, there again when it is changed.
    let _ = a.update(Msg::PlanEdit(s.id.clone()));
    let _ = a.update(Msg::PlanKind(Repeat::OtherWeek));
    let _ = a.update(Msg::PlanDays(vec![4]));
    let _ = a.update(Msg::PlanSave);
    assert_eq!(jobs::all(&a.home)[0].when.words(), "Every other Friday at 5:00 PM");
    let _ = a.update(Msg::PlanEdit(s.id.clone()));
    assert!(a.plan_form.as_ref().unwrap().kind == Repeat::OtherWeek);
    // Once, with the date as people write it.
    let _ = a.update(Msg::PlanKind(Repeat::Once));
    let _ = a.update(Msg::PlanDate("some day".into()));
    let _ = a.update(Msg::PlanSave);
    assert!(a.plan_form.as_ref().unwrap().error.as_ref().unwrap().contains("January 15"));
    let _ = a.update(Msg::PlanDate("tomorrow".into()));
    let _ = a.update(Msg::PlanSave);
    assert!(a.plan_note.as_ref().unwrap().contains("Next: tomorrow"), "{:?}", a.plan_note);
    let _ = a.update(Msg::PlanOn(s.id.clone(), false));
    assert!(!jobs::all(&a.home)[0].on);
    let _ = a.update(Msg::PlanRemove(s.id));
    assert!(jobs::all(&a.home).is_empty());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn spoken_words_go_into_the_box_and_thumbs_are_kept() {
    let mut a = app("voice");
    // The microphone button: what was heard lands in the box, to check.
    a.voice = Some(Voice::new(false, Phase::Hearing));
    let _ = a.update(Msg::HeardText(Ok("What's the weather tomorrow?".into())));
    assert!(a.voice.is_none());
    assert_eq!(a.draft.text().trim(), "What's the weather tomorrow?");
    // Heard but no words: it says so instead of going quiet.
    a.voice = Some(Voice::new(false, Phase::Hearing));
    let _ = a.update(Msg::HeardText(Ok(String::new())));
    assert!(a.voice.is_none());
    assert!(a.notice.as_deref().unwrap_or("").contains("couldn't make out"));
    assert_eq!(a.draft.text().trim(), "What's the weather tomorrow?");
    a.notice = None;
    // The other two ways to talk are in the menu beside the microphone,
    // which goes once one is picked.
    for m in [Msg::Mic, Msg::VoiceMode, Msg::Record] {
        let _ = a.update(Msg::Popup(Popup::Voice));
        whole(&a);
        assert!(a.popup == Popup::Voice);
        let _ = a.update(m);
        assert!(a.popup == Popup::None);
        a.sheet = Sheet::None;
    }
    a.notice = None;
    // Voice mode draws its own panel.
    a.voice = Some(Voice::new(true, Phase::Speaking));
    whole(&a);
    let _ = a.update(Msg::VoiceMode);
    assert!(a.voice.is_none(), "End leaves voice mode");
    // A thumb on an answer is remembered, and pressing it again takes it back.
    a.chat.msgs.push(Turn { user: true, text: "hi".into(), ..Default::default() });
    a.chat.msgs.push(Turn { user: false, text: "Hello there.".into(), ..Default::default() });
    let _ = a.update(Msg::Rate(1, Some(true)));
    assert_eq!(a.chat.msgs[1].liked, Some(true));
    assert_eq!(extras::ratings(&a.home).len(), 1);
    let _ = a.update(Msg::Rate(1, Some(true)));
    assert_eq!(a.chat.msgs[1].liked, None);
    assert!(extras::ratings(&a.home).is_empty());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn what_was_said_is_never_thrown_away_or_cut_in_two() {
    let mut a = app("voice-whole");
    // The button pressed again, when they have finished: it asks for what was
    // said so far instead of letting go of it.
    a.voice = Some(Voice::new(false, Phase::Listening));
    let _ = a.update(Msg::Mic);
    let v = a.voice.as_ref().expect("still there for the words");
    assert!(v.enough.load(Ordering::Relaxed) && !v.stop.load(Ordering::Relaxed));
    let _ = a.update(Msg::Heard(Heard::Ended));
    assert!(a.voice.is_none() && a.notice.is_none(), "nothing was said: it just stops");
    // The words go where the cursor is.
    a.draft = text_editor::Content::with_text("Write to about the fence.");
    a.draft.move_to(text_editor::Cursor { position: text_editor::Position { line: 0, column: 8 }, selection: None });
    a.write_in("Anna");
    assert_eq!(a.draft.text().trim_end(), "Write to Anna about the fence.");
    a.draft.move_to(text_editor::Cursor { position: text_editor::Position { line: 0, column: 9 }, selection: Some(text_editor::Position { line: 0, column: 13 }) });
    a.write_in("Zo\u{eb} and Bo");
    assert_eq!(a.draft.text().trim_end(), "Write to Zo\u{eb} and Bo about the fence.");
    // A box nobody has clicked in: at the end.
    a.draft = text_editor::Content::with_text("Dear Anna,");
    a.write_in("hello.");
    assert_eq!(a.draft.text().trim_end(), "Dear Anna, hello.");
    // In a talk, half a sentence waits for its end.
    a.chat.msgs.clear();
    a.voice = Some(Voice::new(true, Phase::Hearing));
    let _ = a.update(Msg::HeardText(Ok("I would like to change the".into())));
    assert!(a.chat.msgs.is_empty(), "not asked yet");
    let n = a.voice.as_ref().unwrap().wait;
    let _ = a.update(Msg::Heard(Heard::Started));
    let _ = a.update(Msg::HalfOver(n));
    assert_eq!(a.voice.as_ref().unwrap().half.as_deref(), Some("I would like to change the"), "they went on talking");
    // A cough is not the end of it either.
    let _ = a.update(Msg::Heard(Heard::Nothing));
    assert!(a.voice.as_ref().unwrap().half.is_some());
    a.models.clear();
    let _ = a.update(Msg::HeardText(Ok("color of the door.".into())));
    assert_eq!(a.draft.text().trim_end(), "Dear Anna, hello. I would like to change the color of the door.");
    // Nothing more came: it is asked as it is.
    a.draft = text_editor::Content::new();
    a.voice = Some(Voice::new(true, Phase::Hearing));
    let _ = a.update(Msg::HeardText(Ok("so what about the".into())));
    let n = a.voice.as_ref().unwrap().wait;
    let _ = a.update(Msg::HalfOver(n));
    assert_eq!(a.draft.text().trim_end(), "so what about the");
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn words_to_it_while_it_talks_are_not_asked() {
    let mut a = app("asides");
    let busy = Arc::new(AtomicBool::new(false));
    let talking = |a: &mut App, over: bool| {
        a.voice = Some(Voice { before: over.then_some(Phase::Speaking), ..Voice::new(true, Phase::Hearing) });
    };
    a.chat.msgs = vec![Turn::ask("Tell me about Rome.".to_string()), Turn::default()];
    a.chat.msgs[1].text = "Rome was founded long ago.".into();
    talking(&mut a, true);
    let _ = a.update(Msg::HeardText(Ok("Mm-hmm.".into())));
    assert_eq!((a.chat.msgs.len(), a.voice.as_ref().unwrap().before), (2, None));
    a.busy = Some(busy.clone());
    talking(&mut a, true);
    let _ = a.update(Msg::HeardText(Ok("Okay, stop.".into())));
    assert!(busy.load(Ordering::Relaxed) && a.queued.is_none() && a.chat.msgs.len() == 2);
    assert_eq!(a.voice.as_ref().unwrap().phase, Phase::Listening);
    a.busy = None;
    // A card waits: what is said answers it.
    let step = |action: &str| act::Plan { summary: "Add milk".into(), steps: vec![act::Step { action: action.into(), ..Default::default() }], made: 1 };
    a.plan = Some(step("send_email"));
    talking(&mut a, false);
    let _ = a.update(Msg::HeardText(Ok("Yes, go ahead.".into())));
    assert!(!a.plan_running && a.notice.as_deref().unwrap().contains("press"));
    a.plan = Some(step("add_todo"));
    let _ = a.update(Msg::HeardText(Ok("No, never mind.".into())));
    assert!(a.plan.is_none() && a.chat.msgs.len() == 2);
    a.plan = Some(step("add_todo"));
    talking(&mut a, false);
    let _ = a.update(Msg::HeardText(Ok("Yes, go ahead.".into())));
    assert!(a.plan_running);
    a.plan = None;
    a.plan_running = false;
    // At the computer it asks only before what can't be undone: a press.
    a.computer = Some(pc::Session { task: "Send the letter".into(), ..Default::default() });
    a.notice = None;
    talking(&mut a, false);
    let _ = a.update(Msg::HeardText(Ok("Yes, go ahead.".into())));
    assert!(!a.computer_running && a.computer.is_some() && a.notice.as_deref().unwrap().contains("press"));
    a.computer = None;
    let _ = a.update(Msg::HeardText(Ok("Goodbye.".into())));
    assert!(a.voice.is_none());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn lists_carry_on_in_the_box_and_dictation_can_paste() {
    let mut a = app("lists");
    let typed = |a: &mut App, s: &str| {
        for c in s.chars() {
            let _ = a.update(Msg::Draft(text_editor::Action::Edit(text_editor::Edit::Insert(c))));
        }
    };
    typed(&mut a, "Thoughts:");
    let _ = a.update(Msg::Draft(text_editor::Action::Edit(text_editor::Edit::Enter)));
    typed(&mut a, "- one");
    assert_eq!(a.draft.text().trim_end(), "Thoughts:\n\u{2022} one", "a dash and a space become a bullet");
    let _ = a.update(Msg::EnterKey);
    typed(&mut a, "two");
    assert_eq!(a.draft.text().trim_end(), "Thoughts:\n\u{2022} one\n\u{2022} two", "Return starts the next bullet");
    let _ = a.update(Msg::EnterKey);
    let _ = a.update(Msg::EnterKey);
    assert_eq!(a.draft.text().trim_end(), "Thoughts:\n\u{2022} one\n\u{2022} two", "Return on an empty bullet ends the list");
    assert!(a.busy.is_none(), "nothing was sent");
    assert_eq!(discovery_core::localai::from_box(a.draft.text().trim()), "Thoughts:\n- one\n- two");
    // A sent question with a list is drawn as one.
    a.chat.msgs.push(Turn { user: true, text: "Thoughts:\n- one\n- two".into(), ..Default::default() });
    a.reparse();
    assert!(matches!(a.md[0].last(), Some(markdown::Item::List { .. })));
    whole(&a);
    // Shift + Return is a new line; pasting (Handy uses Shift + Insert) is COSMIC's own.
    let kp = |key: keyboard::Key, modifiers| text_editor::KeyPress { modified_key: key.clone(), physical_key: keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified), key, modifiers, text: None, status: text_editor::Status::Focused { is_hovered: false } };
    assert!(matches!(composer_keys(kp(keyboard::Key::Named(keyboard::key::Named::Enter), keyboard::Modifiers::SHIFT)), Some(text_editor::Binding::Enter)));
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn editing_a_question_drops_what_came_after() {
    let mut a = app("edit");
    a.chat.msgs.push(Turn { user: true, text: "one".into(), ..Default::default() });
    a.chat.msgs.push(Turn { user: false, text: "a".into(), ..Default::default() });
    a.chat.msgs.push(Turn { user: true, text: "two".into(), ..Default::default() });
    a.chat.msgs.push(Turn { user: false, text: "b".into(), ..Default::default() });
    let _ = a.update(Msg::EditStart(0));
    a.editing.as_mut().unwrap().1 = text_editor::Content::with_text("uno");
    let _ = a.update(Msg::EditSend);
    // Another question comes after it: that isn't thrown away unasked.
    assert_eq!((a.chat.msgs.len(), a.popup == Popup::Sure), (4, true));
    let _ = a.update(Msg::SureYes);
    // The question, then the new answer being written.
    assert_eq!(a.chat.msgs.len(), 2);
    assert_eq!(a.chat.msgs[0].text, "uno");
    if let Some(s) = &a.busy {
        s.store(true, Ordering::Relaxed);
    }
    let _ = std::fs::remove_dir_all(&a.home);

}

#[test]
fn a_new_window_keeps_the_place_in_the_chat() {
    let mut a = app("place");
    let _ = a.update(Msg::ChatScrolled(900.0, 0.0));
    let _ = a.update(Msg::ChatScrolled(300.0, 600.0));
    assert!(!a.follow_reply);
    // Closed and opened again: the new window says that it is at the top.
    let _ = a.open_window();
    let _ = a.update(Msg::ChatScrolled(0.0, 900.0));
    assert!(a.opening.is_none() && a.chat_offset == 300.0);
    // From then on it is him scrolling.
    let _ = a.update(Msg::ChatScrolled(900.0, 0.0));
    assert!(a.follow_reply);
    let _ = std::fs::remove_dir_all(&a.home);
}

pub(super) fn found(n: usize) -> Found {
    Found { dir: "/mnt/Big/AI Models/Ollama".into(), models: (0..n).map(|i| format!("qwen{i}:35b-a3b")).collect(), bytes: n as u64 * 20_000_000_000, broken: Vec::new() }
}

pub(super) fn picked(there: usize, here: usize, free: u64) -> Look {
    Look { engine: "/mnt/Big/AI Models/Ollama".into(), there: found(there), here: found(here), copy: here as u64 * 20_000_000_000, free, reinstall: Reinstall::Kept, drive: "Big".into(), extras: true }
}

#[test]
fn models_can_be_moved_and_picked_up_again() {
    let mut a = app("place");
    let _ = a.update(Msg::Sheet(Sheet::Models));
    whole(&a);
    for (there, here, free) in [(0, 7, 900_000_000_000), (5, 0, 900_000_000_000), (5, 2, 1_000_000_000)] {
        let _ = a.update(Msg::Place(place::PlaceMsg::Looked("/mnt/Big".into(), Ok(picked(there, here, free)))));
        assert!(a.place_ask.is_some());
        whole(&a);
    }
    let _ = a.update(Msg::Place(place::PlaceMsg::Cancel));
    assert!(a.place_ask.is_none());
    let _ = a.update(Msg::Place(place::PlaceMsg::Looked("/mnt/Big".into(), Ok(picked(0, 3, u64::MAX)))));
    let _ = a.update(Msg::Place(place::PlaceMsg::Go));
    let _ = a.update(Msg::Place(place::PlaceMsg::Progress(20_000_000_000, 60_000_000_000, "Copying".into())));
    whole(&a);
    // No download meanwhile, and closing the window lets it finish.
    let _ = a.update(Msg::PullNow("qwen3.5:2b".into()));
    assert!(a.pulling.is_none() && a.at_work());
    let _ = a.update(Msg::Place(place::PlaceMsg::Stop));
    let _ = a.update(Msg::Place(place::PlaceMsg::Done(Err("stopped".into()))));
    assert!(a.moving.is_none() && a.notice.as_deref().unwrap().contains("carry on"));
    // A fresh install finds the models on the other drive, or says which drive is missing.
    let _ = a.update(Msg::Place(place::PlaceMsg::Read(place::Place { shown: "/var/lib/ollama".into(), others: vec![found(6)], left: Some(("/mnt/Old/Ollama".into(), 1_000_000_000)), reinstall: Some(Reinstall::Gone), free: 5_000_000_000, ..Default::default() })));
    whole(&a);
    let _ = std::fs::remove_dir_all(&a.home);
}

/// Lesson mode from the first word to the last step.
#[test]
fn a_lesson_is_asked_for_taken_and_kept() {
    use super::lesson::Do;
    use discovery_core::localai_lesson::{Kind, Learn, Lesson, Step, Stop};
    let mut a = app("lesson");
    let words = |a: &mut App, t: &str| a.draft = text_editor::Content::with_text(t);
    // Switched on, the next question is a subject; once.
    let _ = a.update(Msg::Research);
    let _ = a.update(Msg::Lesson(Do::Mode));
    assert!(a.chat.learning && !a.chat.research);
    words(&mut a, "chemistry");
    let _ = a.update(Msg::Send);
    assert_eq!(a.chat.msgs[0].learn, Learn::Topic);
    assert!(!a.chat.learning && a.making_lesson());
    let stop = |t: &str| Stop { title: t.into(), question: "Why?".into(), page: t.into(), ..Default::default() };
    let _ = a.update(Msg::Engine(Event::Lesson(Box::new(Lesson { topic: "Chemistry".into(), stops: vec![stop("Atom"), stop("Water")], ..Default::default() }))));
    // Nothing on the card can be pressed while it is being made.
    let _ = a.update(Msg::Lesson(Do::Open(0)));
    assert_eq!(a.chat.msgs.len(), 2);
    let _ = a.update(Msg::Engine(Event::Text("Here are 2 short lessons.".into())));
    let _ = a.update(Msg::Engine(Event::Done(None)));
    assert!(!a.chat.skill_offer && a.lesson_card().is_some());
    let _ = a.update(Msg::Lesson(Do::Open(1)));
    assert_eq!((a.chat.msgs[2].learn, a.chat.msgs[2].text.as_str()), (Learn::Open(1), "Lesson 2: Water"));
    let mut l = a.chat.lesson.clone().unwrap();
    let step = |kind, answer: &str| Step { kind, text: "It is ____ then".into(), quote: "q".into(), options: if kind == Kind::Choice { vec!["wet".into(), "dry".into()] } else { vec![] }, answer: answer.into(), ..Default::default() };
    (l.open, l.steps, l.turns) = (Some(1), vec![step(Kind::Say, ""), step(Kind::Choice, "wet"), step(Kind::Fill, "liquid")], vec![0, 1, 2]);
    let _ = a.update(Msg::Engine(Event::Lesson(l)));
    let _ = a.update(Msg::Engine(Event::Done(None)));
    let press = |a: &mut App, d: Do| { let _ = a.update(Msg::Lesson(d)); };
    press(&mut a, Do::On);
    press(&mut a, Do::On); // not before it is answered
    press(&mut a, Do::Pick(1));
    press(&mut a, Do::Pick(0)); // the first answer counts
    assert_eq!(a.chat.lesson.as_ref().unwrap().given.as_ref().map(|g| g.right), Some(false));
    press(&mut a, Do::On);
    press(&mut a, Do::Type("Liquid ".into()));
    press(&mut a, Do::Check);
    press(&mut a, Do::On);
    // The missed one comes back. Closed and opened again, it is still there.
    let id = a.chat.id.clone();
    let saved = ai::load_chat(&a.home, &id).unwrap();
    assert_eq!(saved.lesson.as_ref().unwrap().missed, [1]);
    press(&mut a, Do::Pick(0));
    press(&mut a, Do::On);
    let saved = ai::load_chat(&a.home, &id).unwrap().lesson.unwrap();
    assert!(saved.finished() && saved.stops[1].done && !saved.stops[0].done);
    assert_eq!((saved.score(), saved.next()), ((1, 2), Some(0)));
    // A lesson that is there opens again without a model.
    let n = a.chat.msgs.len();
    press(&mut a, Do::Open(1));
    assert_eq!((a.chat.msgs.len(), a.chat.lesson.as_ref().unwrap().at), (n, 0));
    // "Lesson 2: …" made into a question is one; the lesson stays beside it.
    let at = a.chat.msgs.iter().position(|m| matches!(m.learn, Learn::Open(_))).unwrap();
    a.editing = Some((at, text_editor::Content::with_text("What is magma?")));
    let _ = a.update(Msg::EditSend);
    assert_eq!((a.chat.msgs[at].learn, a.chat.lesson.is_some()), (Learn::No, true));
    a.busy = None;
    // The question the lessons were made for, changed: they go with it.
    a.editing = Some((0, text_editor::Content::with_text("Rainbows")));
    let _ = a.update(Msg::EditSure);
    assert_eq!((a.chat.msgs[0].learn, a.chat.lesson.is_none()), (Learn::Topic, true));
    a.busy = None;
    // Asked for in words, in a chat of its own; other questions stay ordinary.
    let _ = a.update(Msg::NewChat);
    assert!(a.chat.lesson.is_none());
    assert_eq!(a.learn_of("Teach me about volcanoes", false), Learn::Maybe);
    assert_eq!(a.learn_of("Teach me about volcanoes", true), Learn::No);
    assert_eq!(a.learn_of("Why do volcanoes erupt?", false), Learn::No);
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn tidying_movies_always_ends_with_a_report() {
    let r = super::movies::to_the_end(|| panic!("a fault"));
    assert!(r.stopped && r.problems.len() == 1);
    let one = discovery_core::localai_movies::Report { renamed: 1, ..Default::default() };
    assert_eq!(super::movies::to_the_end(|| one.clone()), one);
}

/// Tidy movies: what is ticked, picked and typed is what gets done, and
/// nothing can be changed while it works.
#[test]
fn movies_are_done_as_shown() {
    use super::movies::MoviesMsg as M;
    use discovery_core::localai_movies as mv;
    let mut a = app("movies");
    let d = a.home.join("Films");
    std::fs::create_dir_all(&d).unwrap();
    for f in ["Heat.1995.1080p.mkv", "Alien.1979.1080p.mkv", "beach.mp4", "Up (2009).mkv"] {
        std::fs::write(d.join(f), f).unwrap();
        std::fs::File::options().write(true).open(d.join(f)).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600)).unwrap();
    }
    let _ = a.update(Msg::Sheet(Sheet::Movies));
    let _ = a.update(Msg::Movies(M::Picked(Some(d.clone()))));
    let found = mv::look(&d, &AtomicBool::new(false)).unwrap();
    // A look that was overtaken doesn't count.
    let _ = a.update(Msg::Movies(M::Found(99, Ok(mv::Found::default()))));
    let _ = a.update(Msg::Movies(M::Found(1, Ok(found))));
    let _ = a.update(Msg::Movies(M::Inside(1, vec![])));
    let to = |a: &App| a.movies.todo().into_iter().filter_map(|t| t.to).collect::<Vec<_>>();
    assert_eq!(to(&a), ["Alien (1979)", "Heat (1995)"]);
    let _ = a.update(Msg::Movies(M::Tick(d.join("Alien.1979.1080p.mkv"), false)));
    let _ = a.update(Msg::Movies(M::Edit(d.join("beach.mp4"))));
    let _ = a.update(Msg::Movies(M::Typed("The Beach (2000)".into())));
    let _ = a.update(Msg::Movies(M::TypedDone));
    assert_eq!(to(&a), ["The Beach (2000)", "Heat (1995)"]);
    // No key yet: the switch asks for one, and nothing is looked for.
    let _ = a.update(Msg::Movies(M::Online(true)));
    assert!(a.movies.todo().iter().all(|t| !t.subtitles));
    let list = a.movies.todo();
    let _ = a.update(Msg::Movies(M::Go));
    assert!(a.movies.busy() && a.at_work());
    let _ = a.update(Msg::Movies(M::Tick(d.join("Heat.1995.1080p.mkv"), false)));
    assert_eq!(a.movies.todo(), list);
    let r = mv::tidy_all(&a.home, &list, mv::How::default(), &AtomicBool::new(false), &mut |_, _| {});
    let _ = a.update(Msg::Movies(M::Done(r)));
    assert!(!a.movies.busy() && d.join("The Beach (2000).mp4").exists() && d.join("Heat (1995).mkv").exists() && d.join("Alien.1979.1080p.mkv").exists());
    let id = mv::last(&a.home).unwrap().id;
    mv::undo(&a.home, &id).unwrap();
    assert!(d.join("beach.mp4").exists());
    let _ = std::fs::remove_dir_all(&a.home);
}

/// A job's answer that another program wrote into a chat while it was open
/// here stays, whichever switch is pressed first (5.161).
#[test]
fn a_switch_does_not_wipe_an_answer_that_came_in_meanwhile() {
    for (n, press) in [Msg::PickEffort(EFFORTS[2]), Msg::Research, Msg::Rate(1, Some(true)), Msg::ChatTool("search", false)].into_iter().enumerate() {
        let mut a = app(&format!("switch-{n}"));
        a.chat.msgs = vec![Turn::ask("How far is the moon?"), Turn { text: "Far.".into(), ..Default::default() }];
        a.save();
        let id = a.chat.id.clone();
        let mut there = ai::load_chat(&a.home, &id).unwrap();
        there.msgs.push(Turn::ask("And tonight?"));
        there.msgs.push(Turn { text: "Rise at nine.".into(), by: "M \u{b7} overnight".into(), at: 5, ..Default::default() });
        ai::save_chat(&a.home, &there).unwrap();
        let _ = a.update(press);
        assert!(ai::load_chat(&a.home, &id).unwrap().msgs.iter().any(|m| m.text == "Rise at nine."), "{n}");
        assert!(a.chat.msgs.iter().any(|m| m.text == "Rise at nine."), "{n}");
        let _ = std::fs::remove_dir_all(&a.home);
    }
}

/// What was done after an OK is told in its own chat, also when the person
/// went on to another one and an answer is being written in the first (5.161).
#[test]
fn a_report_reaches_the_chat_that_is_answered_elsewhere() {
    let mut a = app("report-elsewhere");
    let mut old = Chat::new("", "m:7b", 1);
    (old.title, old.msgs) = ("Old".into(), vec![Turn::ask("old question"), Turn { text: "old answer".into(), ..Default::default() }]);
    ai::save_chat(&a.home, &old).unwrap();
    a.chat.title = "Files".into();
    a.chat.msgs = vec![Turn::ask("Tidy my files"), Turn { text: "Here is a plan.".into(), files: vec!["/p/game.html".into()], ..Default::default() }, Turn::ask("And why?"), Turn::default()];
    a.reparse();
    a.busy = Some(Arc::new(AtomicBool::new(false)));
    let files = a.chat.id.clone();
    let _ = a.update(Msg::OpenChat(old.id.clone()));
    let _ = a.update(Msg::PlanDone(files.clone(), Vec::new()));
    let _ = a.update(Msg::ComputerDone(files.clone(), "Opened the calculator.".into()));
    let _ = a.update(Msg::AndroidMade(files.clone(), "/p/game.html".into(), Ok("/p/game.apk".into())));
    let _ = a.update(Msg::Engine(Event::Text("Because.".into())));
    let _ = a.update(Msg::Engine(Event::Done(None)));
    let c = ai::load_chat(&a.home, &files).unwrap();
    let said = |w: &str| c.msgs.iter().position(|m| m.text.contains(w));
    assert!(said("already gone").is_some() && said("calculator").is_some(), "{:?}", c.msgs);
    assert!(said("calculator") < said("And why?"));
    assert_eq!(c.msgs.last().unwrap().text, "Because.");
    assert!(c.msgs[1].files.iter().any(|f| f.ends_with("game.apk")));
    assert_eq!(ai::load_chat(&a.home, &old.id).unwrap().msgs.len(), 2);
    let _ = std::fs::remove_dir_all(&a.home);
}

/// Nothing says "done" when it wasn't, and nothing fails without a word (5.161).
#[test]
fn what_could_not_be_done_is_said() {
    let mut a = app("say-so");
    let mut c = Chat::new("", "m:7b", 1);
    (c.title, c.msgs) = ("Trip".into(), vec![Turn::ask("Where to?"), Turn { text: "Rome.".into(), ..Default::default() }]);
    ai::save_chat(&a.home, &c).unwrap();
    a.refresh_lists();
    let file = ai::data_dir(&a.home).join(format!("chats/{}.json", c.id));
    std::fs::write(&file, "{").unwrap();
    let mut says = |m: Msg, w: &str| {
        a.notice = None;
        let _ = a.update(m);
        assert!(a.notice.as_deref().is_some_and(|n| n.contains(w)), "{w}: {:?}", a.notice);
    };
    says(Msg::OpenChat(c.id.clone()), "can't be read");
    says(Msg::MoveChat(c.id.clone(), String::new()), "couldn't");
    says(Msg::PinChatId(c.id.clone()), "couldn't");
    let _ = says;
    a.renaming = Some((c.id.clone(), "Italy".into()));
    a.notice = None;
    let _ = a.update(Msg::RenameDone);
    assert!(a.notice.as_deref().is_some_and(|n| n.contains("couldn't")));
    std::fs::write(ai::data_dir(&a.home).join("projects"), "").unwrap();
    a.notice = None;
    let _ = a.update(Msg::NewProject);
    assert!(a.notice.as_deref().is_some_and(|n| n.contains("couldn't")));
    a.notice = None;
    let _ = a.update(Msg::ToolFile(Some(a.home.join("gone.json"))));
    assert!(a.notice.as_deref().is_some_and(|n| n.contains("couldn't")));
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn what_was_typed_for_a_project_stays_however_it_is_left() {
    let mut a = app("project-left");
    let _ = a.update(Msg::NewProject);
    let Sheet::Project(id) = a.sheet.clone() else { panic!("it opens") };
    // Pressed again before anything was done with it: no second empty one.
    let _ = a.update(Msg::NewProject);
    assert_eq!((ai::list_projects(&a.home).len(), &a.sheet), (1, &Sheet::Project(id.clone())));
    let _ = a.update(Msg::ProjName("Garden".into()));
    a.proj_text = text_editor::Content::with_text("Zone 5b");
    let _ = a.update(Msg::Escape);
    let p = ai::load_project(&a.home, &id).unwrap();
    assert_eq!((a.sheet == Sheet::None, p.name.as_str(), p.instructions.as_str()), (true, "Garden", "Zone 5b"));
    // Another project, chat or page.
    let _ = a.update(Msg::Sheet(Sheet::Project(id.clone())));
    let _ = a.update(Msg::ProjName("Balcony".into()));
    let _ = cosmic::Application::update(&mut a, Msg::NewProject);
    assert_eq!(ai::load_project(&a.home, &id).unwrap().name, "Balcony");
    assert_eq!(ai::list_projects(&a.home).len(), 2);
    // An emptied name isn't kept, and a deleted project stays gone.
    let _ = a.update(Msg::Sheet(Sheet::Project(id.clone())));
    let _ = a.update(Msg::ProjName(" ".into()));
    let _ = a.update(Msg::Sheet(Sheet::None));
    assert_eq!(ai::load_project(&a.home, &id).unwrap().name, "Balcony");
    let _ = a.update(Msg::Sheet(Sheet::Project(id.clone())));
    let _ = a.update(Msg::ProjName("Gone".into()));
    let _ = a.update(Msg::ProjDelete);
    assert!(ai::load_project(&a.home, &id).is_none());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn half_written_jobs_and_skills_wait_while_another_page_is_open() {
    let mut a = app("half-written");
    let _ = a.update(Msg::OpenSettingsAt(Tab::Schedules));
    let _ = a.update(Msg::PlanNew);
    // Nothing typed yet: it closes.
    let _ = a.update(Msg::SettingsTab(Tab::Models));
    assert!(a.plan_form.is_none());
    let _ = a.update(Msg::PlanNew);
    let _ = a.update(Msg::PlanName("Water plants".into()));
    let _ = a.update(Msg::SkillNew);
    let _ = a.update(Msg::SkillWhen("When I ask for a recipe".into()));
    let _ = a.update(Msg::SettingsTab(Tab::Models));
    let _ = a.update(Msg::Sheet(Sheet::None));
    let _ = a.update(Msg::Start(Start::Daily));
    assert!(a.tab == Tab::Schedules && a.plan_form.as_ref().is_some_and(|f| f.name == "Water plants"));
    assert!(a.skill_form.as_ref().is_some_and(|f| f.when == "When I ask for a recipe"));
    let _ = a.update(Msg::PlanCancel);
    let _ = a.update(Msg::SkillCancel);
    assert!(a.plan_form.is_none() && a.skill_form.is_none());
    // What is wrong with a calendar's address is said beside it.
    let _ = a.update(Msg::CalText("my calendar".into()));
    let _ = a.update(Msg::CalAdd);
    assert!(a.mail.cal_error.is_some() && a.mail.error.is_none());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn a_notice_waits_until_somebody_looks() {
    let mut a = app("notice-waits");
    let long_ago = std::time::Instant::now() - std::time::Duration::from_secs(9);
    let words = "Download stopped.".to_string();
    a.notice = Some(words.clone());
    a.notice_seen = Some((words.clone(), long_ago));
    a.focused = false;
    let _ = a.update(Msg::Tick);
    assert_eq!(a.notice.as_ref(), Some(&words));
    a.focused = true;
    let _ = a.update(Msg::Tick);
    assert!(a.notice.is_some(), "its time starts now");
    a.notice_seen = Some((words, long_ago));
    let _ = a.update(Msg::Tick);
    assert!(a.notice.is_none());
    // Long words get the time it takes to read them.
    let long = "word ".repeat(40);
    a.notice = Some(long.clone());
    a.notice_seen = Some((long, long_ago));
    let _ = a.update(Msg::Tick);
    assert!(a.notice.is_some());
    // Enter while it answers says why nothing is sent.
    a.busy = Some(Arc::new(AtomicBool::new(false)));
    a.draft = text_editor::Content::with_text("and roots?");
    let _ = a.update(Msg::Send);
    assert!(a.notice.as_ref().is_some_and(|n| n.contains("Still answering")) && a.draft.text().contains("roots"));
    a.busy = None;
    // A starter pressed twice writes its words once.
    a.draft = text_editor::Content::new();
    let _ = a.update(Msg::Start(Start::Writing));
    let once = a.draft.text();
    let _ = a.update(Msg::Start(Start::Writing));
    assert_eq!(a.draft.text(), once);
    // A name that couldn't be fetched can be put right.
    a.pull_name = "qwen3.5:2bb".into();
    a.pulling = Some(("qwen3.5:2bb".into(), 0, 0, Arc::new(AtomicBool::new(false))));
    let _ = a.update(Msg::Pulled(PullEvent::Done(Some("There's no model called qwen3.5:2bb.".into()))));
    assert_eq!(a.pull_name, "qwen3.5:2bb");
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn a_new_chat_is_seen_when_it_is_asked_for() {
    let mut a = app("new-chat-seen");
    let _ = a.update(Msg::OpenSettingsAt(Tab::Models));
    let _ = a.update(Msg::NewChat);
    assert_eq!(a.sheet, Sheet::None);
    let _ = a.update(Msg::NewProject);
    let _ = a.update(Msg::TempChat);
    assert!(a.sheet == Sheet::None && a.chat.temporary);
    // The Today list stays beside the chat where there is room for both.
    a.width = 1400.0;
    a.place_beside();
    let _ = a.update(Msg::Sheet(Sheet::Today));
    let _ = a.update(Msg::NewChat);
    assert_eq!(a.sheet, Sheet::Today);
    a.width = 600.0;
    a.place_beside();
    let _ = a.update(Msg::NewChat);
    assert_eq!(a.sheet, Sheet::None);
    // The keyboard leaving a chat's name keeps it; Esc doesn't, nor stops an answer.
    a.renaming = Some(("x".into(), "New name".into()));
    let stop = Arc::new(AtomicBool::new(false));
    a.busy = Some(stop.clone());
    let _ = a.update(Msg::Escape);
    assert!(a.renaming.is_none() && !stop.load(Ordering::Relaxed));
    let _ = std::fs::remove_dir_all(&a.home);
}

/// A fault nobody thought of, in the middle of an answer: the window hears
/// that it ended, keeps what came, and can be asked again. (It used to close.)
#[test]
fn an_answer_that_trips_leaves_the_window_usable() {
    let mut a = app("trips");
    a.chat.msgs = vec![Turn::ask("What is a comet?"), Turn::default()];
    a.busy = Some(Arc::new(AtomicBool::new(false)));
    let (tx, mut rx) = iced::futures::channel::mpsc::unbounded();
    let images = a.images.clone();
    std::thread::spawn(move || answer_or_say(&tx, |tell| {
        let _in_use = images;
        tell(Event::Text("A ball of".into()));
        panic!("a test");
    })).join().expect("the fault stays inside");
    while let Ok(e) = rx.try_recv() {
        let _ = a.step(Msg::Engine(e));
    }
    assert!(a.busy.is_none() && !a.answering());
    let last = a.chat.msgs.last().unwrap();
    assert!(last.text == "A ball of" && last.error.contains("Try again") && !last.stopped, "{last:?}");
    assert!(a.can_retry());
    // It is on the drive as well, and the window draws it.
    assert_eq!(ai::load_chat(&a.home, &a.chat.id).unwrap().msgs.last().unwrap().text, "A ball of");
    let _ = a.messages_view();
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn a_paused_download_waits_with_its_resume_button() {
    let mut a = app("paused");
    a.prefs = Prefs::default();
    let _ = a.update(Msg::PullNow("m:7b".into()));
    assert!(a.pulling.is_some());
    let _ = a.update(Msg::Pulled(PullEvent::File("sha256:aa".into())));
    let _ = a.update(Msg::Pulled(PullEvent::Progress(30, 90)));
    // The power goes now: it is known all the same.
    let kept = ai::halves(&a.home);
    assert!(kept.len() == 1 && kept[0].done == 30 && kept[0].files == ["sha256:aa"]);
    let _ = a.update(Msg::Pulled(PullEvent::Progress(32, 90)));
    let _ = a.update(Msg::PullPause);
    assert!(a.pulling.as_ref().unwrap().3.load(Ordering::Relaxed));
    let _ = a.update(Msg::Pulled(PullEvent::Done(Some(ai::STOPPED.into()))));
    assert!(a.pulling.is_none() && a.notice.is_none());
    assert_eq!(ai::halves(&a.home), [ai::Half { id: "m:7b".into(), done: 32, total: 90, files: vec!["sha256:aa".into()] }]);
    // Resume goes on from there, and only that one is going.
    let _ = a.update(Msg::PullNow("m:7b".into()));
    assert!(a.pulling.as_ref().is_some_and(|p| (p.1, p.2) == (32, 90)) && a.halves.len() == 1);
    // Offline for long: what came is kept, and it says so.
    let _ = a.update(Msg::Pulled(PullEvent::Done(Some("The download couldn't reach ollama.com.".into()))));
    assert!(a.notice.is_some() && a.halves.len() == 1);
    // Pause pressed as it finished: it is finished.
    let _ = a.update(Msg::PullNow("m:7b".into()));
    let _ = a.update(Msg::PullPause);
    let _ = a.update(Msg::Pulled(PullEvent::Done(None)));
    assert!(a.halves.is_empty() && ai::halves(&a.home).is_empty());
    // A name that doesn't exist leaves nothing behind.
    let _ = a.update(Msg::PullNow("nope".into()));
    let _ = a.update(Msg::Pulled(PullEvent::Done(Some("There's no model called nope.".into()))));
    assert!(a.halves.is_empty());
    // Removed: only once its pieces are gone. Got elsewhere: it isn't listed.
    a.halves = vec![ai::Half { id: "x:1b".into(), done: 1, total: 2, files: Vec::new() }, ai::Half { id: "y".into(), done: 1, total: 2, files: Vec::new() }];
    // A removal can't run at the same time as a download or another removal.
    let _ = a.update(Msg::PullNow("y".into()));
    let _ = a.update(Msg::PullDrop("x:1b".into()));
    assert!(a.pull_dropping.is_none());
    let _ = a.update(Msg::PullPause);
    let _ = a.update(Msg::Pulled(PullEvent::Done(Some(ai::STOPPED.into()))));
    let _ = a.update(Msg::PullDrop("x:1b".into()));
    assert_eq!(a.pull_dropping.as_deref(), Some("x:1b"));
    let _ = a.update(Msg::PullNow("y".into()));
    assert!(a.pulling.is_none());
    let _ = a.update(Msg::PullDropped("x:1b".into(), false));
    assert_eq!(a.halves.len(), 2);
    let _ = a.update(Msg::PullDrop("x:1b".into()));
    let _ = a.update(Msg::PullDropped("x:1b".into(), true));
    a.scan_again = false;
    let _ = a.update(Msg::Loaded(vec![Model { id: "y:latest".into(), ..Default::default() }]));
    assert!(a.halves.is_empty());
    let _ = std::fs::remove_dir_all(&a.home);
}

/// With the side put away its "Back to chats" is out of sight too.
#[test]
fn settings_has_a_way_back_in_a_slim_window() {
    let mut a = app("way-back");
    let _ = a.update(Msg::OpenSettingsAt(Tab::General));
    a.core.nav_bar_set_toggled(true);
    assert!(cosmic::Application::header_start(&a).is_empty());
    a.core.nav_bar_set_toggled(false);
    assert_eq!(cosmic::Application::header_start(&a).len(), 1);
}

#[test]
fn a_tool_taken_out_while_it_is_asked_stays_out() {
    let mut a = app("mcp-out");
    let x = |n: &str| ai::ExtraTool { name: n.into(), kind: "mcp".into(), url: format!("http://127.0.0.1:1/{n}"), token: String::new() };
    a.prefs.extra_tools = vec![x("one"), x("two")];
    a.mcp.name = "half typed".into();
    let _ = a.update(Msg::McpRefresh(0));
    let _ = a.update(Msg::RemoveTool(0));
    let _ = a.update(Msg::McpRefreshed("one".into(), Ok(3)));
    assert!(a.prefs.extra_tools.len() == 1 && !a.mcp.busy && a.notice.is_none());
    let _ = a.update(Msg::McpRefreshed("two".into(), Ok(1)));
    assert!(a.notice.as_deref().is_some_and(|n| n.contains("1 tool.")) && a.mcp.name == "half typed");
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn a_folded_line_opens_where_something_went_wrong_and_closes_once_done() {
    let mut a = app("folds");
    let _ = a.update(Msg::OpenSettingsAt(Tab::Checkins));
    assert!(a.unfolded.is_empty());
    a.mail.preset = "gmail";
    let _ = a.update(Msg::MailSaved(Err("That password wasn't accepted.".into())));
    assert!(a.unfolded.contains("mail"));
    let _ = a.update(Msg::Fold("calendar"));
    let _ = a.update(Msg::CalText("not an address".into()));
    let _ = a.update(Msg::CalAdd);
    assert!(a.unfolded.contains("calendar") && a.mail.cal_error.is_some());
    let _ = a.update(Msg::CalText("https://cal.example/mine.ics".into()));
    let _ = a.update(Msg::CalAdd);
    assert!(!a.unfolded.contains("calendar") && a.account.calendars.len() == 1);
    let x = ai::ExtraTool { name: "one".into(), kind: "mcp".into(), url: "http://127.0.0.1:1/one".into(), token: String::new() };
    let _ = a.update(Msg::McpAdded(x.clone(), Err("It didn't answer.".into())));
    assert!(a.unfolded.contains("own-tool"));
    let _ = a.update(Msg::McpAdded(x, Ok(2)));
    assert!(!a.unfolded.contains("own-tool"));
    // Each opens and closes by a press, at every width.
    for w in [1100.0, 400.0] {
        let _ = a.update(Msg::Resized(Size::new(w, 800.0)));
        for (tab, lines) in [(Tab::Checkins, vec!["mail", "calendar"]), (Tab::Tools, vec!["own-tool"]), (Tab::General, vec!["keys"])] {
            let _ = a.update(Msg::OpenSettingsAt(tab));
            a.unfolded.clear();
            whole(&a);
            for l in &lines {
                let _ = a.update(Msg::Fold(l));
            }
            whole(&a);
        }
    }
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn a_made_files_menu_opens_on_one_card_and_closes_once_used() {
    let mut a = app("file-menu");
    let f = a.home.join("Tip calculator.html").display().to_string();
    let _ = a.update(Msg::RowMenu(Popup::File, 1, f.clone()));
    assert!(a.popup == Popup::File && a.row_menu == (1, f.clone()));
    // The same file under another answer: its menu moves there.
    let _ = a.update(Msg::RowMenu(Popup::File, 3, f.clone()));
    assert!(a.popup == Popup::File && a.row_menu.0 == 3);
    let _ = a.update(Msg::RowMenu(Popup::File, 3, f.clone()));
    assert!(a.popup == Popup::None);
    let _ = a.update(Msg::RowMenu(Popup::File, 3, f.clone()));
    let _ = a.update(Msg::AddApp(f));
    assert!(a.popup == Popup::None);
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn a_mail_unfolds_and_folds_again() {
    let mut a = app("today-open");
    let _ = a.update(Msg::TodayOpen("m1".into()));
    assert_eq!(a.today_open.as_deref(), Some("m1"));
    let _ = a.update(Msg::TodayOpen("m2".into()));
    assert_eq!(a.today_open.as_deref(), Some("m2"));
    let _ = a.update(Msg::TodayOpen("m2".into()));
    assert!(a.today_open.is_none());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn the_dots_in_settings_open_one_menu_that_closes_once_used() {
    let mut a = app("row-menus");
    let _ = a.update(Msg::OpenSettingsAt(Tab::Schedules));
    let w = jobs::When { time: 485, days: vec![0], ..Default::default() };
    jobs::save(&a.home, "", "Weekly review", "Do it", w, "").unwrap();
    let id = jobs::all(&a.home)[0].id.clone();
    let _ = a.update(Msg::RowMenu(Popup::Plan, 0, id.clone()));
    assert!(a.popup == Popup::Plan);
    // Esc closes the menu first, and Settings stays.
    let _ = a.update(Msg::Sheet(Sheet::None));
    assert!(a.popup == Popup::None && a.sheet == Sheet::Settings);
    let _ = a.update(Msg::RowMenu(Popup::Plan, 0, id.clone()));
    let _ = a.update(Msg::PlanEdit(id.clone()));
    assert!(a.popup == Popup::None && a.plan_form.is_some());
    let _ = a.update(Msg::PlanCancel);
    // Another page of Settings takes the menu away, and Remove asks first.
    let _ = a.update(Msg::RowMenu(Popup::Plan, 0, id.clone()));
    let _ = a.update(Msg::SettingsTab(Tab::Skills));
    assert!(a.popup == Popup::None);
    let _ = a.update(Msg::RowMenu(Popup::Plan, 0, id.clone()));
    let _ = a.update(sure("Remove it?", "", "Remove", Msg::PlanRemove(id)));
    assert!(a.popup == Popup::Sure && jobs::all(&a.home).len() == 1);
    let _ = a.update(Msg::SureYes);
    assert!(a.popup == Popup::None && jobs::all(&a.home).is_empty());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn a_folder_is_added_and_taken_back_from_its_menus() {
    let mut a = app("line-menus");
    let _ = a.update(Msg::OpenSettingsAt(Tab::Tools));
    let _ = a.update(Msg::ToolPage(Some("files")));
    std::fs::create_dir_all(a.home.join("Music")).unwrap();
    let had = a.folders.folders.iter().any(|f| f == "Music");
    let _ = a.update(Msg::RowMenu(Popup::Line, 0, "add-folder".into()));
    assert!(a.popup == Popup::Line && !had);
    let _ = a.update(Msg::FolderShare("Music".into(), true));
    assert!(a.popup == Popup::None && a.folders.folders.iter().any(|f| f == "Music"));
    let _ = a.update(Msg::RowMenu(Popup::Line, 0, "folder:Music".into()));
    let _ = a.update(Msg::FolderShare("Music".into(), false));
    assert!(a.popup == Popup::None && !a.folders.folders.iter().any(|f| f == "Music"));
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn earlier_chat_recall_is_opt_in_and_persists() {
    let mut a = app("recall-setting");
    a.prefs = Prefs::default();
    assert!(!a.prefs.recall_chats);
    let _ = a.update(Msg::PrefRecallChats(true));
    assert!(a.prefs.recall_chats && ai::load_prefs(&a.home).recall_chats);
    let _ = a.update(Msg::PrefRecallChats(false));
    assert!(!a.prefs.recall_chats && !ai::load_prefs(&a.home).recall_chats);
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn what_is_shared_online_goes_with_one_question_only() {
    let mut a = app("share-once");
    a.models = vec![ai::Model { id: "online:test/big".into(), name: "big \u{b7} ChatGPT".into(), online: true, ..Default::default() }, ai::Model { id: "here".into(), name: "Here".into(), ..Default::default() }];
    a.chat.model = a.models[0].id.clone();
    let _ = a.update(Msg::ShareAbout(true));
    let _ = a.update(Msg::ShareProject(true));
    assert!(a.share_about && a.share_project);
    // What a stand-in service gets, asked twice.
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    std::fs::create_dir_all(a.home.join(".config/discovery/keys")).unwrap();
    std::fs::write(a.home.join(".config/discovery/keys/test.key"), "sk-test-1234567890abcdef").unwrap();
    let url = format!("http://127.0.0.1:{}/v1", l.local_addr().unwrap().port());
    online::save(&a.home, &online::Online { services: vec![online::Service { id: "test".into(), name: "Test".into(), url, models: vec!["big".into()] }] }).unwrap();
    ai::remember(&a.home, "Has two cats").unwrap();
    let mut p = ai::new_project(&a.home, "Recipes").unwrap();
    p.instructions = "One vegetarian.".into();
    ai::save_project(&a.home, &p).unwrap();
    a.chat.project = p.id.clone();
    for shared in [true, false] {
        a.busy = None;
        a.draft = text_editor::Content::with_text("What could we cook?");
        let _ = a.update(Msg::Send);
        assert!(!a.share_about && !a.share_project, "off again once it is sent");
        let (mut s, _) = l.accept().unwrap();
        let mut r = std::io::BufReader::new(s.try_clone().unwrap());
        let (mut line, mut len) = (String::new(), 0);
        while std::io::BufRead::read_line(&mut r, &mut line).unwrap() > 2 {
            if let Some(v) = line.to_lowercase().strip_prefix("content-length:") { len = v.trim().parse().unwrap(); }
            line.clear();
        }
        let mut b = vec![0; len];
        std::io::Read::read_exact(&mut r, &mut b).unwrap();
        let b = String::from_utf8(b).unwrap();
        assert!(b.contains("What could we cook?"));
        assert_eq!((b.contains("Has two cats"), b.contains("One vegetarian")), (shared, shared), "{b}");
        let _ = std::io::Write::write_all(&mut s, b"HTTP/1.1 400 Bad Request\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
    }
    a.busy = None;
    let _ = a.update(Msg::ShareAbout(true));
    // Another model, or another chat, was not what it was shared with.
    let _ = a.update(Msg::PickModel(Pick { id: "here".into(), label: "Here".into() }));
    assert!(!a.share_about && !a.share_project);
    a.chat.model = a.models[0].id.clone();
    let _ = a.update(Msg::ShareAbout(true));
    let _ = a.update(Msg::NewChat);
    assert!(!a.share_about);
    let _ = std::fs::remove_dir_all(&a.home);
}

/// "Overnight" on: the question waits for the night as it is, the next one is
/// answered at once without it, and it can be taken back.
#[test]
fn a_question_is_left_for_the_night() {
    let mut a = app("overnight");
    let _ = a.update(Msg::Overnight);
    assert!(a.overnight);
    a.draft = text_editor::Content::with_text("Compare my three insurance offers");
    a.pending = vec![ai::Attachment { name: "offers.pdf".into(), path: "/tmp/offers.pdf".into(), ..Default::default() }];
    let _ = a.update(Msg::Send);
    assert!(a.busy.is_none() && !a.overnight && a.draft.text().trim().is_empty());
    assert_eq!(a.chat.msgs.len(), 1);
    assert_eq!(a.chat.msgs[0].attachments.len(), 1);
    assert!(!a.chat.title.is_empty());
    assert!(a.tonight.len() == 1 && a.tonight[0].is_for(&a.chat.msgs[0]));
    let kept = ai::load_chat(&a.home, &a.chat.id).unwrap();
    assert!(a.tonight[0].is_for(&kept.msgs[0]), "the runner finds it in the saved chat");
    // Done while the window is open: the answer shows by itself.
    let mut done = ai::load_chat(&a.home, &a.chat.id).unwrap();
    done.msgs.push(Turn { text: "The second one.".into(), by: "M \u{b7} overnight".into(), at: 5, ..Default::default() });
    ai::save_chat(&a.home, &done).unwrap();
    a.chat_stamp = None;
    a.now = 8;
    let _ = a.update(Msg::Tick);
    assert_eq!(a.chat.msgs.last().unwrap().text, "The second one.");
    let _ = a.update(Msg::CancelJob(a.tonight[0].id.clone()));
    assert!(a.tonight.is_empty() && extras::jobs(&a.home).is_empty());
    // A private chat leaves nothing behind, so nothing for the night either.
    a.chat = Chat { temporary: true, ..Chat::new("", "m:7b", 1) };
    let _ = a.update(Msg::Overnight);
    a.models[0].online = true;
    a.draft = text_editor::Content::with_text("Anything");
    let _ = a.update(Msg::Send);
    assert!(extras::jobs(&a.home).is_empty());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn a_correction_is_read_once_the_answer_is_there_and_waits_for_questions() {
    use corrections::Do;
    use discovery_core::localai_corrections::{self as fix, Correction};
    let mut a = app("corrected");
    a.chat.msgs = vec![Turn::ask("How warm will it get?"), Turn { text: "24 degrees Celsius.".into(), ..Default::default() }, Turn::ask("No, I use Fahrenheit"), Turn::default()];
    a.reparse();
    let n = a.chat.msgs.len();
    a.busy = Some(Arc::new(AtomicBool::new(false)));
    let _ = a.update(Msg::Engine(Event::Text("75 degrees Fahrenheit.".into())));
    let _ = a.update(Msg::Engine(Event::Done(None)));
    assert!(a.notebook.reading.is_some() && a.at_work(), "read, and the window may close meanwhile");
    // Another question comes first; it is read after that one.
    let stop = a.notebook.reading.as_ref().unwrap().0.clone();
    a.learn_later();
    assert!(stop.load(Ordering::Relaxed) && a.notebook.reading.is_none() && a.notebook.waiting.len() == 1);
    let id = a.chat.id.clone();
    let _ = a.update(Msg::Fix(Do::Learned(id.clone(), n, Err(()), vec![])));
    assert!(a.notebook.reading.is_some() && a.notebook.noted.is_none(), "begun again");
    let c = Correction { rule: "Give temperatures in Fahrenheit.".into(), about: "the weather".into(), made: 1, ..Default::default() };
    fix::add(&a.home, c.clone()).unwrap();
    let _ = a.update(Msg::Fix(Do::Learned(id.clone(), n, Ok(Some(c.clone())), vec![])));
    assert!(a.notebook.reading.is_none() && a.notebook.waiting.is_empty() && a.noted_line().is_some());
    let _ = a.update(Msg::Fix(Do::Undo));
    assert!(a.noted_line().is_none() && fix::all(&a.home).is_empty());
    // Changed and removed in Settings.
    fix::add(&a.home, c.clone()).unwrap();
    let _ = a.update(Msg::Fix(Do::Open(Box::new(c.clone()))));
    assert!(a.sheet == Sheet::Settings && a.notebook.form.is_some());
    let _ = a.update(Msg::Fix(Do::Rule("".into())));
    let _ = a.update(Msg::Fix(Do::Save));
    assert!(a.notebook.form.is_some() && fix::all(&a.home) == [c.clone()], "nothing isn't saved");
    let _ = a.update(Msg::Fix(Do::Rule("Use both scales.".into())));
    let _ = a.update(Msg::Fix(Do::Save));
    let now = fix::all(&a.home);
    assert!(a.notebook.form.is_none() && now.len() == 1 && now[0].rule == "Use both scales.");
    let _ = a.update(Msg::Fix(Do::Remove(Box::new(now[0].clone()))));
    assert!(fix::all(&a.home).is_empty());
    // Switched off: no answer is read.
    let _ = a.update(Msg::Fix(Do::Switch(false)));
    let chat = a.chat.clone();
    let _ = a.learn_from(chat.clone());
    assert!(a.notebook.reading.is_none());
    let _ = a.update(Msg::Fix(Do::Switch(true)));
    let _ = a.learn_from(chat);
    assert!(a.notebook.reading.is_some());
    a.forget_to_learn(&id);
    assert!(a.notebook.reading.is_none() && !a.at_work());
    let _ = std::fs::remove_dir_all(&a.home);
}

fn asked(a: &mut App, answer: Turn) {
    a.chat.msgs = vec![Turn::ask("What is a comet?"), answer];
    a.chat.title = "Comets".into();
}

#[test]
fn a_full_drive_loses_no_chat() {
    let mut a = app("no-room");
    asked(&mut a, Turn { text: "A ball of ice.".into(), ..Default::default() });
    // A file where the folder goes: nothing can be written there.
    let chats = ai::data_dir(&a.home).join("chats");
    std::fs::create_dir_all(chats.parent().unwrap()).unwrap();
    let _ = std::fs::remove_dir_all(&chats);
    std::fs::write(&chats, "").unwrap();
    a.save();
    assert!(a.notice.as_ref().is_some_and(|n| n.contains("isn't saved yet")), "{:?}", a.notice);
    let id = a.chat.id.clone();
    // Another chat is opened, and the first is still there to come back to.
    let _ = a.update(Msg::NewChat);
    assert!(a.chat.id != id && a.unsaved.len() == 1 && !a.save_again());
    let _ = a.update(Msg::OpenChat(id.clone()));
    assert_eq!(a.chat.msgs.len(), 2);
    let _ = a.update(Msg::NewChat);
    // Closing asks first.
    let _ = a.update(Msg::CloseRequested);
    assert!(a.sure.as_ref().is_some_and(|s| s.what.contains("Comets")));
    a.sure = None;
    std::fs::remove_file(&chats).unwrap();
    a.now = 0;
    assert!(a.save_again() && a.unsaved.is_empty());
    assert_eq!(ai::load_chat(&a.home, &id).unwrap().msgs[1].text, "A ball of ice.");
    assert!(a.chats.iter().any(|c| c.id == id));
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn try_again_that_comes_to_nothing_keeps_the_answer() {
    let mut a = app("try-nothing");
    a.prefs = Prefs::default();
    asked(&mut a, Turn { text: "A ball of ice.".into(), ..Default::default() });
    let _ = a.update(Msg::Retry);
    assert!(a.busy.is_some() && a.chat.msgs[1].text.is_empty());
    // On the drive the old one is there too, should the power go now.
    assert_eq!(ai::load_chat(&a.home, &a.chat.id).unwrap().msgs[1].earlier.as_ref().unwrap().text, "A ball of ice.");
    let _ = a.update(Msg::Engine(Event::Done(Some("No memory.".into()))));
    assert!(a.chat.msgs[1].text == "A ball of ice." && a.chat.msgs[1].error.is_empty());
    assert_eq!(a.notice.as_deref(), Some("No memory. Your earlier answer is back."));
    assert_eq!(ai::load_chat(&a.home, &a.chat.id).unwrap().msgs[1].text, "A ball of ice.");
    // One that works takes its place for good.
    let _ = a.update(Msg::Retry);
    let _ = a.update(Msg::Engine(Event::Text("Ice and dust.".into())));
    let _ = a.update(Msg::Engine(Event::Done(None)));
    assert!(a.chat.msgs[1].text == "Ice and dust." && a.chat.msgs[1].earlier.is_none());
    let _ = std::fs::remove_dir_all(&a.home);
}

#[test]
fn an_answer_cut_off_opens_again_with_continue() {
    let mut a = app("cut-off");
    a.prefs = Prefs::default();
    asked(&mut a, Turn::default());
    a.busy = Some(Arc::new(AtomicBool::new(false)));
    a.chat.msgs[1].text = "A ball".into();
    a.keep_unfinished();
    assert!(!a.chat.msgs[1].cut_off && !a.chat.msgs[1].stopped);
    // The power goes; the next start.
    let mut b = app("cut-off");
    let _ = b.pick_up();
    assert!(b.chat.id == a.chat.id && b.chat.msgs[1].cut_off && b.chat.msgs[1].stopped);
    whole(&b);
    let _ = b.update(Msg::Continue);
    assert!(b.busy.is_some() && b.chat.msgs[1].text == "A ball" && !b.chat.msgs[1].cut_off);
    let _ = b.update(Msg::Engine(Event::Text(" of ice.".into())));
    let _ = b.update(Msg::Engine(Event::Done(None)));
    let kept = ai::load_chat(&b.home, &b.chat.id).unwrap();
    assert!(!kept.msgs[1].cut_off && !kept.msgs[1].stopped);
    // Finished: the next start begins with a new chat.
    let mut c = app("cut-off");
    let _ = c.pick_up();
    assert!(c.chat.msgs.is_empty());
    let _ = std::fs::remove_dir_all(&b.home);
}

#[test]
fn stopped_before_a_word_it_begins_again() {
    let tool = |n: &str| ai::ToolNote { name: n.into(), words: n.into(), ..Default::default() };
    for (name, tools, clean) in [("research", vec!["research", "research"], true), ("timer", vec!["set_timer"], false)] {
        let mut a = app(&format!("anew-{name}"));
        a.prefs = Prefs::default();
        asked(&mut a, Turn { tools: tools.iter().map(|t| tool(t)).collect(), stopped: true, ..Default::default() });
        let _ = a.update(Msg::Continue);
        assert!(a.busy.is_some() && a.chat.msgs.len() == 2 && a.chat.msgs[1].tools.is_empty() == clean, "{name}");
        let _ = std::fs::remove_dir_all(&a.home);
    }
}
