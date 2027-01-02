//! "What does the --moonbeam option of rsync do?": the manual on this
//! computer knows, and a small model only thinks it does. What the manual
//! says, or that it has no such option, goes with the question.
use crate::util;
use std::path::Path;

/// An option and the program it is asked about, both in the question's words.
/// "git commit --amend" has its manual under git-commit.
fn asked(text: &str) -> Option<(Vec<String>, String)> {
    if text.len() > 400 {
        return None;
    }
    let w: Vec<&str> = text.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '-')).map(|w| w.trim_end_matches('-')).filter(|w| !w.is_empty()).collect();
    let at = w.iter().position(|w| is_option(w))?;
    let option = w[at].split('=').next().unwrap_or(w[at]).to_string();
    let named = |s: &str| !s.is_empty() && s.len() < 40 && !s.starts_with('-') && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.' | '+'));
    const PLAIN: [&str; 30] = ["the", "a", "an", "does", "do", "is", "what", "what's", "which", "who", "of", "in", "for", "with", "option", "flag", "switch", "command", "using", "use", "and", "or", "me", "about", "it", "can", "this", "that", "time", "test"];
    let mut programs = Vec::new();
    // "tar --exclude", "git commit --amend", "rsync -a --delete"
    let before: Vec<&str> = w[..at].iter().rev().skip_while(|w| w.starts_with('-')).take(2).copied().collect();
    if let [sub, main] = before[..] {
        if [sub, main].iter().all(|w| named(w) && !PLAIN.contains(w)) {
            programs.push(format!("{main}-{sub}"));
        }
    }
    // "the --delete option of rsync", "--delete in rsync"
    let after = w[at + 1..].iter().take(8).collect::<Vec<_>>();
    for (i, x) in after.iter().enumerate() {
        if ["of", "in", "for", "to", "with", "from"].contains(&x.to_lowercase().as_str()) {
            programs.extend(after.get(i + 1).filter(|p| !["the", "a", "my"].contains(*p)).or(after.get(i + 2)).map(|p| p.to_string()));
        }
    }
    programs.extend(before.iter().map(|p| p.to_string()));
    // "For rsync, what does --delete do?"
    programs.extend(w[..at].windows(2).filter(|p| ["of", "in", "for", "with"].contains(&p[0].to_lowercase().as_str())).map(|p| p[1].to_string()));
    programs.retain(|p| named(p) && !PLAIN.contains(&p.as_str()));
    (!programs.is_empty()).then_some((programs, option))
}

fn is_option(w: &str) -> bool {
    let name = w.split('=').next().unwrap_or(w);
    match name.strip_prefix("--") {
        Some(n) => n.len() > 1 && n.starts_with(|c: char| c.is_ascii_alphabetic()) && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
        None => name.strip_prefix('-').is_some_and(|n| n.len() == 1 && n.chars().all(|c| c.is_ascii_alphabetic())),
    }
}

/// What a manual says under an option: the lines from its name to the next.
fn under(manual: &str, option: &str) -> String {
    let indent = |l: &str| l.len() - l.trim_start().len();
    let heads = |l: &str| {
        let t = l.trim_start();
        // The names come first, then two spaces and the words.
        t.starts_with('-') && t.split("  ").next().unwrap_or(t).split(|c: char| c.is_whitespace() || matches!(c, ',' | '=' | '[' | '/')).any(|x| x == option)
    };
    let lines: Vec<&str> = manual.lines().collect();
    let mut found: Vec<String> = Vec::new();
    for (i, l) in lines.iter().enumerate().filter(|(_, l)| heads(l)) {
        let mut s = l.trim().to_string();
        for n in lines[i + 1..].iter().take(14) {
            if !n.trim().is_empty() && (indent(n) < indent(l) || indent(n) == indent(l) && n.trim_start().starts_with('-')) {
                break;
            }
            s.push(' ');
            s.push_str(n.trim());
        }
        found.push(s.split_whitespace().collect::<Vec<_>>().join(" "));
    }
    // A list at the top has it in a few words, and its own part says it all.
    found.sort_by_key(|f| std::cmp::Reverse(f.len()));
    found.first().map(|f| f.chars().take(900).collect()).unwrap_or_default()
}

fn fact(program: &str, option: &str, manual: &str) -> Option<String> {
    if !["SYNOPSIS", "OPTIONS"].iter().any(|h| manual.lines().any(|l| l.trim_end() == *h)) {
        return None;
    }
    let program = program.replace("git-", "git ");
    let says = under(manual, option);
    if !says.is_empty() {
        return Some(format!("(From the app, not the person: the manual of {program} on this computer says: \u{201c}{says}\u{201d}. Go by that.)"));
    }
    // Written another way somewhere ("--[no-]edit"), or only told of in
    // passing: nothing is said about it then.
    let bare = option.trim_start_matches('-').trim_start_matches("no-");
    let other = option.len() < 4 || manual.contains(option) || manual.contains(&format!("]{bare}")) || manual.contains(&format!("--{bare}"));
    (!other).then(|| format!("(From the app, not the person: the manual of {program} on this computer has no option {option}. Say that first. Don't guess what it might do; you may name an option that does exist if it's plain what they are after.)"))
}

/// The line that goes with a question about a program's option.
pub fn beside(text: &str) -> Option<String> {
    let (programs, option) = asked(text)?;
    if !Path::new("/usr/bin/man").exists() {
        return None;
    }
    programs.iter().find_map(|p| {
        let o = util::run_env(&["timeout", "5", "man", "-P", "cat", "--", p], &[("MANWIDTH", "100"), ("LC_ALL", "C.UTF-8"), ("MAN_KEEP_FORMATTING", "")], None).ok().filter(|o| o.code == 0)?;
        fact(p, &option, &o.out)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_option_is_looked_up_in_the_manual() {
        let first = |t: &str| asked(t).map(|(p, o)| (p[0].clone(), o));
        let is = |p: &str, o: &str| Some((p.to_string(), o.to_string()));
        assert_eq!(first("What does the --moonbeam option of rsync do?"), is("rsync", "--moonbeam"));
        assert_eq!(first("What does `git commit --amend` do?"), is("git-commit", "--amend"));
        assert_eq!(first("what is -z in tar"), is("tar", "-z"));
        assert_eq!(asked("What does tar --exclude=foo do").unwrap().1, "--exclude");
        assert!(asked("What does tar --exclude do").unwrap().0.contains(&"tar".to_string()));
        for no in ["Who wrote Middlemarch?", "It was late -- too late, I think", "a well-known thing", "Is 5 - 3 two?", "What does --delete do?"] {
            assert_eq!(first(no), None, "{no}");
        }
        let m = "NAME\n       rsync - copy\n\nSYNOPSIS\n       rsync SRC DEST\n\nOPTIONS\n       --archive, -a            archive mode\n       --delete                 delete extraneous files\n       --[no-]edit              edit\n\n       --delete\n              This tells rsync to delete files from the receiving side\n              that aren't on the sending side.\n\n       --delete-before\n              Before the transfer.\n";
        let d = fact("rsync", "--delete", m).unwrap();
        assert!(d.contains("aren't on the sending side") && !d.contains("Before the transfer"), "{d}");
        assert!(fact("rsync", "-a", m).unwrap().contains("archive mode"));
        assert!(fact("rsync", "--moonbeam", m).unwrap().contains("has no option --moonbeam"));
        assert_eq!(fact("rsync", "--no-edit", m), None, "written another way");
        assert_eq!(fact("rsync", "--moonbeam", "This system has been minimized."), None);
    }
}
