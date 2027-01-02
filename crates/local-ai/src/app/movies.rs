//! Tidy movies, beside the chat: which files get which names, subtitles for
//! those without, one button, and Undo.

use super::*;
use cosmic::iced::widget::{column, row};
use discovery_core::localai_movies as mv;
use discovery_core::localai_subtitles as subs;
use std::collections::{BTreeMap, BTreeSet};

/// The most shown and done in one go.
const SHOWN: usize = 60;

#[derive(Default)]
pub struct Movies {
    folder: Option<PathBuf>,
    /// Each look has a number: what an older one found doesn't count.
    look: u64,
    looking: bool,
    /// What is inside the files is still being read.
    inside: bool,
    found: Option<mv::Found>,
    error: Option<String>,
    /// Movies whose name stays as it is.
    off: BTreeSet<PathBuf>,
    /// Names the person picked or typed.
    names: BTreeMap<PathBuf, String>,
    editing: Option<PathBuf>,
    typed: String,
    online: bool,
    by_ear: bool,
    key: String,
    key_open: bool,
    checking: bool,
    looking_up: bool,
    working: Option<(String, f32)>,
    stop: Arc<AtomicBool>,
    report: Option<mv::Report>,
    undone: Option<String>,
    last: Option<mv::Batch>,
}

#[derive(Debug, Clone)]
pub enum MoviesMsg {
    Pick,
    Picked(Option<PathBuf>),
    Found(u64, Result<mv::Found, String>),
    Inside(u64, Vec<(PathBuf, mv::Sound)>),
    Tick(PathBuf, bool),
    Name(PathBuf, String),
    Edit(PathBuf),
    Typed(String),
    TypedDone,
    EditCancel,
    LookUp,
    LookedUp(u64, Result<Vec<(PathBuf, Vec<mv::Name>)>, String>),
    Online(bool),
    ByEar(bool),
    Key(String),
    KeyPage,
    KeySave,
    KeySaved(Result<(), String>),
    KeyForget,
    Go,
    Progress(String, f32),
    Done(mv::Report),
    Stop,
    Undo(String),
    Undone(Result<(usize, Vec<String>), String>),
}

fn n(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

impl Movies {
    pub fn busy(&self) -> bool {
        self.working.is_some()
    }
    pub fn halt(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// The name this movie gets, if it gets one.
    fn new_name(&self, m: &mv::Movie) -> Option<String> {
        if let Some(t) = self.names.get(&m.path) {
            return Some(t.clone());
        }
        (m.sure && !m.named).then(|| m.name.stem())
    }

    /// Those with something to show: a new name, or a question. The unsure last.
    fn listed(&self) -> Vec<&mv::Movie> {
        let mut v: Vec<&mv::Movie> = self.found.iter().flat_map(|f| &f.movies).filter(|m| !m.named || self.names.contains_key(&m.path)).collect();
        v.sort_by_key(|m| self.new_name(m).is_none());
        v
    }

    pub(super) fn todo(&self) -> Vec<mv::Todo> {
        let lang = mv::language();
        let shown: BTreeSet<&PathBuf> = self.listed().into_iter().take(SHOWN).map(|m| &m.path).collect();
        let want = self.online || self.by_ear;
        self.found
            .iter()
            .flat_map(|f| &f.movies)
            .map(|m| mv::Todo { movie: m.clone(), to: self.new_name(m).filter(|_| shown.contains(&m.path) && !self.off.contains(&m.path)), subtitles: want && !m.has_subtitles(lang) })
            .filter(|t| t.to.is_some() || t.subtitles)
            .collect()
    }

    fn without_subtitles(&self) -> usize {
        self.found.iter().flat_map(|f| &f.movies).filter(|m| !m.has_subtitles(mv::language())).count()
    }

    fn unsure(&self) -> usize {
        self.listed().iter().filter(|m| self.new_name(m).is_none()).count()
    }
}

/// Off the window's thread.
fn aside<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static, or: impl FnOnce() -> T + Send + 'static, then: impl Fn(T) -> MoviesMsg + Send + 'static) -> Task<Msg> {
    Task::perform(async move { std::thread::spawn(f).join().unwrap_or_else(|_| or()) }, move |x| Msg::Movies(then(x)))
}

/// There is a report whatever happens: without one the page would say for
/// ever that it is at work.
pub(super) fn to_the_end(work: impl FnOnce() -> mv::Report) -> mv::Report {
    discovery_core::util::caught(work).unwrap_or_else(|| mv::Report { problems: vec![("Local AI".into(), "Something went wrong, so it stopped early. What was done before that can be undone.".into())], stopped: true, ..Default::default() })
}

impl App {
    /// The page opens: what was there last, or the Videos folder.
    pub(super) fn open_movies(&mut self) -> Task<Msg> {
        self.movies.last = mv::last(&self.home);
        let v = self.home.join("Videos");
        let at = self.movies.folder.clone().or_else(|| v.is_dir().then_some(v));
        match at {
            Some(d) if !self.movies.busy() => self.look_for_movies(d),
            _ => Task::none(),
        }
    }

    fn look_for_movies(&mut self, dir: PathBuf) -> Task<Msg> {
        let m = &mut self.movies;
        m.look += 1;
        if m.folder.as_ref() != Some(&dir) {
            (m.off, m.names) = Default::default();
            (m.report, m.undone) = (None, None);
        }
        (m.looking, m.error, m.editing, m.folder) = (true, None, None, Some(dir.clone()));
        let look = m.look;
        aside(move || mv::look(&dir, &AtomicBool::new(false)), || Err("That folder couldn't be looked at. Pick another one.".into()), move |r| MoviesMsg::Found(look, r))
    }

    pub(super) fn update_movies(&mut self, msg: MoviesMsg) -> Task<Msg> {
        let home = self.home.clone();
        let m = &mut self.movies;
        // While it works, only that it stops or ends counts.
        if m.busy() && !matches!(msg, MoviesMsg::Progress(..) | MoviesMsg::Done(_) | MoviesMsg::Stop) {
            return Task::none();
        }
        match msg {
            MoviesMsg::Pick => {
                let at = m.folder.clone().filter(|d| d.is_dir()).unwrap_or(home);
                if !cfg!(test) {
                    return Task::perform(async move { rfd::AsyncFileDialog::new().set_title("The folder with your movies").set_directory(at).pick_folder().await.map(|f| f.path().to_path_buf()) }, |p| Msg::Movies(MoviesMsg::Picked(p)));
                }
            }
            MoviesMsg::Picked(None) => {}
            MoviesMsg::Picked(Some(d)) => return self.look_for_movies(d),
            MoviesMsg::Found(look, r) => {
                if look != m.look {
                    return Task::none();
                }
                m.looking = false;
                match r {
                    Ok(f) => {
                        let files: Vec<PathBuf> = f.movies.iter().map(|x| x.path.clone()).collect();
                        m.names.retain(|p, _| files.contains(p));
                        m.found = Some(f);
                        m.inside = !files.is_empty();
                        if m.inside && !cfg!(test) {
                            return aside(move || files.into_iter().map(|p| { let s = mv::listen_in(&p); (p, s) }).collect(), Vec::new, move |v| MoviesMsg::Inside(look, v));
                        }
                    }
                    Err(e) => (m.found, m.error) = (None, Some(e)),
                }
            }
            MoviesMsg::Inside(look, v) => {
                if look == m.look {
                    m.inside = false;
                    for (p, s) in v {
                        if let Some(x) = m.found.iter_mut().flat_map(|f| &mut f.movies).find(|x| x.path == p) {
                            x.sound = s;
                        }
                    }
                }
            }
            MoviesMsg::Tick(p, on) => {
                if on {
                    m.off.remove(&p);
                } else {
                    m.off.insert(p);
                }
            }
            MoviesMsg::Name(p, name) => {
                m.off.remove(&p);
                m.names.insert(p, name);
            }
            MoviesMsg::Edit(p) => {
                m.typed = m.found.iter().flat_map(|f| &f.movies).find(|x| x.path == p).map(|x| m.names.get(&p).cloned().unwrap_or_else(|| x.name.stem())).unwrap_or_default();
                m.editing = Some(p);
                return text_input::focus(Id::new("movie-name"));
            }
            MoviesMsg::Typed(t) => m.typed = t,
            MoviesMsg::TypedDone => {
                let t = mv::tidy(&m.typed);
                if let Some(p) = m.editing.take().filter(|_| !t.is_empty()) {
                    m.off.remove(&p);
                    m.names.insert(p, t);
                }
            }
            MoviesMsg::EditCancel => m.editing = None,
            MoviesMsg::LookUp => {
                if self.prefs.offline || m.looking_up {
                    return Task::none();
                }
                m.looking_up = true;
                let look = m.look;
                let ask: Vec<(PathBuf, mv::Name)> = m.listed().into_iter().filter(|x| m.new_name(x).is_none()).take(SHOWN).map(|x| (x.path.clone(), x.name.clone())).collect();
                return aside(
                    move || {
                        let no = AtomicBool::new(false);
                        ask.into_iter().map(|(p, name)| mv::look_up(&name, &no).map(|v| (p, v))).collect()
                    },
                    || Err("The look-up stopped.".into()),
                    move |r| MoviesMsg::LookedUp(look, r),
                );
            }
            MoviesMsg::LookedUp(look, r) => {
                m.looking_up = false;
                match r {
                    Ok(v) if look == m.look => {
                        if let Some(f) = &mut m.found {
                            mv::looked_up(&mut f.movies, v);
                        }
                    }
                    Ok(_) => {}
                    Err(e) => m.error = Some(e),
                }
            }
            MoviesMsg::Online(on) => {
                m.key_open = on && !subs::has_key(&home);
                m.online = on && !m.key_open;
            }
            MoviesMsg::ByEar(on) => m.by_ear = on,
            MoviesMsg::Key(k) => m.key = k,
            MoviesMsg::KeyPage => {
                if !cfg!(test) {
                    open(subs::KEY_PAGE);
                }
            }
            MoviesMsg::KeySave => {
                if m.checking || m.key.trim().is_empty() {
                    return Task::none();
                }
                (m.checking, m.error) = (true, None);
                let k = m.key.clone();
                return aside(move || subs::connect(&home, &k), || Err("The key couldn't be checked.".into()), MoviesMsg::KeySaved);
            }
            MoviesMsg::KeySaved(r) => {
                m.checking = false;
                match r {
                    Ok(()) => {
                        (m.key_open, m.online) = (false, true);
                        m.key.clear();
                    }
                    Err(e) => m.error = Some(e),
                }
            }
            MoviesMsg::KeyForget => {
                subs::forget(&home);
                m.online = false;
            }
            MoviesMsg::Go => {
                let list = m.todo();
                if list.is_empty() || m.looking || m.inside {
                    return Task::none();
                }
                let how = mv::How { online: m.online && !self.prefs.offline, by_ear: m.by_ear };
                (m.report, m.undone, m.error, m.editing) = (None, None, None, None);
                m.working = Some(("Renaming".into(), 0.0));
                m.stop = Arc::new(AtomicBool::new(false));
                let stop = m.stop.clone();
                let (tx, rx) = iced::futures::channel::mpsc::unbounded();
                if !cfg!(test) {
                    std::thread::spawn(move || {
                        let r = to_the_end(|| {
                            mv::tidy_all(&home, &list, how, &stop, &mut |w, p| {
                                let _ = tx.unbounded_send(MoviesMsg::Progress(w.into(), p));
                            })
                        });
                        let _ = tx.unbounded_send(MoviesMsg::Done(r));
                    });
                }
                return Task::run(rx, Msg::Movies);
            }
            MoviesMsg::Progress(w, p) => {
                if m.working.is_some() {
                    m.working = Some((w, p));
                }
            }
            MoviesMsg::Stop => m.halt(),
            MoviesMsg::Done(r) => {
                m.working = None;
                m.last = mv::last(&home);
                m.names.clear();
                let words = r.words();
                m.report = Some(r);
                if self.away || !self.focused {
                    self.tell("Your movies", &words);
                }
                if let Some(d) = self.movies.folder.clone() {
                    return self.look_for_movies(d);
                }
            }
            MoviesMsg::Undo(id) => return aside(move || mv::undo(&home, &id), || Err("Undo stopped.".into()), MoviesMsg::Undone),
            MoviesMsg::Undone(r) => {
                m.report = None;
                m.last = mv::last(&home);
                m.undone = Some(match r {
                    Ok((k, left)) if left.is_empty() => format!("{} put back.", n(k, "file")),
                    Ok((k, left)) => format!("{} put back. Not put back:\n{}", n(k, "file"), left.join("\n")),
                    Err(e) => e,
                });
                if let Some(d) = self.movies.folder.clone() {
                    return self.look_for_movies(d);
                }
            }
        }
        Task::none()
    }

    /// What stands at the foot, always in sight.
    pub(super) fn movies_foot(&self) -> Option<Element<'_, Msg>> {
        let m = &self.movies;
        if let Some((w, p)) = &m.working {
            let stopping = m.stop.load(Ordering::Relaxed);
            let words = ui::one_line(small(if stopping { "Stopping\u{2026}".to_string() } else { w.clone() }));
            return Some(row![column![words, meter(*p)].spacing(8).width(Length::Fill), icon_btn("media-playback-stop-symbolic", "Stop", false, (!stopping).then_some(Msg::Movies(MoviesMsg::Stop)))].spacing(16).align_y(Alignment::Center).into());
        }
        m.found.as_ref()?;
        let list = m.todo();
        let (names, s) = (list.iter().filter(|t| t.to.is_some()).count(), list.iter().filter(|t| t.subtitles).count());
        let face = match (names, s) {
            (0, 0) => return None,
            (k, 0) => format!("Rename {}", n(k, "movie")),
            (0, k) => format!("Add subtitles to {}", n(k, "movie")),
            (k, s) => format!("Rename {k}, add subtitles to {s}"),
        };
        let ready = !m.looking && !m.inside && !m.looking_up;
        Some(row![fill(), go(if ready { face } else { "Looking\u{2026}".into() }, ready.then_some(Msg::Movies(MoviesMsg::Go)))].into())
    }

    pub(super) fn movies_sheet(&self) -> Element<'_, Msg> {
        let m = &self.movies;
        let free = !m.busy();
        let say = |x: MoviesMsg| free.then_some(Msg::Movies(x));
        let mut c = Column::new().spacing(16);
        let folder = m.folder.as_ref().map(|d| d.strip_prefix(&self.home).map(|r| format!("~/{}", r.display())).unwrap_or_else(|_| d.display().to_string()));
        let about = match (&m.found, m.looking) {
            (_, true) => "Looking\u{2026}".to_string(),
            (Some(f), _) => {
                let mut s = if f.movies.is_empty() { "No movies in it".to_string() } else { n(f.movies.len(), "movie") };
                if f.episodes > 0 {
                    s.push_str(&format!(" \u{00b7} {} left alone", n(f.episodes, "episode")));
                }
                s
            }
            _ => "Pick the folder with your movies".into(),
        };
        c = c.push(section("", vec![ui::item(true, folder.unwrap_or_else(|| "No folder yet".into()), about, Some(btn("Choose folder\u{2026}", say(MoviesMsg::Pick))))]));
        if let Some(e) = &m.error {
            c = c.push(body(e.clone()).tone(Tone::Warn));
        }
        // What was done, with the way back.
        let undo = m.last.as_ref().filter(|_| free);
        if m.report.is_some() || m.undone.is_some() || undo.is_some() {
            let mut col = Column::new().spacing(6);
            if let Some(r) = &m.report {
                col = col.push(body(r.words()));
                for (who, why) in r.problems.iter().take(12) {
                    col = col.push(small(format!("{who}: {why}")).tone(Tone::Warn));
                }
                if r.problems.len() > 12 {
                    col = col.push(small(format!("And {} more.", r.problems.len() - 12)));
                }
            } else if let Some(u) = &m.undone {
                col = col.push(body(u.clone()));
            } else if let Some(b) = undo {
                col = col.push(body(format!("Last changed {}", discovery_core::util::fmt_time(b.at, "%b %-d, %-I:%M %p", true))));
            }
            if let Some(b) = undo {
                col = col.push(row![fill(), btn("Undo", Some(Msg::Movies(MoviesMsg::Undo(b.id.clone()))))]);
            }
            c = c.push(card(col));
        }
        let Some(f) = &m.found else { return c.into() };
        // Names.
        let list = m.listed();
        if !f.movies.is_empty() && list.is_empty() {
            c = c.push(body("Every movie has a clear name.").tone(Tone::Good));
        }
        let unsure = m.unsure();
        let mut rows: Vec<Item<Msg>> = Vec::new();
        for x in list.iter().take(SHOWN) {
            rows.push(Item::Row(self.movie_row(x, free)));
        }
        if !rows.is_empty() {
            c = c.push(section("Names", rows));
        }
        if list.len() > SHOWN {
            c = c.push(small(format!("{} more come after these.", list.len() - SHOWN)));
        }
        if unsure > 0 && !self.prefs.offline {
            let b = btn(if m.looking_up { "Looking them up\u{2026}" } else { "Look up the unclear ones" }, if m.looking_up { None } else { say(MoviesMsg::LookUp) });
            c = c.push(column![b, small("Sends only their titles, to Wikipedia.")].spacing(4));
        }
        // Subtitles.
        let without = m.without_subtitles();
        if without > 0 && !m.inside {
            let mut s: Vec<Item<Msg>> = Vec::new();
            let has_key = subs::has_key(&self.home);
            let online = if self.prefs.offline { "Local AI is set to stay offline".to_string() } else if has_key { "From OpenSubtitles, 5 a day. Sends the title and a fingerprint of the file.".into() } else { "From OpenSubtitles, 5 a day. Needs a free key.".into() };
            s.push(ui::switch("Find them online", online, (m.online || m.key_open) && !self.prefs.offline, (free && !self.prefs.offline).then_some(|v| Msg::Movies(MoviesMsg::Online(v)))));
            if m.key_open && !self.prefs.offline {
                let mut k = column![
                    small("Make a free account on OpenSubtitles, add an API consumer there with \u{201c}Allow anonymous downloads\u{201d} on, and paste its key here."),
                    ui::named("movie-key", ui::secret("Key", &m.key).on_input(|t| Msg::Movies(MoviesMsg::Key(t))).on_submit(|_| Msg::Movies(MoviesMsg::KeySave))),
                ]
                .spacing(8);
                k = k.push(ui::buttons(vec![go(if m.checking { "Checking\u{2026}" } else { "Save key" }, (!m.checking && !m.key.trim().is_empty()).then_some(Msg::Movies(MoviesMsg::KeySave))), btn("Get a key\u{2026}", Some(Msg::Movies(MoviesMsg::KeyPage)))]));
                s.push(Item::Row(k.into()));
            }
            let hear = subs::can_hear(&self.home);
            let about = if hear { "Local AI listens to the movie and writes them. English only, takes some minutes each, and a few words may be wrong." } else { "Needs the voice add-on, in Settings \u{203a} Voice" };
            s.push(ui::switch(if m.online { "Write the others from the sound" } else { "Write them from the sound" }, about, m.by_ear && hear, (free && hear).then_some(|v| Msg::Movies(MoviesMsg::ByEar(v)))));
            c = c.push(section(&format!("{} without subtitles", n(without, "movie")), s));
            if has_key && m.online {
                c = c.push(quiet("Remove the OpenSubtitles key", Some(sure("Remove the key?", "To find subtitles online again you paste a key again.", "Remove", Msg::Movies(MoviesMsg::KeyForget)))));
            }
        }
        c.into()
    }

    fn movie_row<'a>(&'a self, x: &'a mv::Movie, free: bool) -> Element<'a, Msg> {
        let m = &self.movies;
        let p = &x.path;
        let say = |x: MoviesMsg| free.then_some(Msg::Movies(x));
        if m.editing.as_ref() == Some(p) {
            return column![
                small(x.file()),
                ui::named("movie-name", field("Title (year)", &m.typed).on_input(|t| Msg::Movies(MoviesMsg::Typed(t))).on_submit(|_| Msg::Movies(MoviesMsg::TypedDone))),
                ui::ending(vec![quiet("Cancel", say(MoviesMsg::EditCancel)), go("Use this name", say(MoviesMsg::TypedDone))]),
            ]
            .spacing(8)
            .width(Length::Fill)
            .into();
        }
        let edit = icon_btn("document-edit-symbolic", "Type another name", false, say(MoviesMsg::Edit(p.clone())));
        match m.new_name(x) {
            Some(name) => {
                let q = p.clone();
                let mut tick = cosmic::widget::checkbox(!m.off.contains(p));
                if free {
                    tick = tick.on_toggle(move |v| Msg::Movies(MoviesMsg::Tick(q.clone(), v)));
                }
                row![tick, column![body(name), small(x.file())].spacing(2).width(Length::Fill), edit].spacing(12).align_y(Alignment::Center).width(Length::Fill).into()
            }
            None => {
                let mut c = column![row![column![body(x.file()), small(x.why.clone()).tone(Tone::Warn)].spacing(2).width(Length::Fill), edit].spacing(12).align_y(Alignment::Center)].spacing(8).width(Length::Fill);
                if !x.maybe.is_empty() {
                    c = c.push(ui::buttons(x.maybe.iter().map(|k| btn(k.stem(), say(MoviesMsg::Name(p.clone(), k.stem())))).collect()));
                }
                c.into()
            }
        }
    }
}
