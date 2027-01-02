use super::*;

fn have_browser() -> bool {
    let b = page::available();
    if !b {
        eprintln!("skipped: no browser");
    }
    b
}

fn plants() -> (Project, Files) {
    // The example every model is shown has to work itself.
    let w = read_answer(HOW, true);
    let (f, wrong) = put_in(Kind::Desktop, &Files::new(), &w, "tests-01.js", &|_| None);
    assert!(wrong.is_empty(), "{wrong:?}");
    let p = Project { id: "app-t".into(), name: "Plants".into(), order: vec!["plants.js".into(), "plants-screen.js".into()], asks: vec!["Plants".into()], ..Default::default() };
    (p, f)
}

#[test]
fn answers_are_read_however_they_are_dressed() {
    let t = "Sure!\n**FILE: `src/Meals_Screen.js`**\n```js\nconst a = 1;\n```\n## EDIT: meals.js\n```\n<<<<<<< SEARCH\nold\n=======\nnew\n>>>>>>> REPLACE\n```\n### TESTS\n```js\ntest('x', async t => {});\n```\n### FILE: cut.js\n```js\nhalf";
    let w = read_answer(t, true);
    assert_eq!(w.whole, [("meals-screen.js".to_string(), "const a = 1;\n".to_string())]);
    assert_eq!(w.edits, [("meals.js".to_string(), vec![("old\n".to_string(), "new\n".to_string())])]);
    assert_eq!(w.tests.as_deref(), Some("test('x', async t => {});\n"));
    let base = Files::from([("meals.js".to_string(), "a\n  old\nb\n".to_string())]);
    let (f, wrong) = put_in(Kind::Desktop, &base, &w, "tests-03.js", &|_| None);
    assert!(wrong.is_empty() && f["meals.js"].contains("new") && !f["meals.js"].contains("old") && f.contains_key("tests-03.js"), "{f:?} {wrong:?}");
}

#[test]
fn a_model_cannot_write_anywhere_else() {
    for n in ["../x.js", "/etc/x.js", "a/b.js", "index.html", "kit.js", ".js", "a b.js", "x.JS", "build.rs", "x.js\n"] {
        assert!(fits(Kind::Desktop, n).is_err(), "{n}");
    }
    for n in ["src/../../x.rs", "/src/x.rs", "src//x.rs", "src/.x.rs", "build.rs", "Cargo.lock", ".cargo/config.toml", "src/x.js", "src/x.rs\n"] {
        assert!(fits(Kind::Cosmic, n).is_err(), "{n}");
    }
    for (k, n) in [(Kind::Desktop, "a-1.js"), (Kind::Cosmic, "src/my_rules.rs"), (Kind::Cosmic, "Cargo.toml"), (Kind::Native, "src/forge/app/MainActivity.java"), (Kind::Native, "res/values/strings.xml")] {
        assert!(fits(k, n).is_ok(), "{n}");
    }
    let (f, wrong) = put_in(Kind::Desktop, &Files::new(), &Written { whole: vec![("cargo.toml".into(), "x".into())], ..Default::default() }, "tests-01.js", &|_| None);
    assert!(f.is_empty() && wrong.len() == 1);
    // A link in the folder is neither read nor written through.
    let h = std::env::temp_dir().join(format!("discovery-build-{}", std::process::id()));
    let _ = fs::remove_dir_all(&h);
    let src = folder(&h, "app-x").join("src");
    fs::create_dir_all(&src).unwrap();
    fs::write(h.join("private.js"), "secret").unwrap();
    std::os::unix::fs::symlink(h.join("private.js"), src.join("a.js")).unwrap();
    assert!(files(&h, "app-x").is_empty());
    write_folder(&src, &Files::from([("a.js".to_string(), "mine".to_string())])).unwrap();
    assert_eq!(fs::read_to_string(h.join("private.js")).unwrap(), "secret");
    assert_eq!(files(&h, "app-x")["a.js"], "mine");
    assert!(folder(&h, "../../x").starts_with(dir(&h)));
    let _ = fs::remove_dir_all(&h);
}

#[test]
fn every_step_can_be_gone_back_to() {
    let h = std::env::temp_dir().join(format!("discovery-undo-{}", std::process::id()));
    let _ = fs::remove_dir_all(&h);
    let (mut p, f) = plants();
    keep(&h, &mut p, Some(&f)).unwrap();
    let made = hand_over(&h, &mut p).unwrap();
    assert!(made.exists() && crate::localai_extras::apps(&h).len() == 1);
    remember(&h, &p, "My plants").unwrap();
    before_change(&h, &p).unwrap();
    assert_eq!(points(&h, &p.id).len(), 1);
    // A change of two pieces, each with its own point.
    p.asks.push("change it".into());
    for t in ["one", "two"] {
        let mut g = f.clone();
        g.insert("plants.js".into(), t.into());
        keep(&h, &mut p, Some(&g)).unwrap();
        remember(&h, &p, t).unwrap();
    }
    // Undo takes the whole change back, and can be taken back itself.
    let (back, to) = go_back(&h, &p, None).unwrap();
    assert!(files(&h, &p.id) == f && back.asks.len() == 1 && back.made == p.made && to == "My plants");
    let all = points(&h, &p.id);
    assert!(all.len() == 4 && all[3].words == "two", "{all:?}");
    let (back, _) = go_back(&h, &back, Some(all[1].n)).unwrap();
    assert!(files(&h, &p.id)["plants.js"] == "one" && back.asks.len() == 2);
    assert!(go_back(&h, &back, Some(99)).is_err());
    // One build at a time.
    let one = Turn::take(&h, &p.id);
    assert!(one.is_some() && Turn::take(&h, &p.id).is_none());
    drop(one);
    assert!(Turn::take(&h, &p.id).is_some());
    delete(&h, &p.id).unwrap();
    assert!(projects(&h).is_empty() && crate::localai_extras::apps(&h).is_empty());
    let _ = fs::remove_dir_all(&h);
}

#[test]
fn a_yes_is_a_yes_and_a_wish_is_not() {
    for t in ["go", "Yes, looks good!", "ok, go ahead", "That's great, start building", "yes please"] {
        assert!(yes(t), "{t}");
    }
    for t in ["", "yes but in metric", "go with 5 pieces", "no", "the plan", "I'd like a dark look", "add a timer and go"] {
        assert!(!yes(t), "{t}");
    }
    assert!(calls_off("never mind") && !calls_off("Never mind the charts, but keep the list and the goals for each day"));
}

#[test]
fn the_example_works_and_mistakes_are_found() {
    if !have_browser() {
        return;
    }
    let (p, f) = plants();
    let stop = AtomicBool::new(false);
    let t = try_page(Path::new("/nowhere"), &p, &f, &stop).unwrap();
    assert!(t.fine() && t.looks.is_empty() && t.passed == 1 && !t.pictures.is_empty(), "{t:?}");
    if let Some(d) = std::env::var_os("LOOKS_DIR") {
        fs::write(Path::new(&d).join("plants.png"), &t.pictures[0]).unwrap();
    }
    let with = |n: &str, from: &str, to: &str| {
        let mut g = f.clone();
        assert!(g[n].contains(from));
        g.insert(n.into(), g[n].replace(from, to));
        try_page(Path::new("/nowhere"), &p, &g, &stop).unwrap()
    };
    let t = with("plants.js", "const l = allPlants(), i", "const l = allPlantz(), i");
    assert!(!t.fine() && format!("{t:?}").contains("plants.js, line 3"), "{t:?}");
    let t = with("plants.js", "save('plants', l);", "save('plants', l;");
    assert!(t.broken[0].contains("plants.js, line 5"), "{t:?}");
    let t = with("plants-screen.js", "'Watered ' + ", "'Wet ' + ");
    assert!(t.broken.is_empty() && t.failed.len() == 1 && t.failed[0].0 == "tests-01.js" && t.failed[0].1.contains("The screen says"), "{t:?}");
    let t = with("plants-screen.js", "'Water', e", "'Rain', e");
    assert!(t.failed[0].1.contains("On the screen:"), "{t:?}");
}

/// A whole function under EDIT, without SEARCH, goes in the place of the one
/// of that name: it once took the place of the file.
#[test]
fn an_edit_without_search_keeps_the_rest() {
    let file = "const a = 1;\n\nfunction form() {\n  old();\n}\n\naddScreen({\n  id: 'today', name: 'Today',\n});\n";
    let mut f = Files::new();
    f.insert("t.js".into(), file.into());
    let none = |_: &str| None;
    let w = read_answer("### EDIT: t.js\n```js\nfunction form() {\n  fresh();\n}\n\nfunction more() {\n  x();\n}\n```\n", true);
    let (out, wrong) = put_in(Kind::Desktop, &f, &w, "tests-01.js", &none);
    assert!(wrong.is_empty(), "{wrong:?}");
    assert_eq!(out["t.js"], "const a = 1;\n\nfunction form() {\n  fresh();\n}\n\naddScreen({\n  id: 'today', name: 'Today',\n});\n\nfunction more() {\n  x();\n}\n");
    let w = read_answer("### EDIT: t.js\n```js\naddScreen({\n  id: 'today', name: 'Now',\n});\n```\n", true);
    assert!(put_in(Kind::Desktop, &f, &w, "", &none).0["t.js"].contains("old();\n}\n\naddScreen({\n  id: 'today', name: 'Now'"));
    // Loose lines say nothing about where they go.
    let w = read_answer("### EDIT: t.js\n```js\n  old2();\n```\n", true);
    let (out, wrong) = put_in(Kind::Desktop, &f, &w, "", &none);
    assert!(wrong.len() == 1 && wrong[0].contains("SEARCH") && out == f, "{wrong:?}");
}

/// A form asks only for what fits what was picked, and forgets the rest.
#[test]
fn a_box_with_a_when_comes_and_goes() {
    if !page::available() {
        eprintln!("skipped: no browser here");
        return;
    }
    let mut f = Files::new();
    f.insert("a-screen.js".into(), "addScreen({ id: 'a', name: 'Log', icon: 'home', draw(el) { el.append(button('Log', () => form('Log', [{ name: 'kind', label: 'Kind', type: 'select', options: ['Weight', 'Water'] }, { name: 'kg', label: 'Kilograms', type: 'number', required: true, when: v => v.kind === 'Weight' }, { name: 'n', label: 'Glasses', type: 'number', required: true, when: v => v.kind === 'Water' }], {}, v => { save('got', v); redraw(); }), 'main'), h('p', null, JSON.stringify(load('got', null)))); } });".into());
    f.insert("tests-01.js".into(), "test('only what fits is asked', async t => { await t.tap('Log', 0); await t.gone('Glasses'); await t.fill('Kind', 'Water'); await t.gone('Kilograms'); await t.fill('Glasses', 2); await t.tap('Save'); t.same(load('got', null), { kind: 'Water', kg: null, n: 2 }); });".into());
    let p = Project { id: "app-when".into(), name: "Log".into(), ..Default::default() };
    let t = try_page(Path::new("/nowhere"), &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.broken.is_empty() && t.failed.is_empty() && t.passed == 1, "{t:?}");
}

/// What was typed in a form went when the mouse was let go beside it, or its
/// edge was pressed, and a copy that didn't fit was half brought back.
#[test]
fn a_form_stays_and_a_copy_comes_back_whole() {
    if !page::available() {
        eprintln!("skipped: no browser here");
        return;
    }
    let mut f = Files::new();
    f.insert("a-screen.js".into(), "addScreen({ id: 'a', name: 'Log', icon: 'help', draw(el) { el.append(button('Log', () => form('Write', [{ name: 'kind', label: 'Kind' }], {}, () => {}))); } });".into());
    f.insert("tests-01.js".into(), "\
const press = (from, x, y, tx, ty) => { const d = document.querySelector('dialog'), at = (x, y) => ({ bubbles: true, clientX: x, clientY: y }); (from || d).dispatchEvent(new PointerEvent('pointerdown', at(x, y))); d.dispatchEvent(new MouseEvent('click', at(tx ?? x, ty ?? y))); return wait(60); };
const wait = ms => new Promise(r => setTimeout(r, ms)), open = () => !!document.querySelector('dialog[open]');
test('a form stays', async t => { await t.tap('Log', 0); const b = document.querySelector('dialog').getBoundingClientRect(); await press(null, b.left + 4, b.top + 4); t.check(open(), 'its edge closed it'); await press(document.querySelector('dialog input'), b.left + 40, b.top + 40, 2, 2); t.check(open(), 'a mouse let go beside it closed it'); await press(null, 2, 2); t.check(!open(), 'a press beside it should close it'); });
test('what was typed stays', async t => { await t.tap('Log', 0); await t.fill('Kind', 'long words'); await press(null, 2, 2); t.check(open(), 'what was typed is gone'); });
test('a copy that does not fit changes nothing', async t => { save('a', 'mine'); save('b', 'too'); window.File = Blob; HTMLInputElement.prototype.click = function () { Object.defineProperty(this, 'files', { value: [new Blob([JSON.stringify({ app: document.title, kept: { a: '\"old\"', c: 'x'.repeat(6e6) } })])] }); this.onchange(); }; await t.tap('More', 0); await t.tap('Bring back a copy'); await t.tap('Replace', 0); await t.see('no room for that copy'); t.same([load('a', 0), load('b', 0), load('c', 0)], ['mine', 'too', 0]); });
".into());
    let p = Project { id: "app-form".into(), name: "Log".into(), ..Default::default() };
    let t = try_page(Path::new("/nowhere"), &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.broken.is_empty() && t.failed.is_empty() && t.passed == 3, "{t:?}");
}

/// A day asked for from a date moved that date itself, so the next one was
/// counted from there; and a number the box can't read was kept as nothing.
#[test]
fn days_are_counted_from_the_date_given_and_odd_numbers_are_told() {
    if !page::available() {
        eprintln!("skipped: no browser here");
        return;
    }
    let mut f = Files::new();
    f.insert("a-screen.js".into(), "addScreen({ id: 'a', name: 'Log', icon: 'home', draw(el) { el.append(button('Log', () => form('Write', [{ name: 'kg', label: 'Kilograms', type: 'number' }], {}, v => { save('got', v); }))); } });".into());
    f.insert("tests-01.js".into(), "\
test('a date stays', async t => { const d = new Date(2027, 0, 30, 12); t.same([addDays(d, 1), addDays(d, 2), addDays(d, -1)], ['2027-01-31', '2027-02-01', '2027-01-29']); });
test('an odd number is told', async t => { await t.tap('Log', 0); const b = document.querySelector('dialog input'); b.focus(); document.execCommand('insertText', false, '12 kg'); t.check(b.validity.badInput, 'the box took it'); await t.tap('Save', 0); await t.see('must be a number'); t.same(load('got', null), null); });
".into());
    let p = Project { id: "app-days".into(), name: "Log".into(), ..Default::default() };
    let t = try_page(Path::new("/nowhere"), &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.broken.is_empty() && t.failed.is_empty() && t.passed == 2, "{t:?}");
}

/// "A copy was saved" came before the phone had even asked where to, and a
/// picture saved on a phone was called "file".
#[test]
fn a_copy_is_saved_when_it_is() {
    if !page::available() {
        eprintln!("skipped: no browser here");
        return;
    }
    let mut f = Files::new();
    f.insert("a-screen.js".into(), "addScreen({ id: 'a', name: 'Log', icon: 'home', draw(el) { el.append(h('p', null, 'Hello')); } });".into());
    f.insert("tests-01.js".into(), "\
const copy = async (t, save) => { window.Phone = { saveFile: save }; await t.tap('More', 0); await t.tap('Save a copy of my entries'); };
test('thought better of it', async t => { await copy(t, async () => false); await t.wait(200); t.check(!t.sees('was saved'), 'it says saved'); });
test('no room', async t => { await copy(t, async () => { throw new Error('full'); }); await t.see('could not be saved'); });
test('a photo beside it', async t => { await keepFile(new File(['x'], 'a.txt')); await copy(t, async () => true); await t.see('files you added are not in it'); });
test('a picture keeps its name', async t => { let n; window.Phone = { saveFile: async (name, b) => { n = [name, b instanceof Blob]; } }; saveAs('cat.png', new Blob(['x'])); t.same(n, ['cat.png', true]); });
".into());
    let p = Project { id: "app-copy".into(), name: "Log".into(), ..Default::default() };
    let t = try_page(Path::new("/nowhere"), &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.broken.is_empty() && t.failed.is_empty() && t.passed == 4, "{t:?}");
}

/// Pages opened from a folder share what a browser keeps: two apps with the
/// same words for things must not read each other's.
#[test]
fn two_apps_dont_share_what_they_keep() {
    let page = |id: &str| page_of(Path::new("/nowhere"), &Project { id: id.into(), name: "A".into(), ..Default::default() }, &Files::new(), false).0;
    assert!(page("app-1").contains("window.APP_ID = 'app-1'") && page("app-2'<").contains("window.APP_ID = 'app-2'"));
    assert!(KIT_JS.contains("PRE = 'app:' + OWN") && KIT_JS.contains("indexedDB.open(OWN + 'files'"));
}

/// What a model had to stop in the middle of ends at a whole word.
#[test]
fn a_sentence_that_ran_out_of_room_ends_at_a_word() {
    assert_eq!(whole_words("Press Save, then it is ke", 25), "Press Save, then it is");
    assert_eq!(whole_words("Press Save, then it", 13), "Press Save");
    assert_eq!(whole_words("Press Save.", 11), "Press Save.");
    assert_eq!(whole_words("Press  Save", 40), "Press Save");
}

/// The name of a file inside its code block, and one whose block only ends:
/// both came in one real answer, and all but the tests was lost.
#[test]
fn names_inside_code_blocks_are_read() {
    let w = read_answer("```js\n### FILE: a.js\nconst a = 1;\n```\n\n### FILE: b-screen.js\nfunction b() {\n  return a;\n}\n```\n\n### TESTS\n```js\ntest('b', t => t.same(b(), 1));\n```\n", true);
    assert_eq!(w.whole, [("a.js".to_string(), "const a = 1;\n".to_string()), ("b-screen.js".into(), "function b() {\n  return a;\n}\n".into())]);
    assert_eq!(w.tests.as_deref(), Some("test('b', t => t.same(b(), 1));\n"));
    let w = read_answer("```js\n### FILE: a.js\n1;\n### FILE: b.js\n2;\n### TESTS\n3;\n```\n", true);
    assert_eq!((w.whole.len(), w.whole[1].1.as_str(), w.tests.as_deref()), (2, "2;\n", Some("3;\n")));
    // Words between a name and its block aren't code.
    let w = read_answer("### FILE: a.js\nThis one is new.\n```\nconst a = 1;\n```\n", true);
    assert_eq!(w.whole, [("a.js".to_string(), "const a = 1;\n".to_string())]);
}

/// With DISCOVERY_PAGE_BROWSER. Real code of a model: what was added when is
/// lost by a change, and the list breaks once there are two. Its tests passed.
#[test]
#[ignore = "needs a browser"]
fn what_breaks_with_two_entries_is_found() {
    let home = std::env::temp_dir().join(format!("forge-random-{}", std::process::id()));
    let p = Project { id: "app-random".into(), name: "Recipes".into(), ..Default::default() };
    let mut f = Files::new();
    f.insert("recipes.js".into(), "const allRecipes = () => load('recipes', []).sort((a, b) => b.added.localeCompare(a.added));\nfunction saveRecipe(r) {\n  const l = load('recipes', []), i = l.findIndex(x => x.id === r.id);\n  if (i >= 0) l[i] = r; else l.push({ ...r, id: r.id || id(), added: r.added || today() });\n  save('recipes', l);\n}\n".into());
    f.insert("recipes-screen.js".into(), "function editRecipe(r) {\n  form(r ? 'Change recipe' : 'Add a recipe', [{ name: 'name', label: 'Name', required: true }, { name: 'parts', label: 'Ingredients', type: 'rows', fields: [{ name: 'what', label: 'Ingredient', required: true }, { name: 'amount', label: 'Amount', type: 'number' }] }], r || { parts: [] }, v => { saveRecipe({ id: r?.id, name: v.name.trim(), parts: v.parts }); redraw(); }, r && { remove() { save('recipes', allRecipes().filter(x => x.id !== r.id)); redraw(); } });\n}\naddScreen({ id: 'recipes', name: 'Recipes', icon: 'book', actions: () => iconButton('add', 'Add a recipe', () => editRecipe()), draw: () => list(allRecipes(), r => ({ title: r.name, onclick: () => editRecipe(r) })) });\n".into());
    f.insert("tests-01.js".into(), "test('change', async t => { await t.tap('Add a recipe'); await t.fill('Name', 'Soup'); await t.tap('Save'); await t.tap('Soup'); await t.fill('Name', 'Stew'); await t.tap('Save'); await t.see('Stew'); });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    eprintln!("{t:?}");
    assert!(t.passed == 1 && t.broken.is_empty() && t.failed.len() == 1 && t.failed[0].0 == "tests-01.js" && t.failed[0].1.contains("recipes.js, line 1"), "{t:?}");
    let good = f["recipes.js"].replace("l[i] = r;", "l[i] = { ...l[i], ...r };");
    f.insert("recipes.js".into(), good);
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.fine(), "{t:?}");
}

/// With DISCOVERY_PAGE_BROWSER: every app of the home folder DISCOVERY_TRY_OUT,
/// tried out again as it is. What is said now and wasn't then is new in the tester.
#[test]
#[ignore = "needs a browser and apps"]
fn apps_made_before_are_tried_again() {
    let home = PathBuf::from(std::env::var_os("DISCOVERY_TRY_OUT").expect("set DISCOVERY_TRY_OUT"));
    for p in projects(&home).iter().filter(|p| p.kind.web()) {
        let t = std::time::Instant::now();
        eprintln!("{} ({} pieces): {:?} [{:?}]", p.name, p.pieces.len(), try_page(&home, p, &files(&home, &p.id), &AtomicBool::new(false)), t.elapsed());
    }
}

/// The same for a folder of files, DISCOVERY_TRY_FILES, that isn't a made app yet.
#[test]
#[ignore = "needs a browser and files"]
fn loose_files_are_tried() {
    let Some(d) = std::env::var_os("DISCOVERY_TRY_FILES") else { return };
    let f: Files = std::fs::read_dir(d).unwrap().flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read_to_string(e.path()).unwrap())).collect();
    let p = Project { id: "app-loose".into(), name: "Loose".into(), kind: Kind::Android, order: std::env::var("DISCOVERY_TRY_ORDER").unwrap_or_default().split_whitespace().map(String::from).collect(), ..Default::default() };
    eprintln!("{:#?}", try_page(&std::env::temp_dir(), &p, &f, &AtomicBool::new(false)));
}

/// A real answer: first the beginning of a screen, to say where, then the
/// change itself. The beginning took the place of the whole screen.
#[test]
fn a_beginning_is_not_taken_for_the_whole() {
    let was = "let start = null;\naddScreen({\n  id: 'plan',\n  draw(el) {\n    if (!start) start = weekOf()[0];\n    el.append(list(week, day => day));\n  },\n});\naddScreen({\n  id: 'pick',\n  draw: () => 'x',\n});\n";
    let answer = "### EDIT: plan-screen.js\n\n```js\n// ... existing code ...\naddScreen({\n  id: 'plan',\n  draw(el) {\n    start = weekOf()[0];\n// ... existing code ...\n```\n\nSEARCH:\n```\n    if (!start) start = weekOf()[0];\n```\n\nREPLACE:\n```\n    start = weekOf()[0];\n```\nIt resets now.\n";
    let f: Files = [("plan-screen.js".to_string(), was.to_string())].into_iter().collect();
    let (now, wrong) = put_in(Kind::Desktop, &f, &read_answer(answer, true), "tests-02.js", &|_| None);
    assert_eq!((now["plan-screen.js"].as_str(), wrong), (was.replace("if (!start) start", "start").as_str(), vec![]));
    // The beginning alone: nothing is put in, and it's said.
    let (now, wrong) = put_in(Kind::Desktop, &f, &read_answer(answer.split("SEARCH:").next().unwrap(), true), "tests-02.js", &|_| None);
    assert!(now["plan-screen.js"] == was && wrong.len() == 1, "{wrong:?}");
}

/// With a real model in Ollama: DISCOVERY_TRY_MODEL builds what
/// DISCOVERY_TRY_ASK asks for in DISCOVERY_TRY_OUT, and goes on where it was
/// when run again. Several asks, parted by |, are changes one after another.
#[test]
#[ignore]
fn a_real_model_builds_it() {
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("set {k}"));
    let (id, asks, home) = (var("DISCOVERY_TRY_MODEL"), var("DISCOVERY_TRY_ASK"), PathBuf::from(var("DISCOVERY_TRY_OUT")));
    fs::create_dir_all(&home).unwrap();
    let model = localai::models(&home, &Default::default()).into_iter().find(|m| m.id == id).expect("the model is in Ollama");
    let stop = AtomicBool::new(false);
    let t = std::time::Instant::now();
    let mut emit = |e: Event| {
        if let Event::Tool(n) = e {
            eprintln!("[{:>5}s] {}", t.elapsed().as_secs(), n.words);
        }
    };
    let mut w = Work { home: &home, model, stop: &stop, emit: &mut emit, seen: Vec::new(), bent: Vec::new(), said: String::new() };
    for ask in asks.split('|').map(str::trim) {
        let there = projects(&home).pop();
        let mut p = match there {
            Some(p) if p.asks.iter().any(|a| a == ask) => p,
            Some(mut p) => {
                let (data, pieces) = w.plan_change(&p, &files(&home, &p.id), ask).unwrap();
                before_change(&home, &p).unwrap();
                let (change, n) = (p.pieces.iter().map(|x| x.change).max().unwrap() + 1, p.pieces.len() as u32);
                p.pieces.extend(pieces.into_iter().enumerate().map(|(i, x)| Piece { n: n + 1 + i as u32, change, ..x }));
                p.asks.push(ask.into());
                p.data = data;
                p
            }
            None => match std::env::var("DISCOVERY_TRY_OWN") {
                Ok(name) => {
                    let mut p = own::begin(&home, &name).expect("its code is in App code");
                    w.before_own(&mut p, &Files::new()).unwrap();
                    eprintln!("[{:>5}s] before: opens {} web {} failing {:?}", t.elapsed().as_secs(), p.opens, p.web, p.failing);
                    let pieces = w.plan_own(&mut p, &Files::new(), ask).unwrap();
                    eprintln!("[{:>5}s] {:?}\n{pieces:#?}", t.elapsed().as_secs(), p.spots);
                    p.pieces = pieces.into_iter().enumerate().map(|(i, x)| Piece { n: 1 + i as u32, change: 1, ..x }).collect();
                    p.asks.push(ask.into());
                    p
                }
                Err(_) => w.plan(match std::env::var("DISCOVERY_TRY_KIND").as_deref() { Ok("cosmic") => Kind::Cosmic, Ok("native") => Kind::Native, Ok("android") => Kind::Android, _ => Kind::Desktop }, ask).unwrap(),
            },
        };
        keep(&home, &mut p, None).unwrap();
        eprintln!("[{:>5}s] {}: {}", t.elapsed().as_secs(), p.name, p.pieces.iter().map(|x| x.title.clone()).collect::<Vec<_>>().join(" / "));
        let r = w.build(&mut p);
        let to = hand_over(&home, &mut p);
        let change = p.pieces.iter().map(|x| x.change).max().unwrap();
        eprintln!("[{:>5}s] {r:?} {to:?}\n{}", t.elapsed().as_secs(), report(&p, change, p.unfinished(), to.is_ok(), None));
        let t = try_out(&home, &p, &files(&home, &p.id), &stop).unwrap();
        for (i, b) in t.pictures.iter().enumerate() {
            fs::write(home.join(format!("screen-{i}.png")), b).unwrap();
        }
    }
}

/// With a real kit: DISCOVERY_TRY_OUT=a home folder that has it,
/// DISCOVERY_TRY_KIND=cosmic or native. The starter is built, used, and changed.
#[test]
#[ignore = "needs a kit"]
fn a_real_kit_tries_its_starter() {
    let home = PathBuf::from(std::env::var_os("DISCOVERY_TRY_OUT").expect("set DISCOVERY_TRY_OUT"));
    let kind = if std::env::var("DISCOVERY_TRY_KIND").as_deref() == Ok("native") { Kind::Native } else { Kind::Cosmic };
    assert!(native::ready(&home, kind), "the kit isn't ready");
    let stop = AtomicBool::new(false);
    let mut p = Project { id: "app-starter".into(), name: "Milk & \"Co\"".into(), kind, asks: vec!["x".into()], ..Default::default() };
    let mut f = native::begin(&home, &p).unwrap();
    let steps = std::env::var("DISCOVERY_TRY_STEPS").unwrap_or_else(|_| "test: opens\nsee Milk\n".into());
    f.insert("tests-01.txt".into(), steps.replace('|', "\n"));
    for go in 0..2 {
        let t = std::time::Instant::now();
        let r = try_out(&home, &p, &f, &stop).unwrap();
        eprintln!("[{:?}] {r:?}", t.elapsed());
        for (i, b) in r.pictures.iter().enumerate() {
            fs::write(home.join(format!("starter-{go}-{i}.png")), b).unwrap();
        }
        let n = if kind == Kind::Native { "src/forge/app/MainActivity.java" } else { "src/app.rs" };
        let x = f[n].clone() + "\n// again\n";
        f.insert(n.into(), x);
    }
    keep(&home, &mut p, Some(&f)).unwrap();
    let t = std::time::Instant::now();
    eprintln!("{:?} in {:?}", hand_over(&home, &mut p), t.elapsed());
}

/// With the Android kit and an app's code in "App code": one line of it
/// changed, its own tests run, and files for the phone made.
/// DISCOVERY_TRY_OUT=home, DISCOVERY_TRY_OWN=name, DISCOVERY_TRY_EDIT="file|find|put"
#[test]
#[ignore = "needs the Android kit and an app's code"]
fn a_real_app_is_changed() {
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("set {k}"));
    let (home, edit) = (PathBuf::from(var("DISCOVERY_TRY_OUT")), var("DISCOVERY_TRY_EDIT"));
    let e: Vec<&str> = edit.split('|').collect();
    let stop = AtomicBool::new(false);
    let mut p = own::begin(&home, &var("DISCOVERY_TRY_OWN")).unwrap();
    // DISCOVERY_TRY_KEY="file.p12|password": then an update over the app comes out.
    if let Ok(k) = std::env::var("DISCOVERY_TRY_KEY") {
        let (file, word) = k.split_once('|').unwrap();
        let app = crate::localai_code::phone_apps(&home).into_iter().find(|a| a.name == p.from).unwrap();
        assert!(crate::localai_code::give_key(&home, &app, Path::new(file), "wrong").is_err());
        crate::localai_code::give_key(&home, &app, Path::new(file), word).unwrap();
    }
    let mut emit = |_: Event| {};
    let mut w = Work { home: &home, model: Model::default(), stop: &stop, emit: &mut emit, seen: Vec::new(), bent: Vec::new(), said: String::new() };
    let t = std::time::Instant::now();
    w.before_own(&mut p, &Files::new()).unwrap();
    eprintln!("[{:?}] web {} opens {} failing {:?}\n{}", t.elapsed(), p.web, p.opens, p.failing, p.summary);
    let c = own::Code::open(&home, &p).unwrap();
    let w = Written { edits: vec![(e[0].into(), vec![(e[1].into(), e[2].into())])], ..Default::default() };
    let (f, wrong) = put_in(Kind::Own, &Files::new(), &w, "test/forge-01.test.js", &|n| c.text(&Files::new(), n));
    assert!(wrong.is_empty(), "{wrong:?}");
    eprintln!("{:?} [{:?}]", try_out(&home, &p, &f, &stop).unwrap(), t.elapsed());
    keep(&home, &mut p, Some(&f)).unwrap();
    let made = hand_over(&home, &mut p);
    eprintln!("{made:?} [{:?}]\n{}", t.elapsed(), own::words(&p));
    if std::env::var_os("DISCOVERY_TRY_KEY").is_some() {
        let app = crate::localai_code::phone_apps(&home).into_iter().find(|a| a.name == p.from).unwrap();
        assert_eq!(crate::localai_code::signed_with(&fs::read(made.as_ref().unwrap()).unwrap()), app.cert);
    }
    // And back again.
    keep(&home, &mut p, Some(&Files::new())).unwrap();
    hand_over(&home, &mut p).unwrap();
    eprintln!("changed after going back: {:?}", crate::localai_code::changed(&home, &p.from));
}

#[test]
fn a_last_look_that_finds_nothing_adds_nothing() {
    let p = |t: &str, d: &[&str]| Piece { title: t.into(), does: d.iter().map(|x| x.to_string()).collect(), ..Default::default() };
    for t in ["No broken pieces found", "Nothing missing", "None", "All pieces work", "Everything is in place", "No changes needed"] {
        assert!(nothing_wrong(&p(t, &["x"])), "{t}");
    }
    assert!(nothing_wrong(&p("Change in history", &["It calls editBook. This works.", "Both work."])));
    for t in ["No book twice in the list", "Nothing is lost when two books share a title", "All books on one page", "Show days late"] {
        assert!(!nothing_wrong(&p(t, &["The list shows each book once."])), "{t}");
    }
}

/// A real answer: "### EDITS", and then files of three lines. They took the
/// place of the whole files.
#[test]
fn a_few_lines_called_a_file_are_a_change() {
    let data = "const carData = load('carData', {\n  cars: [{ id: 1 }],\n  logs: [],\n});\n\nfunction addLog(l) {\n  carData.logs.push(l);\n  save('carData', carData);\n}\n\nfunction getCar(i) {\n  return carData.cars.find(c => c.id === i);\n}\n";
    let home = "addScreen({\n  id: 'home',\n  name: 'Home',\n  draw(el) {\n    el.append(list(carData.cars, car => ({ title: car.name, right: button('Add', () => addLog(car)) })));\n  },\n});\n";
    let f: Files = [("car-data.js".to_string(), data.to_string()), ("home-screen.js".to_string(), home.to_string())].into_iter().collect();
    let w = read_answer("### EDITS\n\n### FILE: car-data.js\n```js\nconst carData = load('carData', {\n  cars: [],\n  logs: [],\n});\n```\n\n### FILE: home-screen.js\n```js\n    el.append(list(carData.cars, car => ({ title: car.name })));\n```\n", true);
    let (now, wrong) = put_in(Kind::Desktop, &f, &w, "tests-01.js", &|_| None);
    assert_eq!(now["car-data.js"], data.replace("[{ id: 1 }]", "[]"), "the part that changed is changed");
    assert!(now["home-screen.js"] == home && wrong.len() == 1 && wrong[0].contains("home-screen.js"), "{wrong:?}");
    // Made shorter on purpose, it is the whole file all the same.
    assert!(!only_a_part(home, "addScreen({ id: 'home', name: 'Home', draw: el => el.append('x') });\n"));
    assert!(!only_a_part(data, "const cars = () => load('cars', []);\nconst carData = { cars: [] };\nfunction addLog(l) {}\nfunction getCar(i) {}\n"));
}

#[test]
fn an_apps_style_leaves_the_ready_parts_alone() {
    let css = ":root {\n  --accent: #e0d4fc;\n}\nbody { background: #111; }\nbutton.main { background: red; }\ninput:focus, select:focus { outline: 2px solid; }\n/* seats */\n.seat { width: 2rem; }\n.seat button { padding: 0; }\n.list-item { padding: 8px; }\n@media (max-width: 400px) { .seat { width: 1rem; } }\n";
    let now = without_kit_rules(css);
    for gone in [":root", "body", "button.main", "input"] {
        assert!(!now.contains(gone), "{now}");
    }
    for stays in [".seat { width: 2rem; }", ".seat button", ".list-item", "@media"] {
        assert!(now.contains(stays), "{now}");
    }
    assert!(without_kit_rules("body{margin:0}").starts_with("/*") && without_kit_rules("") .starts_with("/*"));
    assert!(wants_a_look(&["make the background green".into()]) && !wants_a_look(&["A packing list for trips".into()]));
}

#[test]
fn what_came_from_the_example_is_noticed() {
    let guide = |n: &str| std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../data/forge/web/topics/{n}.md"))).unwrap();
    let example = format!("\nA WORKING EXAMPLE\n\n## Settings\n{}\n## Find\n{}", guide("settings"), guide("search"));
    let f = |t: &str| -> Files { [("a.js".to_string(), t.to_string())].into_iter().collect() };
    let copied = f("settingsList(choice('Weights in', [], 1), stepper('Glasses of water a day', 8), toggle('Show tips', true))");
    let asks = ["A packing list for trips, with things I always take.".to_string()];
    assert_eq!(from_example(&example, &copied, &asks), ["Glasses of water a day", "Show tips", "Weights in"]);
    // One alone may be chance, and an app about the same may well say the same.
    assert!(from_example(&example, &f("toggle('Show tips', true)"), &asks).is_empty());
    assert!(from_example(&example, &copied, &["Keep track of the water I drink".into()]).is_empty());
    assert!(from_example(&example, &f("h('option', null, 'By title'), h('option', null, 'By writer'), 'Longest first'"), &["My books, sorted".into()]).is_empty());
}

#[test]
fn a_value_named_like_its_function_gets_its_own_name() {
    let js = "function late(d) {\n  const today = today();\n  return daysBetween(d, today) > 0 ? `since ${today}` : x.today;\n}\nconst add = () => put({ today: today, day: today(), at: 'today' });\n";
    let now = told_apart(js);
    assert!(now.contains("const todayNow = today();") && now.contains("daysBetween(d, todayNow) > 0 ? `since ${todayNow}` : x.today;"), "{now}");
    assert!(now.contains("{ today: todayNow, day: today(), at: 'today' }"), "{now}");
    for same in ["const now = today();\nsee(now);", "const l = load('l', []), today2 = today();", "const id = id(); put({ name, id });"] {
        assert_eq!(told_apart(same), same);
    }
    // In use: the files of an answer are put in so.
    let w = read_answer("### FILE: a.js\n```js\nconst today = today();\nshow(today);\n```\n", true);
    assert_eq!(put_in(Kind::Desktop, &Files::new(), &w, "tests-01.js", &|_| None).0["a.js"].trim(), "const todayNow = today();\nshow(todayNow);");
}

#[test]
fn a_thought_that_turns_round_is_enough() {
    let calm = "First the list, then the form. The test awaits a press, and waiting is fine. Actually, both fit in one piece.";
    assert_eq!(turns(calm), 0);
    let round = "Hmm, three pieces. Wait, two. Let me reconsider. Alternatively, three. ".repeat(3);
    assert!(turns(&round) >= MOST_TURNS[0] && turns(&round) < MOST_TURNS[1]);
}

#[test]
fn style_nobody_asked_for_is_not_planned() {
    let piece = |files: &[&str]| Piece { files: files.iter().map(|f| f.to_string()).collect(), ..Default::default() };
    let mut p = vec![piece(&["travel.js", "travel.css"]), piece(&["defaults.js"]), piece(&["travel.css"])];
    without_styling(&mut p);
    assert_eq!(p.iter().map(|p| p.files.clone()).collect::<Vec<_>>(), [["travel.js"], ["defaults.js"]]);
    let said = r#"{"pieces":[{"title":"List","does":["Shows what to pack.","File: travel.js"],"files":["travel.js"]}]}"#;
    assert_eq!(read_plan(said, 3, Kind::Desktop).unwrap().1[0].does, ["Shows what to pack."]);
    let mut p = vec![Piece { title: "Add Form and Style".into(), does: vec!["Applies the dark blue theme and styles.".into(), "Lets them choose a theme.".into(), "Saves a record.".into()], ..piece(&["add.js", "style.css"]) }];
    without_styling(&mut p);
    assert_eq!((p[0].title.as_str(), p[0].does.join(" ")), ("Add Form", "Lets them choose a theme. Saves a record.".to_string()));
    let mut p = vec![piece(&["a.css"])];
    without_styling(&mut p);
    assert_eq!(p[0].files, ["a.css"]);
}

#[test]
fn what_the_kit_has_is_not_written_again() {
    let js = "const all = () => load('packing', []);\nconst today = () => new Date().toISOString().split('T')[0];\nconst addDays = (d, n) => {\n  const date = new Date(d);\n  return date.toISOString().split('T')[0];\n};\nconst id = () => Math.random().toString(36).substr(2, 9);\nfunction load(key, fallback) {\n  try {\n    return JSON.parse(localStorage.getItem(key)) || fallback;\n  } catch (e) { return fallback; }\n}\nconst save = () => store(all());\nconst list = () => load('books', []);\naddScreen({ id: 'a' });\n";
    assert_eq!(without_kit_parts(js), "const all = () => load('packing', []);\nconst save = () => store(all());\nconst list = () => load('books', []);\naddScreen({ id: 'a' });\n");
    let own = "const all = () => load('a', []);\nconst loaded = 1;\nconst today = today();\n";
    assert_eq!(without_kit_parts(own), own);
    assert_eq!(without_kit_parts("const items = () => all();\nconst all = () => all();\n"), "const items = () => all();\n");
    // An app that has kept its things its own way all along goes on so.
    let w = |t: &str| Written { whole: vec![("a.js".into(), t.into())], ..Default::default() };
    let put = |f: &Files| put_in(Kind::Desktop, f, &w(js), "tests-01.js", &|_| None).0["a.js"].clone();
    assert!(!put(&Files::new()).contains("JSON.parse"));
    assert!(put(&Files::from([("a.js".into(), js.replace("books", "book"))])).contains("JSON.parse"));
}

#[test]
fn a_bracket_too_many_is_taken_out() {
    let bad = "addScreen({\n  draw(el) {\n    if (!l.length) return el.append(button('Add', () => form('Add', [{ name: 'a' }], {}, v => { put(v); }, { remove() { /* no } undo */ } }) }, 'main'));\n    el.append(`${l.map(x => `{${x}`)}) items`, /[)}]/.test(a / b) ? ')' : \"}\");\n  },\n  actions: () => iconButton('add', 'Add', () => form('Add', [], {}, v => { put(v); }) }, 'main')\n});\n";
    let good = bad.replace("}) }, 'main')", "}) , 'main')");
    assert_ne!(good, bad);
    assert_eq!(closed_right(bad).as_deref(), Some(good.as_str()));
    assert_eq!(closed_right("f(a, [1, 2);\n").as_deref(), Some("f(a, [1, 2]);\n"));
    assert!(closed_right(&good).is_none() && closed_right("function a() {\n").is_none());
}

#[test]
fn only_the_tests_that_change_are_written_again() {
    let was = "const add = async t => { await t.tap('Add'); };\ntest('a', async t => {\n  await add(t);\n});\ntest('b', async t => { await t.see('1'); });\ntest('c', async t => {});\n";
    assert_eq!(tests_joined(was, "test('b', async t => { await t.see('2'); });"), was.replace("'1'", "'2'"));
    // All of them, or quite others: as they come.
    for new in ["test('x', async t => {});\n", &was.replace("'a'", "'z'")] {
        assert_eq!(tests_joined(was, new), new);
    }
    let edits = "<<<<<<< SEARCH\ntest('b', async t => { await t.see('1'); });\n=======\ntest('b', async t => { await t.see('2'); });\n>>>>>>> REPLACE\n\n<<<<<<< SEARCH\n  await add(t);\n=======\n  await add(t); await add(t);\n>>>>>>> REPLACE\n";
    assert_eq!(tests_joined(was, edits), was.replace("'1'", "'2'").replace("  await add(t);", "  await add(t); await add(t);"));
    let both = tests_joined(was, "const one = 1;\ntest('c', async t => { one; });\ntest('d', async t => {});");
    assert!(both.starts_with("const add = ") && both.contains("\nconst one = 1;\ntest('a'") && both.ends_with("one; });\ntest('d', async t => {});\n"), "{both}");
}

#[test]
fn a_change_with_a_stray_end_of_code_loses_nothing() {
    let said = |open: &str| format!("### EDIT: a.js\n{open}<<<<<<< SEARCH\none\n```\n=======\ntwo\n```\n\n### FILE: b.js\n```js\nconst b = 1;\n```\n\n### TESTS\n```js\ntest('b', async t => {{}});\n```\n");
    for open in ["", "```js\n"] {
        let w = read_answer(&said(open), true);
        assert!(w.edits == [("a.js".to_string(), vec![("one\n".to_string(), "two\n".to_string())])] && w.whole.len() == 1 && w.tests.is_some(), "{w:?}");
    }
}

#[test]
fn a_function_in_two_files_is_there_once() {
    let f = |t: &[(&str, &str)]| t.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect::<Files>();
    let was = f(&[("data.js", "const all = () => load('a', []);\nfunction put(x) {\n  save('a', x);\n}\n")]);
    let mut now = was.clone();
    now.insert("a-screen.js".into(), "const all = () => load('a', []);\nfunction put(x) {\n  save('a', x);\n}\nconst one = 1;\n".into());
    said_once(&was, &mut now);
    assert_eq!(now["a-screen.js"], "const one = 1;\n");
    assert_eq!(now["data.js"], was["data.js"]);
    // Two that differ are for the model to settle, who is told where they are.
    now.insert("a-screen.js".into(), "const all = () => load('b', []);\n".into());
    let had = now.clone();
    said_once(&was, &mut now);
    assert_eq!(now, had);
    assert_eq!(in_two_files("SyntaxError: redeclaration of const all", &now).as_deref(), Some("a-screen.js and data.js"));
}

#[test]
fn a_screens_own_function_takes_the_old_ones_place() {
    let file = "const a = 1;\naddScreen({\n  id: 'b',\n  draw(el) {\n    el.append(list([{ draw: 1 }]));\n  },\n  actions: () => []\n});\n";
    let new = "  draw(el, data) {\n    if (!a) {\n      return;\n    }\n    el.append(button('Add', go));\n  },\n";
    assert_eq!(swap_member(file, new).unwrap(), "const a = 1;\naddScreen({\n  id: 'b',\n  draw(el, data) {\n    if (!a) {\n      return;\n    }\n    el.append(button('Add', go));\n  },\n  actions: () => []\n});\n");
    assert_eq!(swap_member(file, "  actions: () => button('Add', go),\n").unwrap(), file.replace("() => []", "() => button('Add', go)"));
    // Two of that name, one that isn't there, more than one, a beginning only.
    assert_eq!(swap_member(&format!("{file}{file}"), new), None);
    assert_eq!(swap_member(file, "  close() {\n  },\n"), None);
    assert_eq!(swap_member(file, "  draw(el) {\n  },\n  actions: () => []\n"), None);
    assert_eq!(swap_member(file, "  draw(el) {\n    one();\n"), None);
}

#[test]
fn a_new_screen_that_no_test_opens_is_noticed() {
    let f = |t: &[(&str, &str)]| t.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect::<Files>();
    let base = f(&[("a.js", "addScreen({ id: 'a', name: 'List', icon: 'list', draw: () => [] });\n")]);
    let mut now = base.clone();
    now.insert("b.js".into(), "addScreen({\n  id: 'b',\n  name: 'Always',\n  draw() {}\n});\n".into());
    now.insert("tests-02.js".into(), "test('x', async t => {\n  await t.tap('Add');\n});\n".into());
    assert!(unopened(&base, &now, "tests-02.js").unwrap().contains("opens its screen \u{201c}Always\u{201d}: each starts on \u{201c}List\u{201d}"));
    assert_eq!(unopened(&base, &base, "tests-02.js"), None);
    now.insert("tests-02.js".into(), "test('x', async t => {\n  await t.tap('Always');\n});\n".into());
    assert_eq!(unopened(&base, &now, "tests-02.js"), None);
}

#[test]
#[ignore = "needs a browser"]
fn a_form_without_its_first_values_saves() {
    let (p, mut f) = plants();
    f.clear();
    f.insert("a.js".into(), "addScreen({ id: 'a', name: 'List', icon: 'list', title: 'List', draw: () => list(load('l', []).map(x => ({ title: x.name }))), actions: () => button('Add', () => form('New', [{ name: 'name', label: 'Name' }], v => { save('l', [...load('l', []), v]); redraw(); })) });\n".into());
    f.insert("tests-01.js".into(), "test('it goes', async t => {\n  await t.tap('Add');\n  await t.fill('Name', 'Hat');\n  await t.tap('Save');\n  await t.see('Hat');\n});\n".into());
    let t = try_page(&std::env::temp_dir().join("forge-form"), &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.passed == 1 && t.fine(), "{t:?}");
    // One in draw() is the screen, not a window in front of all of it.
    f.insert("a.js".into(), "addScreen({ id: 'b', name: 'New', icon: 'add', title: 'Add one', draw() { form('New one', [{ name: 'name', label: 'Name', required: true }], v => { save('l', [...load('l', []), v]); redraw(); }); } });\naddScreen({ id: 'a', name: 'List', icon: 'list', title: 'List', draw: () => list(load('l', []).map(x => ({ title: x.name }))) });\n".into());
    f.insert("tests-01.js".into(), "test('it goes', async t => {\n  t.check(!document.querySelector('dialog') && !document.querySelector('#screen h2'), 'a window');\n  await t.fill('Name', 'Hat');\n  await t.tap('Save');\n  await t.see('Saved');\n  t.same(document.querySelector('#screen input').value, '');\n  await t.tap('List');\n  await t.see('Hat');\n});\n".into());
    let t = try_page(&std::env::temp_dir().join("forge-form"), &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.passed == 1 && t.fine(), "{t:?}");
    // Opened by a button of another screen it leads back there, by the menu it stays.
    f.insert("a.js".into(), "addScreen({ id: 'a', name: 'List', icon: 'list', title: 'Hats', draw: () => list(load('l', []).map(x => ({ title: x.name }))), actions: () => button('Add', () => go('b')) });\naddScreen({ id: 'b', name: 'New', icon: 'add', title: 'Add one', draw() { form('New one', [{ name: 'name', label: 'Name', required: true }], v => { save('l', [...load('l', []), v]); redraw(); }); } });\n".into());
    f.insert("tests-01.js".into(), "test('it goes', async t => {\n  await t.tap('Add');\n  await t.fill('Name', 'Hat');\n  await t.tap('Save');\n  await t.see('Hats');\n  await t.see('Hat');\n  await t.tap('Add');\n  await t.tap('Cancel');\n  await t.see('Hats');\n  await t.tap('New');\n  await t.fill('Name', 'Cap');\n  await t.tap('Save');\n  await t.see('Add one');\n});\n".into());
    let t = try_page(&std::env::temp_dir().join("forge-form"), &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.passed == 1 && t.fine(), "{t:?}");
}

#[test]
#[ignore = "needs a browser"]
fn a_list_saved_over_everything_is_named() {
    let (p, mut f) = plants();
    f.clear();
    f.insert("a.js".into(), "const all = () => load('car', { cars: [{ id: 'a', name: 'Van' }], logs: [] });\naddScreen({ id: 'a', name: 'List', icon: 'list', title: 'List', draw(el, data) { el.append(list(all().cars.map(c => ({ title: c.name, right: button('Drop', () => { save('car', all().cars.filter(x => x.id !== c.id)); redraw(); }) })))); } });\n".into());
    f.insert("tests-01.js".into(), "test('it goes', async t => {\n  await t.tap('Drop');\n  await t.gone('Van');\n});\n".into());
    let t = try_page(&std::env::temp_dir().join("forge-lost"), &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(format!("{t:?}").contains("what is kept there is an object with cars, logs") && format!("{t:?}").contains("It is done at a.js, line 2") && !format!("{t:?}").contains("@at[") && !format!("{t:?}").contains("opened from the menu"), "{t:?}");
    // Put right with nothing kept before, or kept before there was a second
    // list: that list is there all the same.
    f.insert("a.js".into(), f["a.js"].replace("save('car', all()", "save('car', { ...load('car', {}), cars: all()").replace("!== c.id));", "!== c.id) });").replace("draw(el, data) {", "draw(el, data) { el.append(`Logs ${all().logs.length}`);"));
    let t = try_page(&std::env::temp_dir().join("forge-lost"), &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.passed == 1 && t.broken.is_empty(), "{t:?}");
}

#[test]
#[ignore = "needs a browser"]
fn a_name_where_an_id_belongs_is_named() {
    let (p, mut f) = plants();
    f.clear();
    let js = |options: &str| format!("const all = () => load('car', {{ cars: [{{ id: 'c1', name: 'Van' }}, {{ id: 'c2', name: 'Bus' }}], logs: [] }});\naddScreen({{ id: 'a', name: 'List', icon: 'list', title: 'List', draw: () => list(all().cars.map(c => ({{ title: c.name, value: all().logs.filter(l => l.carId === c.id).length + ' logs' }}))), actions: () => button('Add', () => add()) }});\nfunction add() {{\n  form('New', [{{ name: 'carId', label: 'Car', type: 'select', options: all().cars.map(c => {options}) }}], v => {{ save('car', {{ ...all(), logs: [...all().logs, v] }}); redraw(); }});\n}}\n");
    f.insert("a.js".into(), js("c.name"));
    f.insert("tests-01.js".into(), "test('it goes', async t => {\n  await t.tap('Add');\n  await t.fill('Car', 'Bus');\n  await t.tap('Save');\n  await t.see('Bus / 1 logs');\n  await t.tap('Add > Cancel');\n  await t.gone('Cancel');\n});\n".into());
    let t = try_page(&std::env::temp_dir().join("forge-named"), &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(!t.broken.is_empty() && t.broken[0].contains("offers names (Van, Bus), and carId is an id") && part_named(&f, &t.broken[0]).unwrap().1 == "add", "{t:?}");
    // A box that is asked for and never used.
    f.insert("a.js".into(), js("[c.id, c.name]").replace("}], v => { save('car', { ...all(), logs: [...all().logs, v] })", "}, { name: 'day', label: 'Day', type: 'date' }], v => { save('car', { ...all(), logs: [...all().logs, { carId: v.carId }] })"));
    let t = try_page(&std::env::temp_dir().join("forge-named"), &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.broken.len() == 1 && t.broken[0].contains("asks for \u{201c}Day\u{201d}, and what is filled in there is never used: v.day is missing") && part_named(&f, &t.broken[0]).unwrap().1 == "add", "{t:?}");
    f.insert("a.js".into(), js("[c.id, c.name]"));
    let t = try_page(&std::env::temp_dir().join("forge-named"), &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.passed == 1 && t.fine(), "{t:?}");
}

#[test]
#[ignore = "needs a browser"]
fn a_page_about_one_thing_stays_out_of_the_menu() {
    let (p, mut f) = plants();
    f.clear();
    let js = |one: &str| format!("addScreen({{ id: 'a', name: 'List', icon: 'list', title: 'List', draw: () => list([{{ title: 'Hat', onclick: () => go('b', 'Hat') }}]) }});\naddScreen({{ id: 'b', name: 'Past', icon: 'clock', title: 'History', actions: () => iconButton('back', 'Back', () => go('a')), draw(el, hat) {{ el.append(h('p', null, {one})); }} }});\n");
    for (one, out) in [("'Of ' + hat", true), ("'Of ' + (hat || 'all')", false)] {
        f.insert("a.js".into(), js(one));
        f.insert("tests-01.js".into(), format!("test('it goes', async t => {{\n  t.same(!document.querySelector('#nav'), {out});\n  await t.tap('Hat');\n  await t.see('Of Hat');\n  t.same(document.querySelectorAll('[aria-label=Back]').length, 1);\n  await t.tap('Back');\n  await t.see('Hat');\n  await t.gone('Of Hat');\n}});\n"));
        let t = try_page(&std::env::temp_dir().join("forge-one"), &p, &f, &AtomicBool::new(false)).unwrap();
        assert!(t.passed == 1 && t.fine(), "{one}: {t:?}");
    }
}

#[test]
#[ignore = "needs a browser"]
fn a_button_behind_an_open_window_is_found() {
    let (p, mut f) = plants();
    f.clear();
    f.insert("a.js".into(), "addScreen({ id: 'a', name: 'List', icon: 'list', title: 'List', draw: () => list([{ title: 'Hat', onclick: () => form('Change', [{ name: 'name', label: 'Name' }], { name: 'Hat' }, v => save('hat', v.name)) }]), actions: () => button('Sync', () => toast('Done')) });\n".into());
    f.insert("tests-01.js".into(), "test('it goes', async t => {\n  await t.tap('Hat');\n  await t.tap('Sync');\n  await t.see('Done');\n});\n".into());
    let (home, stop) = (std::env::temp_dir().join("forge-behind"), AtomicBool::new(false));
    let t = try_page(&home, &p, &f, &stop).unwrap();
    assert!(t.failed.len() == 1 && t.failed[0].1.contains("is behind the window that stands open"), "{t:?}");
    let x = steps_righted(&f["tests-01.js"], &[t.failed[0].1.as_str()]).unwrap();
    f.insert("tests-01.js".into(), x);
    assert!(try_page(&home, &p, &f, &stop).unwrap().passed == 1);
}

#[test]
#[ignore = "needs a browser"]
fn a_button_on_another_screen_is_found() {
    let (p, mut f) = plants();
    f.clear();
    f.insert("a.js".into(), "addScreen({ id: 'a', name: 'List', icon: 'list', title: 'List', draw: () => list([{ title: 'Hat' }]), actions: () => button('Add', () => toast('New')) });\naddScreen({ id: 'b', name: 'Always', icon: 'heart', title: 'Always', draw: () => list([{ title: 'Keys' }]), actions: () => button('Sync', () => toast('Done')) });\n".into());
    f.insert("tests-01.js".into(), "test('it goes', async t => {\n  await t.see('Hat');\n  await t.tap('Sync');\n  await t.see('Done');\n});\ntest('not there', async t => {\n  await t.tap('Shoes');\n});\ntest('lacking', async t => {\n  await t.tap('Always');\n  await t.tap('Add');\n});\n".into());
    let (home, stop) = (std::env::temp_dir().join("forge-screen"), AtomicBool::new(false));
    let t = try_page(&home, &p, &f, &stop).unwrap();
    assert!(t.failed.len() == 3 && t.failed[2].1.contains("\u{201c}Always\u{201d}, which the test opened") && !likely_the_test(&t.failed[2].1) && t.failed[0].1.contains("is on the screen \u{201c}Always\u{201d}") && t.failed[1].1.contains("nothing called"), "{t:?}");
    let all: Vec<&str> = t.failed.iter().map(|x| x.1.as_str()).collect();
    f.insert("tests-01.js".into(), steps_righted(&f["tests-01.js"], &all).unwrap());
    let t = try_page(&home, &p, &f, &stop).unwrap();
    assert!(t.passed == 1 && t.failed.len() == 2, "{t:?}");
}

#[test]
fn what_a_function_does_not_take_is_noticed() {
    assert_eq!(listed("a, f(b, c), `x, ${g(1, 2)})`, ')', { d, e }) + (1, 2)").unwrap(), ["a", "f(b, c)", "`x, ${g(1, 2)})`", "')'", "{ d, e }"]);
    assert_eq!(listed(")").unwrap().len(), 0);
    assert_eq!(listed("a, b"), None);
    let f = |t: &str| -> Files { [("d.js".to_string(), "function put(kind, car) {\n  save('l', [kind, car]);\n}\nconst all = () => load('l', []);\nconst late = (d, n = 3) => d > n;\nconst any = (...x) => x;\n".to_string()), ("s.js".to_string(), t.to_string())].into_iter().collect() };
    let said = given_too_much(&f("addScreen({\n  id: 'a',\n  draw() {\n    put(v.kind, v.car, v.date);\n  }\n});\n"));
    assert_eq!(said.len(), 1);
    assert!(said[0].contains("put takes 2 things (kind, car) and is given 3 in s.js, by `put(v.kind, v.car, v.date)`: v.date is lost there") && part_named(&f(""), &said[0]).unwrap().1 == "put", "{said:?}");
    for fine in ["put(1, 2); all(); late(1); late(1, 2); any(1, 2, 3); x.put(1, 2, 3); input(1, 2, 3); list.map(put);", "// put(1, 2, 3)", "put(...a, 1, 2);", "put('a, b', f(1, 2, 3));"] {
        assert!(given_too_much(&f(fine)).is_empty(), "{fine}");
    }
    // The other way round: what no call gives.
    let g = |t: &str| -> Files { [("d.js".to_string(), format!("function due(log, date) {{\n  {t}\n}}\nfunction add(v) {{\n  return due({{ kind: v.kind, date: v.date }});\n}}\nadd(1);\n"))].into_iter().collect() };
    let said = given_too_much(&g("return addDays(date, 3);"));
    assert!(said.len() == 1 && said[0].contains("every call leaves out date, like `due({ kind: v.kind, date: v.date })`") && part_named(&g("return addDays(date, 3);"), &said[0]).unwrap().1 == "due", "{said:?}");
    for fine in ["return log;", "return date ? 1 : 2;", "return addDays(date || today(), 3);", "if (!date) return 0;\n  return addDays(date, 3);", "return date?.x;"] {
        assert!(given_too_much(&g(fine)).is_empty(), "{fine}");
    }
    let mut more = g("return addDays(date, 3);");
    more.insert("e.js".into(), "list.map(due);\n".into());
    assert!(given_too_much(&more).is_empty(), "handed on, it may be given both");
}

#[test]
fn a_mistake_behind_another_is_no_step_back() {
    let f = |a: &str| -> Files { [("a.js".to_string(), format!("function one() {{\n  {a}\n}}\nfunction two() {{\n  bad();\n}}\n"))].into_iter().collect() };
    let t = |l: &[&str]| Tried { broken: l.iter().map(|s| s.to_string()).collect(), ..Default::default() };
    let asked = ["- x is wrong (a.js, line 2: x)".to_string()];
    let (was, now) = (f("x"), f("y"));
    let first = t(&["x is wrong (a.js, line 2: x)"]);
    assert!(a_step_on(&was, &first, &now, &t(&["bad is not defined (a.js, line 5: bad();)"]), &asked));
    assert!(a_step_on(&was, &first, &now, &t(&["bad is not defined (a.js, line 5: bad();)", "y is odd (a.js, line 2: y)"]), &asked));
    assert!(!a_step_on(&was, &first, &now, &t(&["y is odd (a.js, line 2: y)", "y is even (a.js, line 2: y)"]), &asked));
    assert!(!a_step_on(&was, &first, &now, &first, &asked));
}

#[test]
fn overdue_the_wrong_way_round_is_turned() {
    for (bad, good) in [
        ("const tireOverdue = last && daysBetween(last.nextDue, today()) < 0;", "const tireOverdue = last && daysBetween(last.nextDue, today()) > 0;"),
        ("const late = daysBetween(today(), p.due) > 0;\n", "const late = daysBetween(today(), p.due) < 0;\n"),
        ("x.isLate = daysBetween(due, todayNow) <= 0;", "x.isLate = daysBetween(due, todayNow) >= 0;"),
    ] {
        assert_eq!(late_right(bad), good);
    }
    for fine in ["const overdue = daysBetween(p.due, today()) > 0;", "const late = daysBetween(today(), p.due) < 0;", "const latest = daysBetween(a, today()) < 0;", "const late = daysBetween(p.last, today()) > 7;", "const late = daysBetween(p.last, today()) < 0.5;", "const soon = daysBetween(p.due, today()) < 0;", "const notLate = !(daysBetween(p.due, today()) < 0);"] {
        assert_eq!(late_right(fine), fine);
    }
}

#[test]
fn newest_first_is_sorted() {
    assert_eq!(days_sorted("logs.sort((a, b) => b.date - a.date);\nx();"), "logs.sort((a, b) => (b.date > a.date ? 1 : b.date < a.date ? -1 : 0));\nx();");
    assert_eq!(days_sorted("[...l].sort((x, y) => x.nextDue - y.nextDue).map(f)"), "[...l].sort((x, y) => (x.nextDue > y.nextDue ? 1 : x.nextDue < y.nextDue ? -1 : 0)).map(f)");
    for fine in ["l.sort((a, b) => b.size - a.size)", "l.sort((a, b) => b.date - a.day)", "l.sort((a, b) => b.date.localeCompare(a.date))", "l.sort((a, b) => b.date - a.date || 1)", "l.sort((", "l.sort((a, b) => f(a.date) - f(b.date))"] {
        assert_eq!(days_sorted(fine), fine);
    }
}

#[test]
fn a_new_app_opens_on_its_home() {
    let mut p = Project { pieces: vec![Piece { files: vec!["z-data.js".into()], ..Default::default() }], ..Default::default() };
    let f: Files = [("form.js", "addScreen({ id: 'form' });"), ("home.js", "addScreen({\n  id: 'home' });"), ("z-data.js", "const a = 1;"), ("tests-01.js", "")].iter().map(|(n, t)| (n.to_string(), t.to_string())).collect();
    assert_eq!(in_order(&p, &f), ["z-data.js", "home.js", "form.js"]);
    p.order = vec!["form.js".into()];
    assert_eq!(in_order(&p, &f), ["form.js", "z-data.js", "home.js"], "what it was stays");
}

#[test]
fn only_the_part_that_is_wrong_is_asked_for() {
    let f: Files = [("car-data.js", "const all = () => load('car', {});\n\nfunction drop(id) {\n  save('car', []);\n}\n"), ("home.js", "addScreen({\n  id: 'home',\n  draw() {\n    all().cars.map(x);\n  }\n});\n")].iter().map(|(n, t)| (n.to_string(), t.to_string())).collect();
    let said = "TypeError: cars is undefined (save('car', \u{2026}) was given a list. It is done at car-data.js, line 4: save('car', []);) (home.js, line 4: all().cars.map(x);)";
    let (file, name, body) = part_named(&f, said).unwrap();
    assert_eq!((file.as_str(), name.as_str(), body.as_str()), ("car-data.js", "drop", "function drop(id) {\n  save('car', []);\n}"));
    assert_eq!(the_cause(said), "save('car', \u{2026}) was given a list.");
    assert_eq!(the_cause("Test \u{201c}a\u{201d}: The box is wrong. It is done at a.js, line 4: y (Before that it had pressed Add)"), "The box is wrong.");
    assert_eq!(the_cause("x is not defined (home.js, line 4: y)"), "x is not defined (home.js, line 4: y)");
    assert_eq!(part_named(&f, "x (home.js, line 4: y)").unwrap().1, "screen home");
    assert!(part_named(&f, "x (tests-01.js, line 4: y)").is_none() && part_named(&f, "nothing").is_none());
    let new = part_again(&f, &file, &name, &body, "```js\nconst all = () => 1;\n\nfunction drop(id) {\n  save('car', { ...all(), cars: [] });\n}\n```\n").unwrap();
    assert_eq!(new["car-data.js"], "const all = () => load('car', {});\n\nfunction drop(id) {\n  save('car', { ...all(), cars: [] });\n}\n");
    // A function it calls may change with it.
    let (_, name2, home) = part_named(&f, "x (home.js, line 4: y)").unwrap();
    let both = part_again(&f, "home.js", &name2, &home, "```js\nconst all = () => 1;\n```").unwrap();
    assert!(both["car-data.js"].starts_with("const all = () => 1;\n") && both["home.js"] == f["home.js"]);
    assert!(part_again(&f, &file, &name, &body, "NOT HERE").is_none() && part_again(&f, &file, &name, &body, &format!("```js\n{body}\n```")).is_none());
    assert!(most_written(&[msg("user", format!("x\n\n{ONE_PART} of a.js:\n```js\n{body}\n```\n"))]) < 1_700);
}

#[test]
fn a_picture_is_asked_only_what_nothing_measures() {
    // As the 9B said it of a screen without a fault.
    for no in ["The word 'Hat' is cut off at the end of the item name, making it incomplete and unreadable", "The 'Unchecked' label has no visual indicator (e.g., checkbox or icon) to show its state.", "The 'Check' button is plain text with no icon or visual cue to indicate it's an interactive action button."] {
        assert!(!only_seen(no), "{no}");
    }
    assert!(!only_seen("The 'Date' field shows '01 / 02 / 2027', which is an invalid date format.") && only_seen("The date of the last check is missing."));
    assert!(only_seen("The labels under the chart are cut off.") && only_seen("The price says \u{201c}NaN\u{201d}."));
}

#[test]
fn a_failure_finds_its_test() {
    let t = "test('one', async t => {\n  await t.see('a');\n});\ntest(\"two\", async t => {\n  await t.see('b');\n});\n";
    let (name, text) = test_of(t, "Test \u{201c}two\u{201d}: \u{201c}b\u{201d} should be on the screen").unwrap();
    assert_eq!((name.as_str(), text), ("two", "test(\"two\", async t => {\n  await t.see('b');\n});"));
    assert!(test_of(t, "Test \u{201c}three\u{201d}: no").is_none());
    let test = "test('two', async t => {\n  await t.see('Off');\n  await t.tap('Go');\n  await t.see('Off');\n});\n";
    let said = "Test \u{201c}two\u{201d}: \u{201c}Off\u{201d} should be on the screen and is not. The screen says: \u{201c}Lamp / On\u{201d} But \u{201c}Off\u{201d} was there just before \u{201c}Go\u{201d} was pressed, so the press worked and changed it. New on the screen: \u{201c}On\u{201d}, \u{201c}Stop\u{201d}. If that is what the button is for, the test looks for the old words, and should look for the new ones.";
    assert_eq!(new_since(said), ["On", "Stop"]);
    assert_eq!(looks_for(test, said, "On").unwrap(), test.replace("  await t.see('Off');\n});", "  await t.see('On');\n});"));
    assert!(likely_the_test("if that is what the button is for, the test looks for the old words, and should look for the new ones. (Before that\u{2026})") && !likely_the_test("\u{201c}b\u{201d} should be on the screen and is not."));
}

#[test]
fn steps_in_the_wrong_order_are_put_right_without_the_model() {
    let was = "test('it goes', async t => {\n  await t.tap('Add');\n  await t.fill('Item', 'Shoes');\n  await t.tap('Save');\n  await t.tap('Delete');\n  await t.gone('Shoes');\n});\ntest('it asks', async t => {\n  await t.tap('Add');\n  await t.tap('Save'); // closes\n  await t.see('Category');\n});\n";
    let gone = "Test \u{201c}it goes\u{201d}: \u{201c}Delete\u{201d} comes up only once the line \u{201c}Shoes\u{201d} is pressed: the test needs await t.tap(\u{201c}Shoes\u{201d}) before it, nothing else.";
    let shut = "Test \u{201c}it asks\u{201d}: \u{201c}Category\u{201d} should be on the screen and is not. The screen says: \u{201c}List\u{201d} It was in the window that closed when \u{201c}Save\u{201d} was pressed, so nothing was missing there.";
    let now = steps_righted(was, &[gone, shut]).unwrap();
    assert!(now.contains("  await t.tap('Save');\n  await t.tap('Shoes');\n  await t.tap('Delete');"), "{now}");
    assert!(now.contains("  await t.tap('Add');\n  await t.see('Category');\n  await t.tap('Save'); // closes\n});"), "{now}");
    // What isn't about the order is left to the model.
    assert_eq!(steps_righted(was, &["Test \u{201c}it goes\u{201d}: \u{201c}Shoes\u{201d} should be gone from the screen and is still there, in \u{201c}Shoes\u{201d}."]), None);
    assert_eq!(steps_righted(&was.replace("  await t.gone", "  await t.tap('Delete');\n  await t.gone"), &[gone]), None);
}

#[test]
fn putting_something_right_has_an_end() {
    let first = [msg("system", "x".repeat(9000)), msg("user", "Now make piece 1")];
    assert_eq!(most_written(&first), usize::MAX);
    let fix = [first[0].clone(), first[1].clone(), msg("assistant", "y".repeat(5000)), msg("user", format!("It breaks.\n{PUT_RIGHT} First one short line"))];
    assert!((10_000..10_100).contains(&most_written(&fix)), "{}", most_written(&fix));
}

#[test]
fn a_test_bent_to_fit_the_app_is_remembered() {
    let first = "await t.tap('Borrow again');\nt.same(daysBetween(b.borrowed, b.due), 14);\nawait t.see('Dune');";
    let last = "await t.tap('Borrow again');\nt.same(daysBetween(b.borrowed, b.due), 19);\nawait t.see('Dune'); await t.see('Emma');";
    assert_eq!(bent(first, last), ["`t.same(daysBetween(b.borrowed, b.due), 14)` became `t.same(daysBetween(b.borrowed, b.due), 19)`"]);
    assert!(bent(first, first).is_empty());
}

/// With DISCOVERY_PAGE_BROWSER. First: a page that is only opened from another
/// one isn't in the menu when its title shows it, and is told of when not.
#[test]
#[ignore = "needs a browser"]
fn small_things_go_as_a_person_means_them() {
    let home = std::env::temp_dir().join(format!("forge-menu-{}", std::process::id()));
    let p = Project { id: "app-menu".into(), name: "Songs".into(), ..Default::default() };
    let app = |title: &str, to: &str| {
        let mut f = Files::new();
        f.insert("a-screen.js".into(), "addScreen({ id: 'albums', name: 'Albums', icon: 'folder', draw: () => list(['Hits'], a => ({ title: a, onclick: () => go('album', { album: a }) })) });\naddScreen({ id: 'b', name: 'More', icon: 'music', draw: () => empty('x') });\n".replace("'album',", to));
        f.insert("b-screen.js".into(), format!("addScreen({{ id: 'album', name: 'Album', icon: 'music', {title} draw(el, d) {{ el.append(d.album + ' is open'); }} }});\n"));
        f.insert("tests-01.js".into(), "test('opens', async t => { await t.tap('Hits'); await t.see('Hits is open'); await t.tap('Back'); await t.see('Albums'); });\n".into());
        try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap()
    };
    let t = app("title: d => d.album,", "'album',");
    assert!(t.broken.is_empty() && t.failed.is_empty(), "{t:?}");
    // Seen by itself where it is opened by name, told where it isn't.
    let t = app("", "'album',");
    assert!(t.broken.is_empty() && t.failed.is_empty(), "{t:?}");
    let t = app("", "['album'][0],");
    assert!(t.broken.iter().any(|b| b.contains("needs under:")), "{t:?}");
    // A row goes by its words, whatever button is inside it.
    let mut f = Files::new();
    f.insert("a-screen.js".into(), "addScreen({ id: 'a', name: 'A', icon: 'music', draw: () => list(['Road Trip'], a => ({ title: a, detail: '0 songs', onclick: () => toast('Opened'), right: iconButton('edit', 'Edit ' + a, () => toast('Changing')) })) });\n".into());
    f.insert("tests-01.js".into(), "test('row', async t => { await t.tap('Road Trip'); await t.see('Opened'); });\ntest('edit', async t => { await t.tap('Edit Road Trip'); await t.see('Changing'); await t.tap('Edit Road Trip right now'); await t.see('Changing'); await t.see('Edit Road Trip'); await t.gone('Edit Road'); });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.passed == 2 && t.fine(), "{t:?}");
    // Choices as { value, label }, picked by their words or their place.
    f.insert("a-screen.js".into(), "addScreen({ id: 'a', name: 'A', icon: 'music', draw: () => button('Add', () => form('Add', [{ name: 's', label: 'Song', type: 'select', options: [{ value: 'x1', label: 'Moon' }, { value: 'x2', label: 'Sun' }] }], {}, v => toast('Got ' + v.s))) });\n".into());
    f.insert("tests-01.js".into(), "test('words', async t => { await t.tap('Add'); await t.fill('Song', 'Sun'); await t.tap('Save'); await t.see('Got x2'); });\ntest('place', async t => { await t.tap('Add'); await t.fill('Song', 1); await t.tap('Save'); await t.see('Got x2'); });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.passed == 2 && t.fine(), "{t:?}");
    // A line's switch written like a box of a form, and a test that ticks by name.
    f.insert("a-screen.js".into(), "addScreen({ id: 'a', name: 'A', icon: 'music', draw: () => list([{ title: 'Hat' }], i => ({ title: i.title, value: load('on', false) ? 'Always' : 'Once', onclick: () => toast('Opened'), onswitch: { name: 'Always take', on: load('on', false), onchange: on => { save('on', on); redraw(); } } })) });\n".into());
    f.insert("tests-01.js".into(), "test('ticked', async t => { await t.see('Once'); await t.check('Always take', true); await t.see('Always'); t.same(load('on'), true); });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.passed == 1 && t.fine(), "{t:?}");
    // A list that starts with a few things: a tick finds the one it's for.
    f.insert("a-screen.js".into(), "const all = () => load('things', [{ id: id(), name: 'Passport' }, { id: id(), name: 'Phone' }]);\naddScreen({ id: 'a', name: 'A', icon: 'music', draw: () => list(all(), i => ({ title: i.name, value: i.on ? 'In' : 'Out', onclick: () => { const l = all(); l.find(x => x.id === i.id).on = true; save('things', l); redraw(); } })) });\n".into());
    f.insert("tests-01.js".into(), "test('kept', async t => { await t.tap('Phone'); await t.see('In'); t.same(all().map(i => !!i.on), [false, true]); });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.passed == 1 && t.fine(), "{t:?}");
    // A button on a line is that button's alone, and what it changed is seen.
    f.insert("a-screen.js".into(), "addScreen({ id: 'a', name: 'A', icon: 'music', draw: () => list(['Hat'], i => ({ title: i, value: load('in', false) ? 'Packed' : 'Waiting', onclick: () => form('Change', [{ name: 'n', label: 'Name' }], {}, () => {}), right: button('Pack', () => save('in', true), 'quiet') })) });\n".into());
    f.insert("tests-01.js".into(), "test('packed', async t => { await t.tap('Pack'); await t.see('Packed'); await t.gone('Change'); });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.passed == 1 && t.fine(), "{t:?}");
    // What only comes up behind a line is told with the way to it.
    f.insert("a-screen.js".into(), "addScreen({ id: 'a', name: 'A', icon: 'music', draw: () => list(['Hat'], i => ({ title: i, right: button('Pack', () => {}), onclick: () => form('Change', [{ name: 'n', label: 'Name' }], {}, () => {}, { remove() { toast('Gone'); } }) })) });\n".into());
    f.insert("tests-01.js".into(), "test('a', async t => { await t.tap('Pack'); await t.tap('Delete'); });\ntest('b', async t => { await t.tap('Fold'); });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.failed[0].1.contains("once the line \u{201c}Hat\u{201d} is pressed") && !t.failed[0].1.contains("Mind:") && t.failed[1].1.contains("nothing called"), "{t:?}");
    // A form that closed had nothing missing.
    f.insert("a-screen.js".into(), "addScreen({ id: 'a', name: 'A', icon: 'music', draw: () => button('Add', () => form('New', [{ name: 'k', label: 'Category', type: 'select', options: ['Misc'], required: true }], {}, () => {})) });\n".into());
    f.insert("tests-01.js".into(), "test('a', async t => { await t.tap('Add'); await t.tap('Save'); await t.see('Category'); });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.failed[0].1.contains("nothing was missing there"), "{t:?}");
    // Delete with nothing behind it isn't shown.
    f.insert("a-screen.js".into(), "addScreen({ id: 'a', name: 'A', icon: 'music', draw: () => [button('Add', () => form('Add', [{ name: 'n', label: 'Name' }], {}, () => {}, { remove() { /* none yet */ } })), button('Change', () => form('Change', [{ name: 'n', label: 'Name' }], {}, () => {}, { remove: () => toast('Gone') }))] });\n".into());
    f.insert("tests-01.js".into(), "test('a', async t => { await t.tap('Add'); await t.see('Cancel'); await t.gone('Delete'); await t.tap('Cancel'); await t.tap('Change'); await t.tap('Delete'); await t.see('Gone'); });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.passed == 1 && t.fine(), "{t:?}");
    // Several of a kind in one form: a new line comes by itself, empty ones aren't kept.
    f.insert("a-screen.js".into(), "const add = r => form('Recipe', [{ name: 'name', label: 'Name', required: true }, { name: 'parts', label: 'Ingredients', type: 'rows', required: true, fields: [{ name: 'what', label: 'Ingredient', required: true }, { name: 'amount', label: 'Amount', type: 'number', min: 0 }, { name: 'unit', label: 'Unit', options: ['g', 'ml'] }] }], r, v => { save('r', v); redraw(); });\naddScreen({ id: 'a', name: 'A', icon: 'food', draw: () => [button('Add', () => add()), button('Change', () => add(load('r'))), h('p', null, JSON.stringify(load('r', {}).parts || []))] });\n".into());
    f.insert("tests-01.js".into(), "test('lines', async t => { await t.tap('Add'); await t.fill('Name', 'Pancakes'); await t.tap('Save'); await t.see('Ingredients: add at least one.'); await t.fill('Ingredient 1', 'Flour'); await t.fill('Amount 1', 200); await t.fill('Ingredient 2', 'Milk'); await t.fill('Unit 2', 'ml'); await t.tap('Save'); t.same(load('r').parts, [{ what: 'Flour', amount: 200, unit: 'g' }, { what: 'Milk', amount: null, unit: 'ml' }]); await t.tap('Change'); await t.fill('Amount 2', -1); await t.tap('Save'); await t.see('Amount must be at least 0.'); await t.fill('Amount 2', 300); await t.tap('Remove line 1'); await t.fill('Amount 2', 5); await t.tap('Save'); await t.see('Ingredient is missing.'); await t.fill('Ingredient 2', 'Egg'); await t.tap('Save'); t.same(load('r').parts, [{ what: 'Milk', amount: 300, unit: 'ml' }, { what: 'Egg', amount: 5, unit: 'g' }]); });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.passed == 1 && t.fine() && t.looks.is_empty(), "{t:?}");
    if let Some(d) = std::env::var_os("DISCOVERY_TRY_PICTURES") {
        let (html, _) = page_of(&home, &p, &f, true);
        let html = html.replace("</body>", "<script>add({ name: 'Pancakes', parts: [{ what: 'Flour', amount: 200 }, { what: 'Milk', amount: 300, unit: 'ml' }] });</script></body>");
        for (n, size) in [("wide", page::Size::Screen), ("phone", page::Size::Phone)] {
            fs::write(Path::new(&d).join(format!("rows-{n}.png")), page::look(&html, size).unwrap().picture).unwrap();
        }
    }
    f.insert("a-screen.js".into(), "addScreen({ id: 'a', name: 'A', icon: 'food', draw: () => button('Add', () => 0) });\n".into());
    f.insert("tests-01.js".into(), "test('weeks', async t => { const w = ['2026-12-28', '2026-12-29', '2026-12-30', '2026-12-31', '2027-01-01', '2027-01-02', '2027-01-03']; for (const d of w) t.same(weekOf(d), w); t.check(weekOf().includes(today())); });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.passed == 1 && t.fine(), "{t:?}");
    // The screen was forgotten after a change in a window: it still shows what is.
    f.insert("a-screen.js".into(), "addScreen({ id: 'a', name: 'A', icon: 'food', draw: () => [button('Add', () => form('Add', [{ name: 'n', label: 'Name' }], load('l', [])[0] || {}, v => { save('l', [v]); }, { remove() { const was = load('l', []); save('l', []); toast('Deleted', () => save('l', was)); back(); } })), button('Empty', () => sure('Empty it?', () => save('l', []))), ...load('l', []).map(x => h('p', null, 'It is ' + x.n))] });\n".into());
    f.insert("tests-01.js".into(), "test('drawn', async t => { await t.tap('Add'); await t.fill('Name', 'Oak'); await t.tap('Save'); await t.see('It is Oak'); await t.tap('Add'); await t.tap('Delete'); await t.gone('It is Oak'); await t.tap('Undo'); await t.see('It is Oak'); await t.tap('Empty'); await t.tap('Yes'); await t.gone('It is Oak'); });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.passed == 1 && t.fine(), "{t:?}");
    // Nothing appended is nothing on the screen.
    f.insert("a-screen.js".into(), "addScreen({ id: 'a', name: 'A', icon: 'music', draw(el) { el.append(null, 'One'); el.append(undefined, [card('Two'), false]); } });\n".into());
    f.insert("tests-01.js".into(), "test('nothing', async t => { await t.see('One'); await t.see('Two'); for (const w of ['null', 'undefined', 'false', 'object']) await t.gone(w); });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.passed == 1 && t.fine(), "{t:?}");
    // A picture that isn't there is told, one by another name is found.
    f.insert("a-screen.js".into(), "addScreen({ id: 'a', name: 'A', icon: 'music', draw: () => buttons(iconButton('shuffle', 'Shuffle', () => {}), iconButton('loop', 'Repeat', () => {}), iconButton('unicorn', 'Magic', () => {})) });\n".into());
    f.insert("tests-01.js".into(), "test('there', async t => { await t.tap('Shuffle'); });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.looks.len() == 1 && t.looks[0].contains("no picture called \u{201c}unicorn\u{201d}"), "{t:?}");
    // A screen that takes a moment to draw itself.
    f.insert("a-screen.js".into(), "addScreen({ id: 'a', name: 'A', icon: 'music', async draw() { await new Promise(r => setTimeout(r, 300)); return button('Late', () => toast('Pressed')); } });\n".into());
    f.insert("tests-01.js".into(), "test('late', async t => { go('a'); await t.tap('Late'); await t.see('Pressed'); });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.passed == 1 && t.fine(), "{t:?}");
    // A made-up song plays and a made-up picture shows.
    f.insert("tests-01.js".into(), "test('song', async t => { const s = await keepFile(new File(['x'], 'One.mp3', { type: 'audio/mpeg' })); const a = new Audio(await fileUrl(s.id)); let began = false; a.addEventListener('play', () => { began = true; }); await a.play(); a.currentTime = 42; await t.wait(300); t.check(began && a.currentTime >= 42 && a.duration > 100, 'at ' + a.currentTime + ' of ' + a.duration); a.pause(); });\ntest('picture', async t => { const p = await keepFile(new File(['x'], 'One.png', { type: 'image/png' })); const i = new Image(); i.src = await fileUrl(p.id); await i.decode(); t.same(i.naturalWidth, 4, 'wide'); });\ntest('words', async t => { t.same(await new File(['hello'], 'a.txt').text(), 'hello', 'words'); });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.passed == 3 && t.fine(), "{t:?}");
    // Looked for on the wrong screen.
    f.insert("b-screen.js".into(), "addScreen({ id: 'b', name: 'Lists', icon: 'music', draw: () => button('New list', () => {}) });\n".into());
    f.insert("tests-01.js".into(), "test('new', async t => { await t.tap('New list'); });\ntest('there', async t => { await t.tap('Lists'); await t.tap('New list'); });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.passed == 1 && t.failed[0].1.contains("is on the screen \u{201c}Lists\u{201d}: the test needs"), "{t:?}");
    // And `await` where it can't be is named, not the bracket after it.
    let mut f = Files::new();
    f.insert("a-screen.js".into(), "function n() {\n  const l = (await keptFiles()).filter(x => x);\n}\naddScreen({ id: 'a', name: 'A', icon: 'music', draw: () => empty('x') });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.broken.iter().any(|b| b.contains("isn't async")), "{t:?}");
}

/// With the guides unpacked in DISCOVERY_TRY_OUT: an app that goes by one
/// has its look and ready pieces, and stays whole when the guide is removed.
#[test]
#[ignore = "needs the guides"]
fn an_app_goes_by_the_guide() {
    let home = PathBuf::from(std::env::var_os("DISCOVERY_TRY_OUT").expect("set DISCOVERY_TRY_OUT"));
    let stop = AtomicBool::new(false);
    let piece = |t: &str| Piece { n: 1, title: t.into(), does: vec!["Take a photo of a receipt and keep it in a gallery".into()], ..Default::default() };
    let mut p = Project { id: "app-guided".into(), name: "Receipts".into(), asks: vec!["keep photos of receipts".into()], pieces: vec![piece("Photos of receipts")], ..Default::default() };
    guide::begin(&home, &mut p).unwrap();
    assert!(p.guided && p.ready == ["look.css"], "{:?}", p.ready);
    let ex = guide::examples(&home, &mut p, 0).unwrap();
    assert!(ex.contains("addPhoto") && p.ready.contains(&"photo.js".to_string()), "{:?} {ex}", p.ready);
    assert!(rules_of(&home, &p, None).contains("Duskfall") && about(&p).contains("photo.js"));
    let mut f = Files::new();
    f.insert("a-screen.js".into(), "addScreen({ id: 'a', name: 'Receipts', icon: 'photo', draw: () => empty('No photos yet.', button('Add a photo', () => addPhoto({}), 'main'), 'photo') });".into());
    let t = try_page(&home, &p, &f, &stop).unwrap();
    assert!(t.broken.is_empty(), "{t:?}");
    fs::write(home.join("guided.png"), &t.pictures[0]).unwrap();
    if native::ready(&home, Kind::Native) {
        let mut p = Project { id: "app-guided-2".into(), kind: Kind::Native, ..p.clone() };
        p.ready.clear();
        guide::begin(&home, &mut p).unwrap();
        let mut f = native::begin(&home, &p).unwrap();
        f.insert("src/forge/app/MainActivity.java".into(), "package forge.app;\nimport android.app.Activity;\nimport android.os.Bundle;\nimport android.widget.LinearLayout;\npublic class MainActivity extends Activity {\n  protected void onCreate(Bundle b) { super.onCreate(b); LinearLayout page = Ui.page(this); Parts.title(page, \"Receipts\"); LinearLayout card = Parts.card(page, \"Today\"); Ui.add(card, Parts.row(this, \"Milk\", \"Two\", null, null), 4); }\n}\n".into());
        f.insert("tests-01.txt".into(), "test: opens\nsee Milk\n".into());
        let t = try_out(&home, &p, &f, &stop).unwrap();
        assert!(t.fine(), "{t:?}");
        fs::write(home.join("guided-android.png"), &t.pictures[0]).unwrap();
        let _ = delete(&home, &p.id);
    }
    let _ = delete(&home, &p.id);
}

#[test]
fn an_edit_needs_no_code_block() {
    let mut f = Files::new();
    f.insert("t.js".into(), "one\ntwo\nthree\n".into());
    let w = read_answer("Here it is.\n### EDIT: t.js\n<<<<<<< SEARCH\none\n=======\n1\n>>>>>>> REPLACE\n\n<<<<<<< SEARCH\nthree\n=======\n3\n>>>>>>> REPLACE\n\n### TESTS\n```js\ntest('a', async t => {});\n```\n", true);
    let (out, wrong) = put_in(Kind::Desktop, &f, &w, "tests-01.js", &|_| None);
    assert!(wrong.is_empty(), "{wrong:?}");
    assert_eq!(out["t.js"], "1\ntwo\n3\n");
    assert!(out["tests-01.js"].contains("test('a'"));
    // The two words with a code block each.
    let f2 = read_answer("### EDIT: t.js\n```js\n### FIND\ntwo\n### REPLACE\n2\n```\n", true);
    assert_eq!(f2.edits, [("t.js".to_string(), vec![("two\n".to_string(), "2\n".to_string())])]);
    let f3 = read_answer("### EDIT: t.js\n<<<<<<< SEARCH\n```\ntwo\n```\n=======\n```\n2\n```\n>>>>>>> REPLACE\n\n### TESTS\n```\ntest('a', async t => {});\n```\n", true);
    assert!(f3.edits == f2.edits && f3.tests.is_some(), "{f3:?}");
    // Its beginning lost: the rest is taken all the same, and it is told.
    let w = read_answer(">>>>>>> REPLACE\n```\n\n### EDIT: t.js\n```js\n<<<<<<< SEARCH\none\n=======\n1\n```\n\n### TESTS\n```\ntest('a', async t => {});\n```\n", true);
    assert!(w.headless && w.tests.is_some());
    assert_eq!(w.edits, [("t.js".to_string(), vec![("one\n".to_string(), "1\n".to_string())])]);
    let w = read_answer("### EDIT: t.js\nSEARCH\n```\ntwo\n```\nREPLACE\n```\n2\n```\n", true);
    assert_eq!(put_in(Kind::Desktop, &f, &w, "tests-01.js", &|_| None).0["t.js"], "one\n2\nthree\n");
    let w = read_answer("### EDIT: t.js\n```\n// SEARCH\ntwo\n\nREPLACE\n2\n```\n", true);
    assert_eq!(put_in(Kind::Desktop, &f, &w, "tests-01.js", &|_| None).0["t.js"], "one\n2\nthree\n");
    // Both words in one code block, and the first in a block with the word.
    let w = read_answer("### EDIT: t.js\n```\nSEARCH:\none\nREPLACE:\n1\n```\n\n```\nSEARCH:\ntwo\nthree\n```\nREPLACE:\n```rust\n2\n3\n```\n\n### TESTS\n```\ntest('a')\n```\n", true);
    let (out, wrong) = put_in(Kind::Desktop, &f, &w, "tests-01.js", &|_| None);
    assert!(wrong.is_empty() && out["tests-01.js"].contains("test('a')"), "{wrong:?}");
    assert_eq!(out["t.js"], "1\n2\n3\n");
}

/// What the real model wrote after 25 minutes of thinking: right in all but
/// the file's name.
#[test]
fn a_wrong_file_name_over_the_right_lines() {
    let w = read_answer("### EDIT: src/app/app.rs\n\n```\nSEARCH:\n    /// One book.\n    fn book_row(&self, b: &Book) -> Element<'_, Msg> {\nREPLACE:\n    /// One book.\n    fn book_row<'a>(&'a self, b: &'a Book) -> Element<'a, Msg> {\n```\n", false);
    let line = "impl App {\n    /// One book.\n    fn book_row(&self, b: &Book) -> Element<'_, Msg> {\n    }\n}\n";
    let mut f = Files::from([("src/app.rs".to_string(), line.to_string()), ("src/app/book.rs".to_string(), "pub struct Book;\n".to_string())]);
    let (out, wrong) = put_in(Kind::Cosmic, &f, &w, "tests-02.txt", &|_| None);
    assert!(wrong.is_empty(), "{wrong:?}");
    assert!(out["src/app.rs"].contains("fn book_row<'a>(&'a self") && !out.contains_key("src/app/app.rs"), "{out:?}");
    // In two files: it can't be told which is meant, so nothing changes.
    f.insert("src/app/other.rs".into(), line.into());
    let (out, wrong) = put_in(Kind::Cosmic, &f, &w, "tests-02.txt", &|_| None);
    assert!(out == f && wrong.len() == 1 && wrong[0].contains("There is no file src/app/app.rs"), "{wrong:?}");
}

#[test]
fn an_earlier_test_is_brought_up_to_date_not_dropped() {
    let mut f = Files::new();
    f.insert("tests-01.js".into(), "test('a', async t => { await t.tap('Add an entry'); });\ntest('b', async t => {});\n".into());
    let own = "tests-07.js";
    let go = |a: &str| put_in(Kind::Desktop, &f, &read_answer(a, true), own, &|_| None);
    let (out, wrong) = go("### FILE: tests-01.js\n```js\ntest('a', async t => { await t.tap('Weight'); });\ntest('b', async t => {});\n```\n### TESTS\n```js\ntest('c', async t => {});\n```\n");
    assert!(wrong.is_empty() && out["tests-01.js"].contains("Weight") && out[own].contains("'c'"), "{out:?} {wrong:?}");
    let (out, wrong) = go("### FILE: tests-01.js\n```js\ntest('b', async t => {});\n```\n");
    assert!(wrong[0].contains("had 2 tests and has 1") && out == f);
    // Its own tests may be called by their file's name, or by another.
    for n in ["tests-07.js", "tests-7.js"] {
        let (out, wrong) = go(&format!("### FILE: {n}\n```js\ntest('c', async t => {{}});\n```\n"));
        assert!(wrong.is_empty() && out[own].contains("'c'") && out["tests-01.js"] == f["tests-01.js"]);
    }
}

#[test]
fn a_sentence_cut_off_ends_whole() {
    let s = "A private diary for your computer: log weight, sleep and water, see and fix today's entries, and watch each over the last week or month against your own\u{6c34}";
    assert!(tidy(s, 152, "A health app").ends_with("see and fix today's entries."), "{}", tidy(s, 152, "A health app"));
    assert_eq!(tidy("Counts rows.", 200, "x"), "Counts rows.");
    assert_eq!(tidy("\u{6c34}\u{3002}", 200, "\u{6c34}"), "\u{6c34}\u{3002}");
}

#[test]
fn a_test_reads_boxes_and_hears_what_else_a_press_could_mean() {
    if !page::available() {
        eprintln!("skipped: no browser here");
        return;
    }
    let p = Project { id: "app-meant".into(), name: "Moods".into(), ..Default::default() };
    let mut f = Files::new();
    f.insert("m-screen.js".into(), "addScreen({ id: 'm', name: 'M', icon: 'home', draw(el) { el.append(button('Mood', () => form('Log', [{ name: 'v', label: 'Value', type: 'number' }], { v: 73 }, () => {})), list(['Mood 3 of 5'], x => ({ title: x, onclick() { toast('changed'); } }))); } });".into());
    f.insert("tests-01.js".into(), "test('reads a box', async t => { await t.tap('Mood'); await t.see('73'); });\ntest('says what else', async t => { await t.tap('Mood'); await t.see('changed'); });\ntest('by more words', async t => { await t.tap('Mood 3'); await t.see('changed'); });\n".into());
    let t = try_page(Path::new("/nowhere"), &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.broken.is_empty() && t.failed.len() == 1, "{:?} {:?}", t.broken, t.failed);
    assert!(t.failed[0].1.contains("Mind:") && t.failed[0].1.contains("Mood 3 of 5") && t.failed[0].1.contains("in the boxes: 73"), "{:?}", t.failed);
}

#[test]
fn an_edit_under_the_wrong_name_finds_its_file() {
    let f = Files::from([("a.js".to_string(), "function one() {\n  return 1;\n}\n".to_string()), ("b-screen.js".to_string(), "function two() {\n  return 2;\n}\n".to_string())]);
    let go = |w: &str| put_in(Kind::Desktop, &f, &read_answer(&format!("### EDIT: b-screen.js\n```js\n<<<<<<< SEARCH\n{w}\n=======\nfunction one() {{\n  return 11;\n>>>>>>> REPLACE\n```\n"), true), "tests-01.js", &|_| None);
    let (out, wrong) = go("function one() {\n  return 1;");
    assert!(wrong.is_empty() && out["a.js"].contains("11") && out["b-screen.js"] == f["b-screen.js"], "{out:?} {wrong:?}");
    assert_eq!(go("function none() {\n  return 1;").1.len(), 1);
}

#[test]
fn what_is_broken_is_said_again_after_an_answer_that_did_not_fit() {
    let (mut said, mut still) = ("It breaks:\n- a lifetime\n".to_string(), String::new());
    assert!(goes_on(true, &mut said, &mut still).contains("tried out"));
    said = String::new();
    assert!(goes_on(false, &mut said, &mut still).contains("as it was before") && said.contains("a lifetime"));
    // Once it works, nothing old is brought up again.
    said = String::new();
    goes_on(true, &mut said, &mut still);
    assert!(goes_on(false, &mut said, &mut still).starts_with("Nothing of your answer") && said.is_empty());
}

/// Its questions and its plan wait for an answer, so it isn't there where
/// nobody is: a job set for a time, one done overnight.
#[test]
fn nothing_is_built_where_nobody_can_answer() {
    let (stop, prefs) = (std::sync::atomic::AtomicBool::new(false), crate::localai::Prefs::default());
    let home = std::env::temp_dir().join(format!("forge-nobody-{}", std::process::id()));
    let mut chat = crate::localai::Chat { msgs: vec![crate::localai::Msg::ask("Make me an app for my plants")], ..Default::default() };
    let on = |chat: &crate::localai::Chat| {
        let ctx = Ctx { home: &home, chat_id: "c", chat, stop: &stop, prefs: &prefs, project: None, private: false, trail: Default::default(), cache: &Default::default() };
        // Asked only where it isn't offered: with a model and a browser here
        // it would really begin to build.
        let offered = offered(&ctx);
        (offered, if offered { String::new() } else { tool(&ctx, &json!({"action": "new", "what": "plants"}), &mut |_| {}).words })
    };
    assert!(on(&chat).0);
    chat.tools_off = vec!["computer".into(), "later".into()];
    assert_eq!(on(&chat), (false, "Apps are built at the computer".into()));
}

/// The real model again: a block for the top of the file, and changes that
/// end with their code block instead of their own mark.
#[test]
fn edits_without_their_end_mark_and_the_top_of_a_file() {
    let file = "//! Words.\nuse cosmic::app::Task;\nuse cosmic::widget::{button, text};\n\npub mod book;\nuse book::Book;\n\npub struct App {\n    add: u8,\n}\n\nenum Msg {\n    New,\n}\n";
    let f = Files::from([("src/app.rs".to_string(), file.to_string())]);
    let said = "### EDIT: src/app.rs\n\n```rust\nuse cosmic::app::Task;\nuse cosmic::widget::{button, row, text};\n\npub mod book;\nuse book::Book;\npub mod rules;\nuse rules::{pace, today};\n```\n\n```rust\n<<<<<<< SEARCH\n    add: u8,\n=======\n    add: u8,\n    log: u8,\n```\n\n```rust\n<<<<<<< SEARCH\n    New,\n=======\n    New,\n    Old,\n<<<<<<< SEARCH\nenum Msg {\n=======\npub enum Msg {\n```\n";
    let (out, wrong) = put_in(Kind::Cosmic, &f, &read_answer(said, false), "tests-01.txt", &|_| None);
    assert!(wrong.is_empty(), "{wrong:?}");
    assert_eq!(out["src/app.rs"], "//! Words.\nuse cosmic::app::Task;\nuse cosmic::widget::{button, row, text};\n\npub mod book;\nuse book::Book;\npub mod rules;\nuse rules::{pace, today};\n\npub struct App {\n    add: u8,\n    log: u8,\n}\n\npub enum Msg {\n    New,\n    Old,\n}\n");
    // Marks shorter than asked, as it wrote them another time.
    let (out, wrong) = put_in(Kind::Cosmic, &f, &read_answer("### EDIT: src/app.rs\n```src/app.rs\n<<<\n    add: u8,\n===\n    add: u16,\n>>>\n\n<<<\n    New,\n===\n    Old,\n>>>\n```\n", false), "tests-01.txt", &|_| None);
    assert!(wrong.is_empty() && out["src/app.rs"].contains("    add: u16,\n}") && out["src/app.rs"].contains("    Old,\n}"), "{wrong:?}");
    assert_eq!(full_marks("a\n===\nb\n<<<\nc\n"), "a\n===\nb\n<<<\nc\n");
    // Cut off halfway: nothing of it is taken.
    assert_eq!(read_answer("### EDIT: src/app.rs\n```rust\n<<<<<<< SEARCH\n    New,\n=======\n    Ne", false), Written::default());
    assert!(swap_top("use a;\n", "use b;\nfn x() {}\n").is_none());
}

/// The real model left a test in that expects 200 days where 2 is right: the
/// pieces after it aren't to blame for that one, only for others.
#[test]
fn a_test_that_failed_before_does_not_count_against_a_piece() {
    let f = |file: &str, name: &str, why: &str| (file.to_string(), format!("Test \u{201c}{name}\u{201d}: {why}"));
    let old = f("tests-02.txt", "days left", "\u{201c}200\u{201d} isn't there");
    let known = vec![(old.0.clone(), which(&old.1).to_string())];
    let t = Tried { failed: vec![f("tests-02.txt", "days left", "said otherwise now"), f("tests-02.txt", "back to shelf", "gone"), f("tests-03.txt", "days left", "new")], ..Default::default() };
    assert_eq!(t.without(&known).failed.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["Test \u{201c}back to shelf\u{201d}: gone", "Test \u{201c}days left\u{201d}: new"]);
    assert!(Tried { failed: vec![old], ..Default::default() }.without(&known).fine());
}

/// Everything a real model wrote, from a log of its answers (a JSON object
/// with "text" a line): DISCOVERY_TRY_LOG=file. Prints what isn't understood.
#[test]
#[ignore]
fn every_real_answer_is_read() {
    let log = std::fs::read_to_string(std::env::var("DISCOVERY_TRY_LOG").unwrap()).unwrap();
    let mut seen = std::collections::HashSet::new();
    for l in log.lines() {
        let v: serde_json::Value = serde_json::from_str(l).unwrap();
        let t = v["text"].as_str().unwrap_or("");
        if v["why"] != "stop" || !seen.insert(t.to_string()) || !["### EDIT", "### FILE", "### CHANGE"].iter().any(|h| t.contains(h)) {
            continue;
        }
        let w = read_answer(t, false);
        let heads = t.lines().filter(|l| l.starts_with("### EDIT") || l.starts_with("### FILE")).count();
        let got = w.whole.len() + w.edits.iter().map(|e| e.1.len()).sum::<usize>() + w.loose.len() + w.older.len();
        let odd = got < heads || !w.loose.is_empty();
        println!("{} {} heads, {} whole, {} edits, {} loose{}", v["at"], heads, w.whole.len(), w.edits.iter().map(|e| e.1.len()).sum::<usize>(), w.loose.len(), if odd { "  <<<" } else { "" });
    }
}

#[test]
fn a_piece_sees_how_earlier_tests_begin() {
    let one = "test: a book can be added\npress Add a book\nfill Title = Milkman\npress Add\nsee Milkman";
    let long = format!("test: long\n{}", "see Milkman\n".repeat(120));
    let piece = |n, state| Piece { n, state, ..Default::default() };
    let mut p = Project { kind: Kind::Cosmic, pieces: vec![piece(1, State::Done), piece(2, State::Shaky), piece(3, State::Todo)], ..Default::default() };
    let f: Files = [("tests-01.txt".to_string(), format!("{one}\n\n{long}")), ("tests-02.txt".to_string(), "test: wrong\nsee no\n".to_string())].into_iter().collect();
    // From the newest that works, not from one with a test that fails.
    let t = tests_before(&p, 2, &f);
    assert!(t.contains(one) && !t.contains("test: long") && !t.contains("test: wrong"), "{t}");
    assert_eq!(tests_before(&p, 0, &f), "");
    // One that types something before a newer one that only presses.
    let mut g = f.clone();
    g.insert("tests-02.txt".into(), "test: timer\npress Start\nsee Stop\n".into());
    p.pieces[1].state = State::Done;
    assert!(tests_before(&p, 2, &g).contains(one));
    p.kind = Kind::Own;
    assert_eq!(tests_before(&p, 2, &f), "");
}

#[test]
fn a_whole_block_between_lines_that_say_the_rest_stays() {
    let file = "use a::B;\n\nstruct App;\n\nimpl App {\n    fn new() -> App {\n        App\n    }\n    fn go(&self) {}\n}\n\nimpl Extras for App {\n    fn place(&self) -> usize {\n        0\n    }\n}\n";
    let new = "impl Extras for App {\n    fn place(&self) -> usize {\n        1\n    }\n    fn more(&self) {}\n}\n";
    let out = swap_parts(file, &format!("// ... existing code ...\n\n{new}\n// ... existing code ...\n")).unwrap();
    assert_eq!(out, file.replace(&file[file.find("impl Extras").unwrap()..], new));
    // Half a block would throw away the other half.
    assert_eq!(swap_parts(file, "impl App {\n    fn go(&self) { x() }\n}\n"), None);
    assert_eq!(swap_parts(file, "impl Extras for App {\n    // ... existing code ...\n    fn place(&self) -> usize { 2 }\n}\n"), None);
    assert_eq!(swap_parts("function a() {\n  one();\n}\n", "function a() {\n  // ... rest unchanged\n  two();\n}\n"), None);
}

#[test]
fn notes_of_a_cut_thought_go_along() {
    let q = [msg("system", "s"), msg("user", "Plan it.")];
    let m = settled(&q, &format!("{}three pieces", "x".repeat(9000)));
    let t = m[1]["content"].as_str().unwrap();
    assert!(m.len() == 2 && t.starts_with("Plan it.") && t.contains("three pieces") && t.len() < 6300, "{}", t.len());
    assert_eq!(settled(&q, ""), q);
}

#[test]
fn what_the_app_does_not_need_can_go() {
    let f: Files = [("src/forge/app/MainActivity.java", "class MainActivity {}"), ("src/forge/app/Note.java", "class Note {}"), ("tests-01.txt", "test: a")].into_iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    let w = read_answer("Not needed:\n### DELETE: src/forge/app/Note.java\n### DELETE: tests-01.txt\n### DELETE: `src/forge/app/MainActivity.java`\n\n### FILE: src/forge/app/Row.java\n```java\nclass Row {}\n```\n", false);
    assert_eq!(w.gone.len(), 3);
    let (out, wrong) = put_in(Kind::Native, &f, &w, "tests-01.txt", &|_| None);
    assert!(out.keys().eq(["src/forge/app/MainActivity.java", "src/forge/app/Row.java", "tests-01.txt"]) && wrong.len() == 1, "{out:?} {wrong:?}");
    // Not from one of the person's own apps.
    assert_eq!(put_in(Kind::Own, &f, &w, "", &|_| None).0.len(), 4);
}

#[test]
fn a_color_written_anew_takes_the_old_ones_place() {
    let old = "<resources>\n    <color name=\"ink\">#111</color>\n    <color name=\"card\">#222</color>\n    <style name=\"App\">\n        <item name=\"ink\">x</item>\n    </style>\n</resources>\n";
    let f: Files = [("res/values/styles.xml".to_string(), old.to_string()), ("res/values-night/styles.xml".to_string(), old.to_string())].into_iter().collect();
    let w = read_answer("### FILE: res/values/colors.xml\n```xml\n<resources>\n    <color name=\"ink\">#333</color>\n    <string name=\"card\">Card</string>\n</resources>\n```\n", false);
    let (out, wrong) = put_in(Kind::Native, &f, &w, "", &|_| None);
    assert!(wrong.is_empty() && out["res/values/styles.xml"] == old.replace("    <color name=\"ink\">#111</color>\n", "") && out["res/values-night/styles.xml"] == old, "{out:?}");
}

#[test]
fn the_look_of_the_guide_holds_over_colors_of_the_app() {
    let home = std::env::temp_dir().join(format!("forge-look-{}", std::process::id()));
    let p = Project { id: "app-look".into(), kind: Kind::Native, guided: true, ready: vec!["res/values/styles.xml".into()], ..Default::default() };
    let ready = folder(&home, &p.id).join("ready/files/res/values");
    fs::create_dir_all(&ready).unwrap();
    fs::write(ready.join("styles.xml"), "<resources>\n    <color name=\"ink\">#111</color>\n</resources>\n").unwrap();
    let f: Files = [("res/values/colors.xml".to_string(), "<resources>\n    <color name=\"ink\">#333</color>\n    <color name=\"yarn\">#444</color>\n</resources>\n".to_string())].into_iter().collect();
    let to = home.join("app");
    write_folder(&to, &f).unwrap();
    guide::lay(&home, &p, &f, &to).unwrap();
    assert_eq!(fs::read_to_string(to.join("res/values/colors.xml")).unwrap(), "<resources>\n    <color name=\"yarn\">#444</color>\n</resources>\n");
    assert!(to.join("res/values/styles.xml").exists());
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn a_function_written_whole_over_its_first_lines() {
    let was = "class A {\n    void show(long id) {\n        mode = \"{\";\n        if (id > 0) { // {\n            draw('{');\n        }\n        add(\"Back\");\n    }\n\n    void tick() {\n        go();\n    }\n}\n";
    let f: Files = [("src/forge/app/A.java".to_string(), was.to_string())].into_iter().collect();
    let new = "    void show(long id) {\n        mode = \"b\";\n        add(\"Close\");\n    }";
    // As the real model wrote it: the second edit takes away part of the old rest.
    let said = format!("### EDIT: src/forge/app/A.java\n```java\n<<<<<<< SEARCH\n    void show(long id) {{\n        mode = \"{{\";\n=======\n{new}\n>>>>>>> REPLACE\n```\n\n```java\n<<<<<<< SEARCH\n        add(\"Back\");\n    }}\n=======\n    }}\n>>>>>>> REPLACE\n```\n");
    let (out, wrong) = put_in(Kind::Native, &f, &read_answer(&said, false), "", &|_| None);
    assert!(wrong.is_empty(), "{wrong:?}");
    assert_eq!(out["src/forge/app/A.java"], format!("class A {{\n{new}\n\n    void tick() {{\n        go();\n    }}\n}}\n"));
    // Edits that come out right are left alone.
    assert_eq!(to_its_end(was, &[("go();".into(), "stop();".into())], &was.replace("go", "stop")), None);
}

#[test]
fn an_answer_that_only_talks_is_noticed() {
    let talk = "Wait, the row is reset on saving. ".repeat(160);
    assert!(all_talk(&format!("### EDIT: a.js\n{talk}")) && !all_talk(&format!("### EDIT: a.js\n<<<<<<< SEARCH\n{talk}")) && !all_talk(&format!("### EDIT: a.js\nThe name was wrong.\n```js\n{talk}")));
    assert!(all_talk(&talk) && !all_talk(&talk[..2900]) && all_talk(&format!("### Cause Analysis\n{talk}")) && !all_talk(&format!("{talk}\n### TESTS\n")) && all_talk(&format!("{talk}\n```java\nstore.save();\n```\n")));
}

#[test]
fn what_is_plain_goes_straight_to_forge() {
    let home = std::env::temp_dir().join(format!("forge-plain-{}", std::process::id()));
    let chat = |l: &[&str]| crate::localai::Chat { id: "c1".into(), msgs: l.iter().map(|t| crate::localai::Msg { user: true, text: t.to_string(), ..Default::default() }).collect(), ..Default::default() };
    let act = |l: &[&str]| at_once(&home, &chat(l)).map(|v| v["action"].as_str().unwrap().to_string());
    for t in ["make me an app that keeps track of my plants and tells me what to water", "Could you please build me an Android app that shows my knitting charts and counts the rows?", "Create a music player for my computer with playlists, albums, search and shuffle", "make me a recipe app", "I need an app for my plants", "can you build me a habit tracker?"] {
        assert_eq!(act(&[t]).as_deref(), Some("new"), "{t}");
    }
    for t in ["make me a list of the best apps for keeping track of plants on my phone", "I need help with an app that keeps crashing whenever I open it on my phone", "write a letter to the maker of an app that took money from me twice", "make a small app that counts days", "how do I make an app that runs on my phone and keeps my recipes in it?", "I want to delete an app", "make me a tip calculator app", "I want to open an app"] {
        assert_eq!(act(&[t]), None, "{t}");
    }
    // With a talk before it the model says what is meant.
    assert_eq!(act(&["I have forty plants", "make me an app that keeps track of my plants and tells me what to water"]), None);
    // Its questions, its plan, and a build that was stopped.
    let mut p = Project { id: "app-1-1-1".into(), name: "Plants".into(), chat: "c1".into(), asks: vec!["x".into()], stage: Stage::Questions, questions: vec!["How many?".into()], ..Default::default() };
    keep(&home, &mut p, None).unwrap();
    assert_eq!(act(&["a", "about forty, you choose the rest"]).as_deref(), Some("answer"));
    assert_eq!(act(&["a", "what's the weather tomorrow?"]), None);
    p.stage = Stage::Plan;
    keep(&home, &mut p, None).unwrap();
    assert_eq!(act(&["a", "go"]).as_deref(), Some("answer"));
    assert!(expects(&home, &chat(&["a", "g"])) && !expects(&home, &chat(&["How do I fold a hat?"])));
    p.stage = Stage::Going;
    p.pieces = vec![Piece { title: "One".into(), ..Default::default() }];
    keep(&home, &mut p, None).unwrap();
    assert_eq!(act(&["a", "carry on building"]).as_deref(), Some("carry_on"));
    // Try again and Continue, after a build that broke off.
    assert_eq!(act(&["a", "looks good to me, go ahead"]).as_deref(), Some("carry_on"));
    let mut c = chat(&["a", ""]);
    c.msgs[1].user = false;
    assert!(pressed_on(&home, &c).is_none());
    c.msgs[1].tools.push(ToolNote { name: "build_app".into(), ..Default::default() });
    assert_eq!(pressed_on(&home, &c).unwrap()["action"], "carry_on");
    // A change, right after it was handed over or by its name.
    p.pieces[0].state = State::Done;
    keep(&home, &mut p, None).unwrap();
    let after = |t: &str| {
        let mut c = chat(&["a", "", t]);
        (c.msgs[1].user, c.msgs[1].text) = (false, "**Plants is ready.** Waters them.".into());
        at_once(&home, &c).map(|v| v["action"].as_str().unwrap().to_string())
    };
    for t in ["can you also show when I last watered each one?", "make the text bigger", "Thanks! Now add a place for notes", "the list should start with the driest one", "I want to change the green to blue"] {
        assert_eq!(after(t).as_deref(), Some("change"), "{t}");
    }
    assert_eq!(after("undo that").as_deref(), Some("undo"));
    for t in ["thank you so much", "what should I give a fern?", "make me a poster about ferns", "how do I open it?", "show me the weather for tomorrow"] {
        assert_eq!(after(t), None, "{t}");
    }
    assert_eq!(act(&["add a photo of each plant to Plants"]).as_deref(), Some("change"));
    assert_eq!(act(&["add a photo of each one to my holiday page"]), None);
    assert!(nudge(&home, "c1", "make the buttons bigger").is_some_and(|n| n == CHANGE) && nudge(&home, "c2", "make the buttons bigger").is_none());
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn a_question_is_never_cut_in_the_middle() {
    let q = |s: &str| question(s, "a plant app");
    assert_eq!(q("How do you add a plant? (pick it, photograph it, type a"), "How do you add a plant? (pick it, photograph it)");
    assert_eq!(q("How do you add a plant? (pick it, phot"), "How do you add a plant?");
    assert_eq!(q("How do you add a plant? (pick it, type it)"), "How do you add a plant? (pick it, type it)");
    assert!(q(&"How do you add it, by hand? ".repeat(30)).ends_with(['.', '?']));
}

#[test]
fn a_build_outlives_an_engine_that_starts_again() {
    let stop = AtomicBool::new(false);
    let mut n = 0;
    let mut go = || {
        n += 1;
        match n { 1 => Err("Couldn't connect (7): refused".to_string()), 2 => Err("llama runner process has terminated: signal: killed".into()), _ => Ok(n) }
    };
    assert_eq!(again(&[0, 0, 0], &stop, &mut go), Ok(3));
    // Something wrong with the question is said at once, and it ends at last.
    let mut n = 0;
    assert!(again(&[0, 0], &stop, &mut || -> Result<(), String> { n += 1; Err("model not found".into()) }).is_err() && n == 1);
    n = 0;
    assert!(again(&[0, 0], &stop, &mut || -> Result<(), String> { n += 1; Err("The connection broke off (x)".into()) }).is_err() && n == 3);
    stop.store(true, Ordering::Relaxed);
    assert_eq!(again(&[9], &stop, &mut || -> Result<(), String> { Err("Couldn't connect (7)".into()) }), Err("stopped".into()));
}

#[test]
fn a_yes_and_a_no_are_told_from_a_wish() {
    for t in ["go", "Go!", "yes please go ahead and build it", "looks good to me", "let\u{2019}s do it", "\u{1f44d}", "Alright, start", "do it", "sounds great, thank you"] {
        assert!(yes(t) && !calls_off(t), "{t}");
    }
    for t in ["go, but with a dark background", "yes and add notes", "do I need the internet", "I want to see the plants", "no"] {
        assert!(!yes(t), "{t}");
    }
    for t in ["never mind", "No, cancel it", "actually don't build it", "no thanks", "stop", "forget it, I changed my mind", "not now please"] {
        assert!(calls_off(t), "{t}");
    }
    for t in ["a stop button please", "add a stopwatch", "I want to stop smoking", "a way to cancel a reminder", "no reminders, thanks", "ok", "no", "cancel button on the first page", "don't build reminders"] {
        assert!(!calls_off(t), "{t}");
    }
}

/// A word that is left only inside of another one is gone, and so is one that
/// only the passing notice still says.
#[test]
fn gone_means_the_word_itself() {
    assert!(!native::whole("Basil\nWatered today", "Water") && native::whole("Basil / Water", "water") && native::whole("Days (3)", "(3)"));
    if !page::available() {
        eprintln!("skipped: no browser here");
        return;
    }
    let mut f = Files::new();
    f.insert("a-screen.js".into(), "addScreen({ id: 'a', name: 'Plants', icon: 'home', draw(el) { const w = load('w', false), d = load('d', false); if (!d) el.append(h('p', null, 'Fern'), h('p', null, w ? 'Watered today' : 'Dry'), button('Delete', () => { save('d', true); toast('Fern deleted'); redraw(); })); if (!w) el.append(button('Water', () => { save('w', true); redraw(); })); } });".into());
    f.insert("tests-01.js".into(), "test('water', async t => { await t.see('#screen button'); let no = ''; try { await t.gone('#screen button'); } catch (e) { no = e.message; } t.check(no.includes('still there')); await t.tap('Water'); await t.see('Watered today'); await t.gone('Water'); }); test('order', async t => { await t.see('Fern Dry Delete'); await t.before('Fern', 'Dry'); let no = ''; try { await t.before('Dry', 'Fern'); } catch (e) { no = e.message; } t.check(no.includes('should come before')); }); test('delete', async t => { await t.tap('Delete'); await t.gone('Fern'); }); test('still', async t => { await t.gone('Dry'); });".into());
    let p = Project { id: "app-gone".into(), name: "Plants".into(), ..Default::default() };
    let t = try_page(Path::new("/nowhere"), &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.broken.is_empty() && t.passed == 3 && t.failed.len() == 1 && t.failed[0].1.contains("is still there, in"), "{t:?}");
}

#[test]
fn a_word_in_a_wish_calls_nothing_off_and_carries_nothing_on() {
    for t in ["stop", "No, cancel that please.", "never mind the app", "Actually, don\u{2019}t build it", "forget it, thanks"] {
        assert!(calls_off(t), "{t}");
    }
    for t in ["a stopwatch, you choose the rest", "add a cancel button", "it should stop at midnight", "don't build the charts", "stop asking for my name in it"] {
        assert!(!calls_off(t), "{t}");
    }
    for t in ["carry on building", "Continue, please", "ok, carry on with the plants app", "can you finish it now"] {
        assert!(just_on(t), "{t}");
    }
    for t in ["add a resume button", "make me a resume app", "the timer should continue", "it doesn't resume"] {
        assert!(!just_on(t), "{t}");
    }
    assert!(could_be("Plants", "plant tracker") && could_be("Plants", "the app") && could_be("Plants", "") && !could_be("Plants", "Calendar"));
}

fn empty(tag: &str) -> PathBuf {
    let h = std::env::temp_dir().join(format!("discovery-build-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&h);
    fs::create_dir_all(&h).unwrap();
    h
}

#[test]
fn an_app_being_built_is_not_deleted() {
    let h = empty("busy");
    let (mut p, f) = plants();
    keep(&h, &mut p, Some(&f)).unwrap();
    let turn = Turn::take(&h, &p.id).unwrap();
    assert!(delete(&h, &p.id).unwrap_err().contains("being built") && load(&h, &p.id).is_some());
    drop(turn);
    delete(&h, &p.id).unwrap();
    assert!(!folder(&h, &p.id).exists());
    let _ = fs::remove_dir_all(&h);
}

#[test]
fn an_app_that_cannot_be_put_together_says_so_and_can_go_on() {
    let h = empty("owed");
    let (mut p, f) = plants();
    p.pieces = vec![Piece { n: 1, title: "a list".into(), state: State::Done, ..Default::default() }];
    p.chat = "c1".into();
    keep(&h, &mut p, Some(&f)).unwrap();
    // Where small apps go can't be made.
    let apps = localai::data_dir(&h).join("apps");
    fs::write(&apps, "in the way").unwrap();
    let (to, trouble) = give(&h, &mut p);
    let said = report(&p, 0, p.unfinished(), to.is_some(), trouble.as_deref());
    assert!(said.contains("couldn't be put together") && !said.contains("is ready"), "{said}");
    assert!(load(&h, &p.id).unwrap().goes_on() && wants(&h, "c1", "carry on building"));
    fs::remove_file(&apps).unwrap();
    let (to, trouble) = give(&h, &mut p);
    assert!(to.unwrap().is_file() && trouble.is_none() && !load(&h, &p.id).unwrap().goes_on());
    let _ = fs::remove_dir_all(&h);
}

#[test]
fn a_piece_is_never_half_old_and_half_new() {
    let h = empty("half");
    let (mut p, f) = plants();
    keep(&h, &mut p, Some(&f)).unwrap();
    let mut next = f.clone();
    next.insert("plants.js".into(), "const a = 1;".into());
    next.insert("zz.js".into(), "const b = a;".into());
    // Something stops it on the way: a folder where a file goes.
    fs::create_dir_all(folder(&h, &p.id).join("src/zz.js/x")).unwrap();
    fs::write(folder(&h, &p.id).join("next.json"), serde_json::to_string(&next).unwrap()).unwrap();
    fs::write(folder(&h, &p.id).join("src/plants.js"), "const a = 1;").unwrap();
    assert!(files(&h, &p.id) == next);
    keep(&h, &mut p, Some(&next)).unwrap();
    assert!(files(&h, &p.id) == next && !folder(&h, &p.id).join("next.json").exists());
    let _ = fs::remove_dir_all(&h);
}

#[test]
fn long_work_says_that_it_goes_on() {
    let stop = AtomicBool::new(false);
    let mut said = Vec::new();
    let mut emit = |e: Event| if let Event::Status(s) = e { said.push(s) };
    let mut w = Work { home: Path::new("/nowhere"), model: Model::default(), stop: &stop, emit: &mut emit, seen: Vec::new(), bent: Vec::new(), said: String::new() };
    w.say("Trying it out\u{2026}");
    let r = w.beat(|_, _| {
        std::thread::sleep(BEAT * 5 / 2);
        7
    });
    assert!(r == 7 && said == ["Trying it out\u{2026}", "Trying it out\u{2026} 1 min", "Trying it out\u{2026} 2 min"], "{said:?}");
}

#[test]
fn an_app_cut_off_at_the_very_end_can_go_on() {
    let h = empty("end");
    let (mut p, f) = plants();
    p.pieces = vec![Piece { n: 1, state: State::Done, ..Default::default() }];
    keep(&h, &mut p, Some(&f)).unwrap();
    // The computer went off before it was put in the menu.
    assert!(load(&h, &p.id).unwrap().goes_on());
    give(&h, &mut p);
    assert!(!load(&h, &p.id).unwrap().goes_on());
    // The same with a change to an app that is there.
    p.owed = true;
    keep(&h, &mut p, None).unwrap();
    assert!(load(&h, &p.id).unwrap().goes_on());
    give(&h, &mut p);
    assert!(!load(&h, &p.id).unwrap().goes_on());
    let _ = fs::remove_dir_all(&h);
}

/// No model answers here, so the planning breaks off each time.
#[test]
fn an_answer_to_its_questions_outlives_a_plan_that_broke_off() {
    if !have_browser() {
        return;
    }
    let h = empty("answers");
    let mut p = Project { id: "app-q".into(), chat: "c".into(), asks: vec!["plants".into()], stage: Stage::Questions, questions: vec!["How many?".into()], ..Default::default() };
    keep(&h, &mut p, None).unwrap();
    let (stop, prefs) = (AtomicBool::new(true), crate::localai::Prefs::default());
    for said in ["Two of them", "Two of them", "try again"] {
        let chat = crate::localai::Chat { id: "c".into(), msgs: vec![crate::localai::Msg::ask(said)], ..Default::default() };
        let ctx = Ctx { home: &h, chat_id: "c", chat: &chat, stop: &stop, prefs: &prefs, project: None, private: false, trail: Default::default(), cache: &Default::default() };
        ctx.trail.borrow_mut().model = Some(Model { id: "none".into(), ..Default::default() });
        tool(&ctx, &json!({"action": "new"}), &mut |_| {});
    }
    let asks = load(&h, &p.id).unwrap().asks;
    assert_eq!(asks[0].matches("They answered: Two of them").count(), 1, "{asks:?}");
    let _ = fs::remove_dir_all(&h);
}

#[test]
fn an_app_half_put_in_the_menu_gets_no_double() {
    let h = empty("double");
    let (mut p, f) = plants();
    p.pieces = vec![Piece { n: 1, state: State::Done, ..Default::default() }];
    keep(&h, &mut p, Some(&f)).unwrap();
    // Its page can be written, its place in the menu can't.
    fs::create_dir_all(h.join(".local/share")).unwrap();
    fs::write(h.join(".local/share/applications"), "in the way").unwrap();
    assert!(give(&h, &mut p).1.is_some());
    fs::remove_file(h.join(".local/share/applications")).unwrap();
    let mut p = load(&h, &p.id).unwrap();
    assert!(give(&h, &mut p).1.is_none());
    assert!(p.name == "Plants" && crate::localai_extras::apps(&h).len() == 1, "{} {:?}", p.name, crate::localai_extras::apps(&h));
    let _ = fs::remove_dir_all(&h);
}


/// As Qwen4 wrote a change to an app once: the two halves under notes.
#[test]
fn find_and_replace_with_as_notes_are_read() {
    let t = "### EDIT: a-screen.js\n```javascript\n// Find:\n    one(1,\n      two);\n// Replace with:\n    one(2,\n      two);\n```\n\n```javascript\n// Find:\n  end();\n// Replace with:\n  end(3);\n```\n\n### TESTS\n```javascript\ntest('x', async t => { await t.see('y'); });\n```\n";
    let now: Files = [("a-screen.js".to_string(), "start();\n    one(1,\n      two);\n  end();\n".to_string())].into();
    let (f, wrong) = put_in(Kind::Desktop, &now, &read_answer(t, true), "tests-01.js", &|_| None);
    assert!(wrong.is_empty(), "{wrong:?}");
    assert_eq!(f["a-screen.js"].trim(), "start();\n    one(2,\n      two);\n  end(3);");
    assert!(f["tests-01.js"].contains("t.see('y')"));
}

#[test]
#[ignore = "needs a browser"]
fn what_a_press_took_away_is_said() {
    let (p, mut f) = plants();
    f.clear();
    f.insert("bag.js".into(), "addScreen({ id: 'bag', name: 'Bag', icon: 'list', title: 'Bag', draw: () => list([{ title: 'Hat', value: load('on', false) ? 'Checked' : 'Unchecked', right: button(load('on', false) ? 'Uncheck' : 'Check', () => { save('on', !load('on', false)); redraw(); }, 'quiet') }]) });\n".into());
    f.insert("tests-01.js".into(), "test('it goes', async t => {\n  await t.see('Unchecked');\n  await t.tap('Check');\n  await t.see('Unchecked');\n});\ntest('never there', async t => {\n  await t.tap('Check');\n  await t.see('Shoes');\n});\n".into());
    let t = try_page(&std::env::temp_dir().join("forge-press"), &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.failed.len() == 2 && t.failed[0].1.contains("was there just before \u{201c}Check\u{201d} was pressed") && new_since(&t.failed[0].1) == ["Checked", "Uncheck"] && !t.failed[1].1.contains("just before"), "{t:?}");
}

#[test]
#[ignore = "needs a browser"]
fn screens_are_quiet_by_themselves() {
    let home = std::env::temp_dir().join("forge-quiet");
    let (p, mut f) = plants();
    f.clear();
    f.insert("books.js".into(), "const books = () => load('books', [{ id: 'a', name: 'Emma', page: 12 }, { id: 'b', name: 'Dracula', page: 30 }]), put = l => save('books', l);\n".into());
    f.insert("books-screen.js".into(), r#"
const drop = b => { const was = books(); put(was.filter(x => x.id !== b.id)); redraw(); toast('Deleted', () => { put(was); redraw(); }); };
const edit = b => form('Change book', [{ name: 'name', label: 'Name', required: true }, { name: 'page', label: 'Page', type: 'number' }, { name: 'year', label: 'Year' }, { name: 'tags', label: 'Tags' }, { name: 'lang', label: 'Language' }, { name: 'isbn', label: 'ISBN' }, { name: 'note', label: 'Note', type: 'textarea' }], b, v => { put(books().map(x => x.id === b.id ? v : x)); redraw(); });
addScreen({ id: 'books', name: 'Books', icon: 'book', title: 'Books', actions: () => [iconButton('add', 'Add a book', () => edit({})), menu([['Export all', () => toast('Exported')]])],
  draw: () => [card('Books', list(books(), b => ({ title: b.name, detail: 'Page ' + b.page, right: [button('Read', () => toast('Reading'), 'main'), iconButton('edit', 'Edit', () => edit(b)), iconButton('trash', 'Delete', () => drop(b))] }))),
    list([{ title: 'Reminders', on: load('on', false), onswitch: on => { save('on', on); redraw(); }, info: 'Every evening at eight.' }, { title: 'Backup', value: load('on', false) ? 'On' : 'Off', more: [['Forget it', () => sure('Forget it?', () => {}, 'Forget')]] }]),
    fold('History', books().length, () => list(books(), b => ({ title: 'Opened ' + b.name }))), fold('Numbers', null, h('p', null, 'All pages: 42')), list([{ title: load('kept', false) ? 'Kept' : 'Not yet', right: button('Keep', () => save('kept', true)) }]) ] });
"#.into());
    f.insert("tests-01.js".into(), r#"
test('dots, folds and switches', async t => {
  t.check(!document.querySelector('#screen h2'), 'the title is said twice'); t.check(!document.querySelector('.btn.main'), 'a bright button on each line');
  t.same([...document.querySelectorAll('.item .right')][0].querySelectorAll('button').length, 2, 'buttons on a line');
  await t.tap('Edit'); await t.fill('Name', 'Persuasion'); await t.fill('Note', 'Read again'); await t.tap('Save'); await t.see('Persuasion'); t.same(books()[0].note, 'Read again');
  await t.tap('Delete', 1); await t.gone('Dracula'); await t.tap('Undo'); await t.see('Dracula');
  await t.tap('Export all'); await t.see('Exported'); await t.tap('Forget it'); await t.tap('Cancel'); put([{ id: 'c', name: 'How to Edit', page: 1 }]); await t.see('How to Edit'); await t.tap('More'); await t.tap('Edit'); await t.fill('Name', 'Dracula'); await t.tap('Save');
  await t.gone('Opened Dracula'); await t.tap('History'); await t.see('Opened Dracula'); redraw(); await t.see('Opened Dracula'); await t.tap('History'); await t.gone('Opened Dracula');
  t.same(document.querySelectorAll('#screen > .list').length, 3, 'folds are one list');
  await t.tap('Keep'); await t.see('Kept'); await t.tap('Reminders'); t.same(load('on'), true); await t.see('On'); await t.tap('About Reminders'); await t.see('Every evening'); await t.tap('OK');
});
"#.into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    if let Some(d) = std::env::var_os("LOOKS_DIR") {
        fs::write(Path::new(&d).join("quiet.png"), &t.pictures[0]).unwrap();
    }
    assert!(t.passed == 1 && t.fine() && t.looks.is_empty(), "{t:?}");
    // A loud one is told what is too much, and nothing else.
    f.insert("books-screen.js".into(), r#"
addScreen({ id: 'books', name: 'Books', icon: 'book', title: 'My books', draw: () => [
  h('p', null, 'Here you can keep track of all the books that you are reading and see how far along you are in each.'),
  button('Add a book', () => {}, 'main'), button('Start reading', () => {}, 'main'), button('Export', () => {}), button('Import', () => {}), button('Print', () => {}), button('Statistics', () => {}),
  ...['One', 'Two', 'Three', 'Four', 'Five'].map(x => card(x, h('p', null, 'Nothing')))] });
"#.into());
    f.insert("tests-01.js".into(), "test('opens', async t => { await t.see('My books'); });\n".into());
    let t = try_page(&home, &p, &f, &AtomicBool::new(false)).unwrap();
    assert!(t.fine() && t.looks.len() == 3 && t.looks.iter().all(|l| l.contains(page::TOO_MUCH)), "{t:?}");
    for w in ["2 bright buttons", "6 buttons at once", "5 boxes"] {
        assert!(t.looks.iter().any(|l| l.contains(w)), "{w}: {t:?}");
    }
}
