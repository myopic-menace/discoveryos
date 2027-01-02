//! Calculators, converters and the like: the model writes the boxes and the
//! sum, and the page around them is ours. A small model that draws the whole
//! page gives pale words, a wall of boxes and a button for what could show by
//! itself, and takes three times as long over it (docs/QUIET-SCREENS.md).

/// How to write one, for the instructions.
pub const HOW: &str = include_str!("../assets/sums/HOW.md");
const AROUND: &str = include_str!("../assets/sums/around.html");

/// "Work out how much paint I need", "a tip calculator": boxes and a result
/// are all of it. With a chart or a list in it, it's a page like any other.
pub fn asked_for(text: &str) -> bool {
    let t = text.to_lowercase();
    let has = |l: &[&str]| l.iter().any(|w| t.contains(w));
    t.len() < 400 && has(&["work out", "works out", "calculat", "convert", "figure out", "how much", "how many"]) && !has(&["chart", "graph", "history", "log ", "track", "list of", "website", "web site", "landing", "game", "quiz"])
}

/// The whole page, of one that is only boxes and a `work(v)`. None for any
/// other page, and for one that was put together before.
pub fn page(content: &str) -> Option<String> {
    let low = content.to_ascii_lowercase();
    let between = |from: &str, to: &str| {
        let a = low.find(from)?;
        let b = a + low[a..].find('>')? + 1;
        Some((a, b, b + low[b..].find(to)?))
    };
    let (form, _, end) = between("<form", "</form>")?;
    let (_, sum, sum_end) = between("<script", "</script>")?;
    let code = &content[sum..sum_end];
    let work = ["function work(", "function work (", "work = ", "work="].iter().any(|w| code.contains(w)) && (code.contains("return") || code.contains("=>"));
    // A doctype or a style around it changes nothing: only the boxes and the
    // sum are taken. A sum that draws by itself is a page of its own.
    if !work || ["document.", "localStorage", "querySelector", "addEventListener"].iter().any(|w| code.contains(w)) || low.contains("<canvas") || low.matches("<script").count() > 1 || low.matches("<form").count() > 1 {
        return None;
    }
    let title = between("<title", "</title>").or_else(|| between("<h1", "</h1>")).map_or("Calculator", |(_, a, b)| content[a..b].trim());
    let mut form = content[form..end + 7].to_string();
    // A button for what shows by itself.
    while let Some((a, b)) = form.find("<button").and_then(|a| Some((a, a + form[a..].find("</button>")? + 9))) {
        form.replace_range(a..b, "");
    }
    for br in ["<br>", "<br/>", "<br />"] {
        form = form.replace(br, "");
    }
    let (head, rest) = AROUND.split_once("\nFORM\n")?;
    let (mid, tail) = rest.split_once("\nSUM\n")?;
    Some(format!("{}\n{form}\n{mid}\n{}\n{tail}", head.replace("TITLE", title), code.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::localai_page as look;

    /// The example of the instructions, with its page around it.
    fn example() -> String {
        page(&HOW[HOW.find("<title>").unwrap()..]).unwrap()
    }

    #[test]
    fn boxes_and_a_sum_become_a_page() {
        let html = example();
        assert!(html.starts_with("<!DOCTYPE html>") && html.contains("<h1>Fuel cost</h1>") && html.contains("return ['$' +"));
        assert!(!html.contains("FORM") && !html.contains("SUM") && !html.contains("TITLE"));
        assert!(page(&html).is_none(), "once is enough");
        assert!(page("<h1>Bakery</h1><p>Open at 7</p>").is_none() && page("<form></form><script>draw()</script>").is_none());
        let t = page("<h1>Tip</h1><form><label>Bill <input name=\"b\"></label><button type=\"submit\">Calculate</button></form><script>const work = v => v.b * 0.2;</script>").unwrap();
        assert!(t.contains("<title>Tip</title>") && !t.contains("Calculate"));
        // A small model puts a whole page round it all the same.
        let t = page("<!DOCTYPE html><html><head><title>Tip</title><style>p{color:red}</style></head><body><h1>Tip</h1><form><label>Bill <input name=\"b\"></label></form><script>function work(v) { return v.b * 0.2; }</script></body></html>").unwrap();
        assert!(t.matches("<title>").count() == 1 && !t.contains("p{color:red}"));
        assert!(page("<form></form><script>function work(v) { document.title = 1; return 2; }</script>").is_none());
        assert!(asked_for("Make me a page to work out how much paint I need") && !asked_for("A page about my bakery") && !asked_for("A page to track how much I walk, with a chart"));
    }

    #[test]
    fn the_page_around_it_is_quiet_and_readable() {
        if !look::available() {
            return;
        }
        let l = look::look(&example(), look::Size::Screen).unwrap();
        assert!(l.problems.is_empty(), "{:?}", l.problems);
        if let Some(d) = std::env::var_os("LOOKS_DIR") {
            std::fs::write(std::path::Path::new(&d).join("sums.png"), &l.picture).unwrap();
        }
        // What is folded away isn't on top of what stands below it.
        let folds = example().replace("</details>", "<details><summary>Paint</summary><label>Coats <input name=\"c\" type=\"number\" value=\"2\"></label></details></details><details><summary>Trims</summary><label>Trim <input name=\"t\" type=\"number\" value=\"2\"></label></details>");
        let l = look::look(&folds, look::Size::Screen).unwrap();
        assert!(l.problems.is_empty(), "{:?}", l.problems);
        // Words that are half see-through on their page were never told.
        let pale = example().replace("color:var(--ink)", "color:var(--line)");
        let l = look::look(&pale, look::Size::Screen).unwrap();
        assert!(l.problems.iter().any(|p| p.contains("can hardly be read")), "{:?}", l.problems);
    }

    /// Real answers: each file of DISCOVERY_SUMS becomes a page in LOOKS_DIR.
    #[test]
    #[ignore = "needs answers and a browser"]
    fn real_answers_become_pages() {
        for (i, f) in std::env::var("DISCOVERY_SUMS").unwrap().split_whitespace().enumerate() {
            let html = page(&std::fs::read_to_string(f).unwrap()).expect("only boxes and a sum");
            let l = look::look(&html, look::Size::Screen).unwrap();
            eprintln!("{f}: {:?}", l.problems);
            let d = std::env::var_os("LOOKS_DIR").unwrap();
            std::fs::write(std::path::Path::new(&d).join(format!("sum-{i}.png")), &l.picture).unwrap();
        }
    }
}
