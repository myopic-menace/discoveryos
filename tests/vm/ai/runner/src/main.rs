use discovery_core::localai::{self as la, *};
use std::sync::{Arc, atomic::AtomicBool};
use std::path::PathBuf;
// runner HOME MODEL FILE ; FILE: "# name" starts a chat, "@path" attaches, other lines are the person's messages in turn; "%files" etc none
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let home = PathBuf::from(&a[1]);
    let text = std::fs::read_to_string(&a[3]).unwrap();
    let prefs = la::load_prefs(&home);
    let ms = la::models(&home, &prefs);
    let model = ms.iter().find(|m| m.id == a[2]).cloned().expect("model");
    let mut chat = Chat { id: la::new_id("chat"), effort: 1, ..Default::default() };
    let mut att = vec![];
    for l in text.lines() {
        if l.trim().is_empty() { continue; }
        if let Some(n) = l.strip_prefix("# ") { chat = Chat { id: la::new_id("chat"), effort: 1, ..Default::default() }; println!("\n######## {n}"); continue; }
        if let Some(p) = l.strip_prefix('@') { match la::attach(&home, &chat.id, std::path::Path::new(p)) { Ok(x) => att.push(x), Err(e) => println!("ATTACH FAILED: {e}") }; continue; }
        println!("\n>>> {l}");
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        chat.msgs.push(Msg { user: true, text: l.replace("\\n", "\n"), at: now, attachments: std::mem::take(&mut att), ..Default::default() });
        let req = Request { home: home.clone(), chat: chat.clone(), model: model.clone(), carry_on: false };
        let mut m = Msg { user: false, by: model.name.clone(), ..Default::default() };
        let t = std::time::Instant::now(); let mut first = None; let mut err = None;
        la::run(&req, &Arc::new(AtomicBool::new(false)), &mut |e| match e {
            Event::Text(t2) => { first.get_or_insert(t.elapsed().as_secs()); m.text.push_str(&t2) }
            Event::Tool(n) => { println!("  [tool {}: {}]", n.name, n.words); m.tools.push(n) }
            Event::File(f) => { println!("  [file {f}]"); m.files.push(f) }
            Event::TakeBack(x) => { println!("  [take back {} chars]", x.len()); m.text.truncate(m.text.len().saturating_sub(x.len())) }
            Event::FileInstead(o, f) => println!("  [file {f} instead of {o}]"),
            Event::Source(s) => println!("  [source {}]", s.path),
            Event::CutShort => println!("  [cut short]"),
            Event::Summary(..) => println!("  [summary]"),
            Event::Status(s) => println!("  [status {s}]"),
            Event::Thinking(_) => {}
            Event::Done(e) => err = e,
        });
        println!("{}\n  ({} s, first word {:?} s){}", m.text.trim(), t.elapsed().as_secs(), first, err.as_ref().map(|e| format!(" ERROR: {e}")).unwrap_or_default());
        m.error = err.unwrap_or_default();
        chat.msgs.push(m);
        let _ = la::save_chat(&home, &chat);
    }
}
