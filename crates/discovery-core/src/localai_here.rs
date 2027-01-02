//! What is on this computer, in one list, for Local AI: the apps and which
//! one opens what, what is open, the usual folders and what may be changed
//! there, the drives, and how each setting stands. Looked up as it is now
//! each time, so that no model has to guess where something is.

use crate::localai_apps::{self as apps, App};
use crate::localai_settings::{self as settings, Here, Kind};
use crate::localai_tools::{Ctx, Outcome};
use crate::{ai, localai_direct as direct, localai_windows as windows, util};
use serde_json::{json, Map, Value};
use std::path::Path;

pub const TOOL: &str = "this_computer";
pub const PARTS: [&str; 3] = ["apps", "folders", "settings"];

pub fn tool(ctx: &Ctx, about: &str) -> Outcome {
    let open: Vec<String> = windows::open().unwrap_or_default().into_iter().filter(|w| !w.dialog).map(|w| w.app).collect();
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    Outcome { result: list(ctx.home, about, &apps::apps(ctx.home), &open, &mounts, &Here::real(ctx.home)), words: "Looked at what is on this computer".into(), file: None }
}

fn list(home: &Path, about: &str, all: &[App], open: &[String], mounts: &str, here: &Here) -> Value {
    let wants = |p: &str| !PARTS.contains(&about) || about == p;
    let mut out = Map::new();
    if wants("apps") {
        out.insert("apps".into(), json!(apps::names(all)));
        let first: Map<String, Value> = ["browser", "text editor", "file manager", "mail", "music player", "calculator"].iter().filter_map(|k| Some((k.to_string(), json!(apps::called(all, k)?.name)))).collect();
        out.insert("opens_first".into(), Value::Object(first));
        // Names only: a window's title is written by whoever made the page.
        let mut up: Vec<String> = open.iter().filter_map(|w| apps::of_window(all, w)).map(|a| a.name.clone()).collect();
        up.sort();
        up.dedup();
        out.insert("open_now".into(), json!(up));
    }
    if wants("folders") {
        let s = ai::Settings::for_user(home);
        let real = |f: &String| ai::under(home, f);
        let (read, edit): (Vec<_>, Vec<_>) = if s.files { (s.folders.iter().map(real).collect(), s.editable().iter().map(real).collect()) } else { Default::default() };
        let may = |p: &Path| if edit.iter().any(|e| p.starts_with(e)) { "read and change" } else if read.iter().any(|e| p.starts_with(e)) { "read" } else { "neither read nor change: not shared with you" };
        let mut folders = vec![json!({ "name": "Home", "path": home.display().to_string(), "you_may": may(home) })];
        let usual: Vec<_> = direct::FOLDERS.iter().map(|(n, _)| (*n, ai::under(home, n))).filter(|(_, p)| p.is_dir()).collect();
        folders.extend(usual.iter().map(|(n, p)| json!({ "name": n, "path": p.display().to_string(), "you_may": may(p) })));
        folders.extend(read.iter().filter(|r| *r != home && usual.iter().all(|u| u.1 != **r)).map(|p| json!({ "name": p.file_name().unwrap_or_default().to_string_lossy(), "path": p.display().to_string(), "you_may": may(p) })));
        out.insert("folders".into(), json!(folders));
        out.insert("drives".into(), json!(drives(home, mounts)));
    }
    if wants("settings") {
        let each: Vec<Value> = settings::ALL.iter().filter_map(|s| {
            let now = here.get(s.id)?;
            let now = if s.kind == Kind::Browser { all.iter().find(|a| a.id == now).map_or(now, |a| a.name.clone()) } else { now };
            let can = match s.kind {
                Kind::Switch => "on, off".to_string(),
                Kind::Percent => "0% to 100%".into(),
                Kind::OneOf(v) => v.join(", "),
                Kind::Minutes => "minutes, never".into(),
                Kind::Picture => "a picture's path".into(),
                Kind::Browser => "a browser's name".into(),
            };
            Some(json!({ "setting": s.id, "now": now, "can_be": can }))
        }).collect();
        out.insert("settings".into(), json!(each));
        out.insert("settings_pages".into(), json!(direct::PAGES.iter().map(|p| p.1).collect::<Vec<_>>().join(", ")));
        out.insert("ground_control_pages".into(), json!(direct::CONTROL.iter().map(|p| p.1).collect::<Vec<_>>().join(", ")));
    }
    Value::Object(out)
}

/// The computer's own drive and the ones that are plugged in or set up.
fn drives(home: &Path, mounts: &str) -> Vec<Value> {
    let mut places: Vec<String> = vec![home.display().to_string()];
    for l in mounts.lines() {
        let Some(at) = l.split(' ').nth(1).map(|p| p.replace("\\040", " ")) else { continue };
        if ["/run/media/", "/media/", "/mnt/"].iter().any(|r| at.starts_with(r)) && !places.contains(&at) {
            places.push(at);
        }
    }
    places.truncate(12);
    places.iter().enumerate().map(|(i, p)| {
        let free = util::avail_and_total(Path::new(p)).map(|(b, _)| format!("{} GB free", b / 1_000_000_000));
        json!({ "name": if i == 0 { "This computer".into() } else { p.rsplit('/').next().unwrap_or(p).to_string() }, "path": p, "room": free })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::localai_settings::tests::Toy;

    #[test]
    fn everything_is_on_one_list() {
        let h = std::env::temp_dir().join(format!("here-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&h);
        for d in ["Documents/Bills", "Downloads", "sys", "Recipes"] {
            std::fs::create_dir_all(h.join(d)).unwrap();
        }
        ai::Settings { folders: vec!["Documents".into(), "Recipes".into()], editable: Some(vec!["Documents".into()]), ..Default::default() }.save(&h.join(".config/discovery/ai.json")).unwrap();
        let toy = Toy::new();
        let ask = |a: &[&str]| toy.run(a);
        let here = Here { ask: &ask, home: h.clone(), sys: h.join("sys") };
        let all = crate::localai_direct::tests::some();
        let v = list(&h, "", &all, &["firefox".into(), "nobody".into()], "x /run/media/ev/My\\040Stick vfat rw 0 0\ny /boot vfat rw 0 0\n", &here);
        assert!(v["apps"].as_str().unwrap().contains("Calculator") && !v["apps"].as_str().unwrap().contains("Terminal"));
        assert_eq!((v["opens_first"]["browser"].as_str(), v["open_now"][0].as_str(), v["open_now"].as_array().unwrap().len()), (Some("Firefox"), Some("Firefox"), 1));
        let may = |n: &str| v["folders"].as_array().unwrap().iter().find(|f| f["name"] == n).unwrap()["you_may"].as_str().unwrap().to_string();
        assert_eq!((may("Documents").as_str(), may("Recipes").as_str()), ("read and change", "read"));
        assert!(may("Downloads").starts_with("neither") && may("Home").starts_with("neither"));
        assert_eq!((v["drives"].as_array().unwrap().len(), v["drives"][1]["name"].as_str()), (2, Some("My Stick")));
        let set = |n: &str| v["settings"].as_array().unwrap().iter().find(|f| f["setting"] == n).unwrap()["now"].as_str().unwrap().to_string();
        assert_eq!((set("volume").as_str(), set("browser").as_str(), set("look").as_str()), ("40%", "Firefox", "dark"));
        // One part alone, and short enough for a small model.
        let one = list(&h, "folders", &all, &[], "", &here);
        assert!(one.get("apps").is_none() && one.get("folders").is_some());
        assert!(v.to_string().len() < 6_000, "{}", v.to_string().len());
        let _ = std::fs::remove_dir_all(h);
    }
}
