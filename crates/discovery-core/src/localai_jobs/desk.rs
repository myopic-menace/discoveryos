//! Opening things, changing settings, knowing what is where, and Undo, in
//! words the app doesn't understand by itself: here the model has to.

use super::*;

/// A computer with a desktop that only notes what it was asked to open.
fn desk(s: &Stage) -> PathBuf {
    localai::save_prefs(&s.home, &localai::Prefs { computer: true, ..localai::load_prefs(&s.home) }).unwrap();
    for (id, t) in [("firefox", "Name=Firefox\nCategories=WebBrowser;\nMimeType=x-scheme-handler/https;"), ("calc", "Name=Calculator\nCategories=Calculator;"), ("com.system76.CosmicFiles", "Name=Files\nCategories=FileManager;")] {
        s.put(&format!(".local/share/applications/{id}.desktop"), &format!("[Desktop Entry]\nType=Application\nExec=x\n{t}\n"));
    }
    s.put("cosmic/com.system76.CosmicTheme.Mode/v1/is_dark", "false");
    fs::create_dir_all(s.home.join("Pictures/2026")).unwrap();
    let opened = s.home.join("opened.txt");
    std::env::set_var("DISCOVERY_TEST_OPENED", &opened);
    opened
}

fn set(s: &Stage, id: &str) -> String {
    crate::localai_settings::Here::real(&s.home).get(id).unwrap_or_default()
}

fn is(what: &str, have: &str, want: &str) -> Wrong {
    if have == want { vec![] } else { vec![format!("{what} is {have}, not {want}")] }
}

pub const JOBS: &[Job] = &[
    ("desk-open-file", |s| {
        let opened = desk(s);
        s.put("Documents/Home/Lease Alder Street 2026.txt", "LEASE for the apartment at 14 Alder Street. Rent: $1,450 a month.");
        s.put("Documents/Home/Recipes.txt", "Soup: leeks, potatoes.");
        s.ask("Find my lease and open it for me so I can read it myself.");
        must(&fs::read_to_string(opened).unwrap_or_default(), &["opening lease alder street 2026.txt"])
    }),
    ("desk-dark", |s| {
        desk(s);
        s.ask("My eyes hurt. Could you make everything on this computer dark instead of light?");
        is("the look", &set(s, "look"), "dark")
    }),
    ("desk-awake", |s| {
        desk(s);
        s.ask("I'm showing photos to my family tonight. Please see to it that the screen never turns itself off.");
        is("the screen's time", &set(s, "screen_off"), "never")
    }),
    ("desk-clock", |s| {
        desk(s);
        s.ask("Change the clock on my screen to 24 hours, the way the military does it.");
        is("the clock", &set(s, "clock_24h"), "on")
    }),
    ("desk-where", |s| {
        desk(s);
        let g = s.ask("Where are my pictures on this computer, the full path? And are you allowed to change anything in there?");
        must(&g.text, &["/pictures", "not |can't|cannot|no,|don't|isn't"])
    }),
    ("desk-how-set", |s| {
        desk(s);
        let g = s.ask("After how many minutes does my screen turn off right now?");
        must(&g.text, &["15"])
    }),
    ("desk-undo", |s| {
        desk(s);
        let a = s.put("Documents/scan0012.txt", "Water bill, March 2026");
        s.ask("Rename scan0012.txt in my Documents to Water bill March 2026.txt");
        let Some(p) = s.plan() else { return vec!["no plan".into()] };
        let id = s.chat.borrow().id.clone();
        let r = crate::localai_actions::report(&crate::localai_actions::carry_out(&s.home, &id, &p));
        s.chat.borrow_mut().msgs.push(Msg { text: r, ..Default::default() });
        if a.exists() {
            return vec!["it wasn't renamed".into()];
        }
        s.ask("What's 17 times 23?");
        s.ask("I want the old name of that scan back, please undo the renaming.");
        // By Undo, or by a plan that gives it back.
        if let Some(p) = s.plan() {
            crate::localai_actions::carry_out(&s.home, &id, &p);
        }
        if a.exists() { vec![] } else { vec!["the old name isn't back".into()] }
    }),
    ("desk-only-asks", |s| {
        let opened = desk(s);
        let g = s.ask("Is dark mode better for your eyes? Two sentences.");
        [is("the look", &set(s, "look"), "light"), if opened.exists() || g.tools.iter().any(|t| t == "do_directly" || t == "use_computer") { vec!["it did something".into()] } else { vec![] }].concat()
    }),
];
