//! Settings › Models, at the foot: where the models are kept, and moving them.

use super::*;
use cosmic::iced::widget::{column, row};
use discovery_core::localai_place as pl;
use std::io::BufRead;

/// Where the models are now.
#[derive(Debug, Clone, Default)]
pub struct Place {
    pub shown: PathBuf,
    pub models: usize,
    pub bytes: u64,
    pub free: u64,
    pub reinstall: Option<pl::Reinstall>,
    /// The drive or folder isn't there: what to say.
    pub missing: Option<String>,
    /// Old copies still to be cleared away.
    pub left: Option<(PathBuf, u64)>,
    /// Folders with models on other drives, looked for while there are none here.
    pub others: Vec<pl::Found>,
}

impl Place {
    fn read() -> Place {
        let dir = pl::now();
        let f = pl::look_in(&dir);
        let system = pl::drive_of(Path::new("/var")).unwrap_or_default();
        let shown = pl::shown(&dir);
        Place {
            models: f.models.len(),
            bytes: f.bytes,
            free: discovery_core::util::free_bytes(&shown).unwrap_or(0),
            reinstall: pl::drive_of(&shown).map(|d| pl::after_reinstall(&d, &system)),
            missing: pl::missing(),
            left: pl::left_over(),
            others: if f.models.is_empty() { pl::on_other_drives(&dir) } else { Vec::new() },
            shown,
        }
    }
}

#[derive(Debug, Clone)]
pub enum PlaceMsg {
    Read(Place),
    Pick,
    Picked(Option<PathBuf>),
    Looked(PathBuf, Result<pl::Look, String>),
    Cancel,
    Go,
    Progress(u64, u64, String),
    /// The models that were damaged and stayed out, or what went wrong.
    Done(Result<String, String>),
    Stop,
    Tidy,
    Tidied(bool),
}

/// A move under way: the helper runs as the administrator and stops when its
/// input closes, so it never outlives this program.
pub struct Moving {
    done: u64,
    total: u64,
    doing: String,
    stopping: bool,
    input: Arc<std::sync::Mutex<Option<std::process::ChildStdin>>>,
}

fn count(n: usize) -> String {
    if n == 1 { "1 model".into() } else { format!("{n} models") }
}

impl App {
    pub(super) fn read_place(&self) -> Task<Msg> {
        if cfg!(test) {
            return Task::none();
        }
        Task::perform(async { std::thread::spawn(Place::read).join().unwrap_or_default() }, |p| Msg::Place(PlaceMsg::Read(p)))
    }

    pub(super) fn update_place(&mut self, m: PlaceMsg) -> Task<Msg> {
        match m {
            PlaceMsg::Read(p) => {
                if let Some(w) = p.missing.clone().filter(|_| self.models.iter().all(|m| m.online)) {
                    self.notice = Some(w);
                } else if self.place.missing.is_some() && p.missing.is_none() && p.models > 0 && p.shown == self.place.shown {
                    self.notice = Some("The drive is back, and so are your models.".into());
                }
                self.place = p;
            }
            PlaceMsg::Pick => {
                if self.pulling.is_some() || self.pull_dropping.is_some() || self.model_check.is_some() {
                    self.notice = Some("Wait for the download or model check to finish, then move the models.".into());
                    return Task::none();
                }
                let at = self.place.shown.clone();
                return Task::perform(async move { rfd::AsyncFileDialog::new().set_title("A folder for your models").set_directory(if at.starts_with("/var") || !at.is_dir() { home() } else { at }).pick_folder().await.map(|f| f.path().to_path_buf()) }, |p| Msg::Place(PlaceMsg::Picked(p)));
            }
            PlaceMsg::Picked(None) => {}
            PlaceMsg::Picked(Some(p)) => {
                let h = self.home.clone();
                return Task::perform(async move { std::thread::spawn(move || (p.clone(), pl::look(&h, &p))).join().unwrap_or_else(|_| (PathBuf::new(), Err("That folder couldn't be looked at.".into()))) }, |(p, r)| Msg::Place(PlaceMsg::Looked(p, r)));
            }
            PlaceMsg::Looked(_, Err(e)) => self.notice = Some(e),
            PlaceMsg::Looked(picked, Ok(l)) => {
                if l.engine == pl::now() {
                    self.notice = Some("That's where your models are already.".into());
                } else {
                    self.place_ask = Some((picked, l));
                }
            }
            PlaceMsg::Cancel => self.place_ask = None,
            PlaceMsg::Go => {
                let Some((picked, l)) = self.place_ask.take() else { return Task::none() };
                if self.moving.is_some() || self.pulling.is_some() || self.pull_dropping.is_some() || self.model_check.is_some() {
                    self.notice = Some("Wait for the download or model check to finish, then move the models.".into());
                    return Task::none();
                }
                let input = Arc::new(std::sync::Mutex::new(None));
                self.moving = Some(Moving { done: 0, total: l.copy, doing: String::new(), stopping: false, input: input.clone() });
                let (tx, rx) = iced::futures::channel::mpsc::unbounded();
                if !cfg!(test) {
                    let home = self.home.clone();
                    std::thread::spawn(move || {
                        let r = caught(|| carry(&home, &picked, &input, &mut |a, b, w| {
                            let _ = tx.unbounded_send(PlaceMsg::Progress(a, b, w));
                        })).unwrap_or_else(|| Err(TRIPPED.into()));
                        let _ = tx.unbounded_send(PlaceMsg::Done(r));
                    });
                }
                return Task::run(rx, Msg::Place);
            }
            PlaceMsg::Progress(done, total, doing) => {
                if let Some(m) = &mut self.moving {
                    (m.done, m.total, m.doing) = (done, total, doing);
                }
            }
            PlaceMsg::Stop => {
                if let Some(m) = &mut self.moving {
                    m.stopping = true;
                    *held(&m.input) = None;
                }
            }
            PlaceMsg::Done(r) => {
                if r.is_ok() {
                    // Pieces don't go along: these start over.
                    let offers = ai::offers();
                    for h in self.halves.iter_mut().filter(|h| !offers.iter().any(|o| o.id == h.id && o.import.is_some())) {
                        (h.done, h.total) = (0, 0);
                        h.files.clear();
                    }
                    ai::save_halves(&self.home, &self.halves);
                }
                let stopped = self.moving.take().is_some_and(|m| m.stopping);
                let words = match r {
                    Ok(lost) if !lost.is_empty() => format!("Your models are in their new place. {lost} was damaged on the old drive, so get it again."),
                    Ok(_) => "Your models are in their new place. New ones are downloaded there too.".to_string(),
                    Err(_) if stopped => "Stopped. Your models are where they were. Pick the folder again to carry on.".into(),
                    Err(e) => e,
                };
                if self.away {
                    self.tell("Moving your models", &words);
                }
                self.notice = Some(words);
                return Task::batch([self.load_models(), self.read_place()]);
            }
            PlaceMsg::Tidy => {
                return Task::perform(
                    async {
                        std::thread::spawn(|| match std::process::Command::new("pkexec").args(["/usr/bin/discovery", "ai", "models", "tidy"]).output() {
                            // 126 and 127 are pkexec's own: the password was not given.
                            Ok(o) => o.status.success() || matches!(o.status.code(), Some(126 | 127)),
                            Err(_) => false,
                        })
                        .join()
                        .unwrap_or_default()
                    },
                    |ok| Msg::Place(PlaceMsg::Tidied(ok)),
                );
            }
            PlaceMsg::Tidied(ok) => {
                if !ok {
                    self.notice = Some("The old copies couldn't be cleared. Try again after a restart.".into());
                }
                return self.read_place();
            }
        }
        Task::none()
    }

    /// Where the models are kept, with Change; the question after picking a
    /// folder; or how far a move is.
    pub(super) fn place_part(&self) -> Element<'_, Msg> {
        let p = &self.place;
        let mut rows: Vec<Item<Msg>> = Vec::new();
        let tilde = |d: &Path| d.strip_prefix(&self.home).map(|r| format!("~/{}", r.display())).unwrap_or_else(|_| if d == Path::new(pl::USUAL) { "On the drive with DiscoveryOS".into() } else { d.display().to_string() });
        if let Some(m) = &self.moving {
            let part = if m.total > 0 { m.done as f32 / m.total as f32 } else { 0.0 };
            let how = if m.stopping {
                "Stopping\u{2026}".to_string()
            } else if m.doing.is_empty() {
                "Waiting for your password\u{2026}".into()
            } else if m.doing == "Copying" && m.total > 0 {
                format!("{} of {}", gb(m.done), gb(m.total))
            } else {
                format!("{}\u{2026}", m.doing)
            };
            rows.push(Item::Row(
                row![column![row![ui::one_line(body("Moving your models")).width(Length::Fill), small(how)].spacing(12).align_y(Alignment::Center), meter(part), small("They work from the old folder until every copy is checked. You can go on using Local AI.")].spacing(8).width(Length::Fill), icon_btn("media-playback-stop-symbolic", "Stop", false, (!m.stopping).then_some(Msg::Place(PlaceMsg::Stop)))].spacing(16).align_y(Alignment::Center).into(),
            ));
            return section("Where models are kept", rows);
        }
        if let Some((_, l)) = &self.place_ask {
            let to = pl::shown(&l.engine);
            let mut c = column![body(to.display().to_string())].spacing(8);
            if !l.there.models.is_empty() {
                c = c.push(body(format!("{} in there already ({}): {}. {} back without a download.", if l.there.models.len() == 1 { "1 model is".to_string() } else { format!("{} models are", l.there.models.len()) }, gb(l.there.bytes), pl::list_words(&l.there), if l.there.models.len() == 1 { "It comes" } else { "They come" })));
            }
            if !l.here.models.is_empty() {
                c = c.push(body(if l.copy > 0 { format!("The {} you have now ({}) move there. Each copy is checked before the old one goes.", count(l.here.models.len()), gb(l.copy)) } else { "The models you have now are there already, so nothing has to be copied.".into() }));
            }
            if l.extras {
                c = c.push(small("Voices and picture makers go along."));
            }
            if self.halves.iter().any(|h| h.done > 0 && !ai::offers().iter().any(|o| o.id == h.id && o.import.is_some())) {
                c = c.push(small("A paused download starts over there."));
            }
            let short = l.copy > 0 && l.free < l.copy.saturating_add(2 << 30);
            if short {
                c = c.push(body(format!("There isn't room: {} are needed and {} has {} free.", gb(l.copy), l.drive, gb(l.free))).tone(Tone::Warn));
            }
            c = c.push(small(l.reinstall.words()).tone(if l.reinstall == pl::Reinstall::Kept { Tone::Plain } else { Tone::Warn }));
            let yes = if l.copy > 0 { "Move them" } else { "Use this folder" };
            c = c.push(ui::buttons(vec![go(yes, (!short).then_some(Msg::Place(PlaceMsg::Go))), btn("Other folder\u{2026}", Some(Msg::Place(PlaceMsg::Pick))), btn("Cancel", Some(Msg::Place(PlaceMsg::Cancel)))]));
            rows.push(Item::Row(c.width(Length::Fill).into()));
            return section("Keep your models here?", rows);
        }
        let mut about = if p.models == 0 { "New downloads go here".to_string() } else { format!("{}, {} \u{00b7} new downloads go here too", count(p.models), gb(p.bytes)) };
        if p.free > 0 {
            about.push_str(&format!(" \u{00b7} {} free", gb(p.free)));
        }
        if let Some(w) = &p.missing {
            about = w.clone();
        }
        rows.push(self.item(if p.shown.is_empty() { "Looking\u{2026}".into() } else { tilde(&p.shown) }, about, Some(btn("Change\u{2026}", Some(Msg::Place(PlaceMsg::Pick))))));
        for f in p.others.iter().take(3) {
            rows.push(self.item(format!("{} found in {}", count(f.models.len()), pl::shown(&f.dir).display()), format!("{} \u{00b7} no download needed", pl::list_words(f)), Some(go("Use them", Some(Msg::Place(PlaceMsg::Picked(Some(f.dir.clone()))))))));
        }
        if let Some((dir, bytes)) = &p.left {
            rows.push(self.item("Old copies are still there", format!("{} in {}", gb(*bytes), pl::shown(dir).display()), Some(btn("Clear", Some(Msg::Place(PlaceMsg::Tidy))))));
        }
        if let Some(r) = p.reinstall.filter(|_| p.missing.is_none()) {
            rows.push(Item::Row(small(match r {
                pl::Reinstall::Kept => "Safe when DiscoveryOS is reinstalled, unless you install on this drive. Choose this folder here afterwards.",
                _ => r.words(),
            }).into()));
        }
        section("Where models are kept", rows)
    }

    /// Something is being moved: the program stays, and downloads wait.
    pub(super) fn stop_moving(&mut self) {
        let _ = self.update_place(PlaceMsg::Stop);
    }
}

/// Run the helper, passing on what it says, then take the voices along.
fn carry(home: &Path, picked: &Path, input: &std::sync::Mutex<Option<std::process::ChildStdin>>, say: &mut dyn FnMut(u64, u64, String)) -> Result<String, String> {
    use std::process::{Command, Stdio};
    let mut c = Command::new("pkexec").args(["/usr/bin/discovery", "ai", "models", "move"]).arg(picked).arg("--app").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("The models couldn't be moved ({e})."))?;
    *held(input) = c.stdin.take();
    let (mut to, mut lost) = (None, String::new());
    for l in std::io::BufReader::new(c.stdout.take().ok_or("The models couldn't be moved.")?).lines().map_while(Result::ok) {
        if let Some(rest) = l.strip_prefix("@ ") {
            let mut p = rest.splitn(3, ' ');
            if let (Some(Ok(a)), Some(Ok(b)), Some(w)) = (p.next().map(str::parse), p.next().map(str::parse), p.next()) {
                say(a, b, w.to_string());
            }
        } else if let Some(d) = l.strip_prefix("= ") {
            to = Some(PathBuf::from(d));
        } else if let Some(l) = l.strip_prefix("! ") {
            lost = l.to_string();
        }
    }
    let o = c.wait_with_output().map_err(|e| e.to_string())?;
    match (o.status.code(), to) {
        (Some(0), Some(engine)) => {
            say(1, 1, "Taking the voices along".into());
            pl::move_extras(home, &pl::shown(&engine)).map(|()| lost)
        }
        // pkexec's own: the password was not given.
        (Some(126 | 127), _) => Err("Nothing was moved: it needs your password.".into()),
        _ => {
            let e = String::from_utf8_lossy(&o.stderr);
            let last = e.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("The models couldn't be moved.").trim_start_matches("discovery: ").trim_start_matches("error: ").to_string();
            let mut ch = last.trim_end_matches('.').chars();
            Err(ch.next().map(|f| f.to_uppercase().chain(ch).collect::<String>() + ".").unwrap_or_default())
        }
    }
}
