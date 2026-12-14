//! Arch's news, read before an update moves the package date forward.
//!
//! A few times a year Arch publishes a note that an update needs a step
//! done by hand ("… requires manual intervention"). DiscoveryOS answers the
//! package manager's questions for people, so such an update is not prepared
//! by itself: the update waits, shows the headline with a link, and goes
//! ahead when the person says so ('discovery update --anyway', or the button
//! in Ground Control).
//!
//! The choices made here, and why:
//!
//!  - The whole move waits, rather than a move to the day before the note.
//!    Arch's note and its packages do not always arrive on the same day, so
//!    "the day before" is not a line to trust, and a half-way version would
//!    only bring a few days of packages before waiting all the same. One
//!    plain state ("an update is waiting for your OK") is easier to live with.
//!  - A note about a program that is not on this computer does not hold
//!    anything (most are about servers: zabbix, dovecot, valkey).
//!  - Saying "update anyway" once settles that note for good: its link goes
//!    on a list, and it never holds an update again.
//!  - When the news cannot be read (offline, archlinux.org slow, an answer
//!    that is not the feed), updating carries on as if this check were not
//!    here. A new version that fails to start is given up by itself anyway.
//!  - A newer DiscoveryOS build (discovery upgrade) is never held: it comes
//!    with the packages left as they are, like an upgrade on a day the
//!    package archive does not answer (deploy::stage_update).
//!  - A held update never goes ahead by itself, however long it waits: a
//!    step that has to be done by hand does not stop needing it because time
//!    has passed. Instead the record keeps the day it started waiting, and
//!    after two weeks Ground Control and the desktop notice say so
//!    (2026-12-14).
//!  - A DiscoveryOS build can say it takes care of a note itself: the note's
//!    link goes in that build's "news" list in release.json. A system running
//!    that build, or upgrading to it, is then not held by the note. Nothing
//!    else counts as the person's OK (2026-12-14).

use crate::layout::{self, Layout};
use crate::util::{self, Day, Result};
use serde::{Deserialize, Serialize};

/// Arch's news as RSS: the ten newest notes.
pub const FEED: &str = "https://archlinux.org/feeds/news/";

/// One note from the feed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub title: String,
    pub link: String,
    /// The day it was published, as "2025-06-21".
    pub day: String,
    /// Its text without the HTML. Not kept in the record.
    #[serde(skip)]
    pub text: String,
}

impl Item {
    pub fn published(&self) -> Option<Day> {
        Day::parse(&self.day)
    }
    /// What the list of settled notes knows it by.
    fn key(&self) -> &str {
        if self.link.is_empty() {
            &self.title
        } else {
            &self.link
        }
    }
}

// ------------------------------------------------------------------ reading the feed

/// The text between `<name …>` and `</name>`, the first time it appears.
fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}");
    let mut from = 0;
    loop {
        let at = from + xml[from..].find(&open)?;
        let after = &xml[at + open.len()..];
        // "<link" must not match "<linkage>".
        if !after.starts_with(['>', ' ', '\t', '\n', '\r', '/']) {
            from = at + open.len();
            continue;
        }
        let gt = after.find('>')?;
        if after[..gt].ends_with('/') {
            return Some("");
        }
        let body = &after[gt + 1..];
        let end = body.find(&format!("</{name}>"))?;
        return Some(&body[..end]);
    }
}

/// `&amp;` and its kind as the characters they stand for.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let known = rest.find(';').filter(|end| *end <= 10).and_then(|end| {
            let name = &rest[1..end];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                _ => name
                    .strip_prefix("#x")
                    .or_else(|| name.strip_prefix("#X"))
                    .map(|h| u32::from_str_radix(h, 16).ok())
                    .unwrap_or_else(|| name.strip_prefix('#').and_then(|d| d.parse().ok()))
                    .and_then(char::from_u32),
            };
            c.map(|c| (c, end))
        });
        match known {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// What a field of the feed says: CDATA opened, entities read, in one line.
fn field(raw: &str) -> String {
    let raw = raw.trim();
    let s = match raw.strip_prefix("<![CDATA[").and_then(|r| r.strip_suffix("]]>")) {
        Some(inner) => inner.to_string(),
        None => unescape(raw),
    };
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// HTML as plain words.
fn without_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => {
                inside = false;
                out.push(' ');
            }
            c if !inside => out.push(c),
            _ => {}
        }
    }
    unescape(&out).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "Sat, 21 Jun 2025 23:09:08 +0000" (RFC 2822) as a day. Arch writes its
/// times in UTC, like the package archive names its days.
pub fn parse_date(s: &str) -> Option<Day> {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    // The weekday and its comma are optional.
    let s = s.rsplit_once(',').map(|(_, r)| r).unwrap_or(s);
    let mut p = s.split_whitespace();
    let d: u32 = p.next()?.parse().ok()?;
    let month = p.next()?.to_ascii_lowercase();
    let m = MONTHS.iter().position(|n| month.starts_with(n))? as u32 + 1;
    let y: i32 = p.next()?.parse().ok()?;
    // Two-digit years, as the older form of the standard allowed.
    let y = if y < 100 { y + 2000 } else { y };
    Day::parse(&format!("{y:04}-{m:02}-{d:02}"))
}

/// The notes in a feed. None when the text is not a news feed at all (an
/// error page, a hotel's sign-in page); notes without a readable date are
/// left out.
pub fn parse(xml: &str) -> Option<Vec<Item>> {
    if !xml.contains("<rss") || !xml.contains("<channel") {
        return None;
    }
    let mut items = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find("<item") {
        let body = &rest[at..];
        let Some(end) = body.find("</item>") else { break };
        let one = &body[..end];
        rest = &body[end + "</item>".len()..];
        let title = field(tag(one, "title").unwrap_or(""));
        let Some(day) = tag(one, "pubDate").and_then(|d| parse_date(&field(d))) else { continue };
        if title.is_empty() {
            continue;
        }
        let link = field(tag(one, "link").unwrap_or(""));
        // Only links to a web page are ever shown or opened.
        let link = if link.starts_with("https://") || link.starts_with("http://") { link } else { String::new() };
        items.push(Item { title, link, day: day.dash(), text: without_tags(&field(tag(one, "description").unwrap_or(""))) });
    }
    Some(items)
}

// ------------------------------------------------------------------ which notes matter

/// Whether a text asks for a step by hand. Arch's wording is "manual
/// intervention"; "no manual intervention is needed" is the opposite.
pub fn asks_for_hand(text: &str) -> bool {
    const WORDS: &str = "manual intervention";
    let t = text.to_lowercase();
    let mut from = 0;
    while let Some(at) = t[from..].find(WORDS).map(|i| i + from) {
        let end = at + WORDS.len();
        // The sentence around it, a few words either way.
        let before = &t[..at];
        let before = &before[before.rfind(['.', '!', '?', ';']).map(|i| i + 1).unwrap_or(0)..];
        let before: Vec<&str> = before.split_whitespace().rev().take(5).collect();
        let after = &t[end..];
        let after = &after[..after.find(['.', '!', '?', ';']).unwrap_or(after.len())];
        let after: Vec<&str> = after.split_whitespace().take(4).collect();
        let no = |w: &&str| matches!(w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\''), "no" | "not" | "without" | "never") || w.contains("n't");
        if !before.iter().any(no) && !after.iter().any(no) {
            return true;
        }
        from = end;
    }
    false
}

/// The package a headline is about, when it starts with one: "linux-firmware
/// >= 20250613 upgrade requires manual intervention", "openssh 9.8p1 …".
pub fn headline_package(title: &str) -> Option<String> {
    let mut words = title.split_whitespace();
    let name = words.next()?;
    let next = words.next()?;
    let versioned = matches!(next, ">=" | ">" | "=") || next.starts_with(|c: char| c.is_ascii_digit());
    let plain = name.len() > 1 && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '.' | '@'));
    (versioned && plain).then(|| name.to_lowercase())
}

/// Whether the package manager has `name` installed. None when `name` is not
/// a package it knows either way (a product name such as "Plasma").
fn installed(name: &str) -> Option<bool> {
    if util::run(&["pacman", "-Qq", "--", name]).ok()?.code == 0 {
        return Some(true);
    }
    (util::run(&["pacman", "-Si", "--", name]).ok()?.code == 0).then_some(false)
}

/// The notes that hold a move of the package date from `from` to `to`.
///
/// Both ends count: Arch's note may come a little before or after its
/// packages reach the archive, so a note from the very day the system is on
/// is taken to be still ahead.
pub fn holding(items: &[Item], from: Day, to: Day, passed: &[String], installed: &dyn Fn(&str) -> Option<bool>) -> Vec<Item> {
    items
        .iter()
        .filter(|i| i.published().map(|d| d >= from && d <= to).unwrap_or(false))
        .filter(|i| asks_for_hand(&i.title) || asks_for_hand(&i.text))
        .filter(|i| !passed.iter().any(|p| p == i.key()))
        // Only a package known to be absent lets a note go by.
        .filter(|i| headline_package(&i.title).and_then(|p| installed(&p)) != Some(false))
        .cloned()
        .collect()
}

// ------------------------------------------------------------------ the record

/// What is waiting and what was settled, in Discovery's own records.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// The notes an update is waiting on now. Ground Control and the desktop
    /// notice read them from here.
    #[serde(default)]
    pub held: Vec<Item>,
    /// Links of the notes the person chose to update past.
    #[serde(default)]
    pub passed: Vec<String>,
    /// The day the update started waiting ("2026-12-14"), empty when nothing waits.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub since: String,
}

/// After this many days of waiting, Ground Control and the notice remind.
pub const REMIND_AFTER_DAYS: i64 = 14;

/// Arch shows ten notes at a time; the list of settled ones need not grow forever.
const PASSED_KEPT: usize = 60;

impl Record {
    /// A missing or damaged record reads as empty: nothing held, nothing settled.
    pub fn load(l: &Layout) -> Record {
        util::read_opt(&l.news_file()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }
    pub fn save(&self, l: &Layout) -> Result<()> {
        // Readable by everyone: the notice and Ground Control run as the person.
        util::write_atomic(&l.news_file(), serde_json::to_string_pretty(self)?.as_bytes(), 0o644)
    }
    /// "Update anyway": these notes never hold an update again.
    pub fn pass(&mut self, items: &[Item]) {
        for i in items {
            if !self.passed.iter().any(|p| p == i.key()) {
                self.passed.push(i.key().to_string());
            }
        }
        let extra = self.passed.len().saturating_sub(PASSED_KEPT);
        self.passed.drain(..extra);
        self.held.clear();
        self.since.clear();
    }
    /// Keep `since` in step with `held`: set on the first day something
    /// waits, kept while it goes on waiting, cleared when nothing does.
    fn mark_since(&mut self, today: Day) {
        if self.held.is_empty() {
            self.since.clear();
        } else if Day::parse(&self.since).is_none() {
            self.since = today.dash();
        }
    }
}

// ------------------------------------------------------------------ asking

fn feed_url() -> Option<String> {
    match std::env::var("DISCOVERY_NEWS_URL") {
        Ok(u) if u.is_empty() || u == "off" => None,
        Ok(u) => Some(u),
        // On a scratch filesystem (the tests) the real feed is left alone.
        Err(_) => (!layout::scratch_mode()).then(|| FEED.to_string()),
    }
}

/// Arch's news as it is now. None when it cannot be had or read; fifteen
/// seconds at most, so a slow archlinux.org delays an update only that long.
pub fn fetch() -> Option<Vec<Item>> {
    let url = feed_url()?;
    let o = util::run(&["curl", "-fsSL", "--compressed", "--max-time", "15", "--max-filesize", "2000000", "--proto", "=https,file", &url]).ok()?;
    if o.code != 0 {
        return None;
    }
    parse(&o.out)
}

/// The decision for one update: the notes that hold a move from `from` to
/// `to` (none: go ahead), with the record brought up to date. With `anyway`
/// they are marked as settled instead and nothing holds.
///
/// `handled` are the notes a DiscoveryOS build says it takes care of (the
/// running build's and, for an upgrade, the new one's: see `handled_by`).
pub fn check(l: &Layout, from: Day, to: Day, anyway: bool, handled: &[String]) -> Vec<Item> {
    check_with(l, from, to, anyway, handled, &installed, today())
}

fn today() -> Day {
    Day::from_unix(util::now_unix())
}

/// The notes a build says it takes care of itself (release.json, each
/// build's "news" list), for every build in its history.
pub fn handled_by(r: &crate::release::Release) -> Vec<String> {
    r.history.iter().flat_map(|b| b.news.iter().cloned()).collect()
}

/// Whether a build's list covers this note (by its link, or its headline
/// when it has no link).
fn is_handled(i: &Item, handled: &[String]) -> bool {
    handled.iter().any(|h| !h.is_empty() && (h == i.key() || h == &i.title))
}

fn check_with(l: &Layout, from: Day, to: Day, anyway: bool, handled: &[String], installed: &dyn Fn(&str) -> Option<bool>, today: Day) -> Vec<Item> {
    let was = Record::load(l);
    if to <= from {
        // Nothing to move to (the system is already at that day, say after
        // 'update --latest' was held and the usual, later-arriving day is
        // behind it): nothing waits on a note either. Left in the record,
        // "Update anyway" would be offered with nothing it could do.
        if !was.held.is_empty() {
            if let Err(e) = (Record { held: Vec::new(), passed: was.passed, since: String::new() }).save(l) {
                util::log(&format!("update: the record of Arch's news could not be saved: {e}"));
            }
        }
        return Vec::new();
    }
    let mut rec = was.clone();
    let held = match fetch() {
        Some(items) => holding(&items, from, to, &rec.passed, installed),
        // The news cannot be read today. What an earlier look found still
        // stands; with nothing found earlier, updating carries on as ever.
        None => {
            util::log("update: Arch's news could not be read; carrying on without it");
            // Not asked for the words again: the record keeps no text, and
            // a note held for what its text said would slip through.
            rec.held.iter().filter(|i| i.published().map(|d| d >= from && d <= to).unwrap_or(false)).filter(|i| !rec.passed.iter().any(|p| p == i.key())).cloned().collect()
        }
    };
    // A note the build takes care of itself holds nothing.
    let (built_in, held): (Vec<Item>, Vec<Item>) = held.into_iter().partition(|i| is_handled(i, handled));
    if !built_in.is_empty() {
        util::log(&format!("update: DiscoveryOS takes care of Arch's note itself: {}", built_in.iter().map(|i| i.title.as_str()).collect::<Vec<_>>().join("; ")));
    }
    if anyway {
        rec.pass(&held);
    } else {
        // The record keeps the headline, link and day; the text is not needed again.
        rec.held = held.iter().map(|i| Item { text: String::new(), ..i.clone() }).collect();
        rec.mark_since(today);
    }
    if rec != was {
        if let Err(e) = rec.save(l) {
            util::log(&format!("update: the record of Arch's news could not be saved: {e}"));
        }
    }
    if anyway {
        if !held.is_empty() {
            util::log(&format!("update: going ahead past Arch's note, as asked: {}", held.iter().map(|i| i.title.as_str()).collect::<Vec<_>>().join("; ")));
        }
        return Vec::new();
    }
    held
}

/// Whether an update is waiting on a note right now (for showing only).
/// Notes the running build takes care of are left out (after an upgrade to
/// a build that handles one, before the next check has run).
pub fn waiting(l: &Layout) -> Vec<Item> {
    let handled = handled_by(&crate::release::Release::load());
    Record::load(l).held.into_iter().filter(|i| !is_handled(i, &handled)).collect()
}

/// How many whole days an update has waited for the person's OK, when one waits.
pub fn waiting_days(l: &Layout) -> Option<i64> {
    if waiting(l).is_empty() {
        return None;
    }
    let since = Day::parse(&Record::load(l).since)?;
    Some((today().to_days() - since.to_days()).max(0))
}

/// The reminder for an update that has waited a long time, in plain words
/// ("It has waited 3 weeks for your OK."), or None before two weeks.
pub fn reminder(days: i64) -> Option<String> {
    if days < REMIND_AFTER_DAYS {
        return None;
    }
    Some(format!("It has waited {} weeks for your OK. It will not go ahead by itself, because the step Arch asks for is still needed.", days / 7))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shaped like https://archlinux.org/feeds/news/ (RSS 2.0, the text as
    /// escaped HTML), with notes like the ones Arch really wrote.
    const FEED_XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:atom="http://www.w3.org/2005/Atom" xmlns:dc="http://purl.org/dc/elements/1.1/"><channel><title>Arch Linux: Recent news updates</title><link>https://archlinux.org/news/</link><description>The latest and greatest news from the Arch Linux distribution.</description><atom:link href="https://archlinux.org/feeds/news/" rel="self"/><language>en-us</language><lastBuildDate>Sat, 20 Dec 2025 03:12:10 +0000</lastBuildDate>
<item><title>NVIDIA 590 driver drops Pascal and lower support; main packages switch to Open Kernel Modules</title><link>https://archlinux.org/news/nvidia-590-driver-drops-pascal-support/</link><description>&lt;p&gt;With the update to driver version 590, the NVIDIA driver no longer supports Pascal (GTX 10xx) GPUs or older. We will replace the &lt;code&gt;nvidia&lt;/code&gt; package with &lt;code&gt;nvidia-open&lt;/code&gt;.&lt;/p&gt;
&lt;p&gt;Users of older cards will need to uninstall the official packages and install the legacy branch from the AUR.&lt;/p&gt;</description><dc:creator xmlns:dc="http://purl.org/dc/elements/1.1/">Peter Example</dc:creator><pubDate>Sat, 20 Dec 2025 03:12:10 +0000</pubDate><guid isPermaLink="false">tag:archlinux.org,2025-12-20:/news/nvidia-590-driver-drops-pascal-support/</guid></item>
<item><title>waydroid &gt;= 1.5.4-3 update may require manual intervention</title><link>https://archlinux.org/news/waydroid-154-3-update-may-require-manual-intervention/</link><description>&lt;p&gt;The &lt;code&gt;waydroid&lt;/code&gt; package prior to version &lt;code&gt;1.5.4-3&lt;/code&gt; (including aur/waydroid) creates Python byte-code files at runtime which were untracked by pacman.&lt;/p&gt;
&lt;p&gt;If the upgrade fails, remove them: &lt;code&gt;rm -r /usr/lib/waydroid/tools/__pycache__&lt;/code&gt;&lt;/p&gt;</description><pubDate>Wed, 15 Oct 2025 16:28:33 +0000</pubDate><guid isPermaLink="false">tag:archlinux.org,2025-10-15:/news/waydroid/</guid></item>
<item><title>zabbix &gt;= 7.4.1-2 may require manual intervention</title><link>https://archlinux.org/news/zabbix-741-2-may-require-manual-intervention/</link><description>&lt;p&gt;Starting with 7.4.1-2, the zabbix packages use one shared user account.&lt;/p&gt;</description><pubDate>Mon, 04 Aug 2025 17:38:01 +0000</pubDate><guid isPermaLink="false">tag:archlinux.org,2025-08-04:/news/zabbix/</guid></item>
<item><title>linux-firmware &gt;= 20250613.12fe085f-5 upgrade requires manual intervention</title><link>https://archlinux.org/news/linux-firmware-2025061312fe085f-5-upgrade-requires-manual-intervention/</link><description>&lt;p&gt;With &lt;code&gt;20250613.12fe085f-5&lt;/code&gt;, we split our firmware into several vendor-focused packages. &lt;code&gt;linux-firmware&lt;/code&gt; is now an empty package depending on our default set of firmware.&lt;/p&gt;
&lt;p&gt;Unfortunately, this coincided with upstream reorganizing the symlink layout of the NVIDIA firmware, resulting in a situation that Pacman cannot handle. When attempting to upgrade from &lt;code&gt;20250508.788aadc8-2&lt;/code&gt; or earlier, you will see errors about files that exist in the filesystem.&lt;/p&gt;
&lt;p&gt;To progress with the system upgrade, first remove &lt;code&gt;linux-firmware&lt;/code&gt;, then reinstall it as part of the upgrade:&lt;/p&gt;
&lt;pre&gt;&lt;code&gt;# pacman -Rdd linux-firmware
# pacman -Syu linux-firmware
&lt;/code&gt;&lt;/pre&gt;</description><pubDate>Sat, 21 Jun 2025 23:09:08 +0000</pubDate><guid isPermaLink="false">tag:archlinux.org,2025-06-21:/news/linux-firmware/</guid></item>
<item><title>Plasma 6.4.0 will need manual intervention if you are on X11</title><link>https://archlinux.org/news/plasma-640-will-need-manual-intervention-if-you-are-on-x11/</link><description><![CDATA[<p>On Plasma 6.4 the wayland session will be the only one installed when the user does not manually specify kwin-x11.</p>]]></description><pubDate>Fri, 20 Jun 2025 07:09:14 +0000</pubDate></item>
<item><title>Valkey to replace Redis in the [extra] Repository</title><link>https://archlinux.org/news/valkey-to-replace-redis-in-the-extra-repository/</link><description>&lt;p&gt;Valkey will replace Redis. Users are recommended to begin migrating; no manual intervention is needed until the redis package is dropped.&lt;/p&gt;</description><pubDate>Thu, 17 Apr 2025 12:20:19 +0000</pubDate></item>
<item><title>Cleaning up old repositories</title><link>https://archlinux.org/news/cleaning-up-old-repositories/</link><description>&lt;p&gt;On 2025-03-01 we will remove the old [community] repositories. If you still have them in &lt;code&gt;/etc/pacman.conf&lt;/code&gt;, manual intervention is required: remove those sections before upgrading.&lt;/p&gt;</description><pubDate>Sun, 16 Feb 2025 19:13:53 +0000</pubDate></item>
<item><title>A note with a date nobody can read</title><link>https://archlinux.org/news/odd/</link><description>requires manual intervention</description><pubDate>the day after tomorrow</pubDate></item>
</channel></rss>"#;

    fn day(s: &str) -> Day {
        Day::parse(s).unwrap()
    }
    fn unknown(_: &str) -> Option<bool> {
        None
    }
    fn titles(items: &[Item]) -> Vec<&str> {
        items.iter().map(|i| i.title.split_whitespace().next().unwrap()).collect()
    }

    #[test]
    fn reads_the_feed() {
        let items = parse(FEED_XML).unwrap();
        assert_eq!(items.len(), 7, "the note without a date is left out");
        assert_eq!(items[0].title, "NVIDIA 590 driver drops Pascal and lower support; main packages switch to Open Kernel Modules");
        assert_eq!(items[0].link, "https://archlinux.org/news/nvidia-590-driver-drops-pascal-support/");
        assert_eq!(items[0].day, "2025-12-20");
        assert!(items[0].text.starts_with("With the update to driver version 590, the NVIDIA driver no longer supports Pascal (GTX 10xx) GPUs"), "{}", items[0].text);
        // Entities in the headline, HTML in the text, CDATA.
        assert_eq!(items[3].title, "linux-firmware >= 20250613.12fe085f-5 upgrade requires manual intervention");
        assert!(items[3].text.contains("# pacman -Rdd linux-firmware # pacman -Syu linux-firmware"));
        assert!(!items[3].text.contains('<'));
        assert_eq!(items[4].text, "On Plasma 6.4 the wayland session will be the only one installed when the user does not manually specify kwin-x11.");
        // The channel's own title and link are not a note's.
        assert!(items.iter().all(|i| i.title != "Arch Linux: Recent news updates"));
    }

    #[test]
    fn dates() {
        assert_eq!(parse_date("Sat, 21 Jun 2025 23:09:08 +0000"), Some(day("2025-06-21")));
        assert_eq!(parse_date("1 Jan 2026 00:00:00 GMT"), Some(day("2026-01-01")));
        assert_eq!(parse_date("Mon, 04 August 2025 17:38:01 +0000"), Some(day("2025-08-04")));
        assert_eq!(parse_date("Tue, 03 Feb 26 10:00 +0000"), Some(day("2026-02-03")));
        assert_eq!(parse_date("31 Feb 2025 10:00:00 +0000"), None);
        assert_eq!(parse_date("2025-06-21T23:09:08Z"), None);
        assert_eq!(parse_date(""), None);
    }

    #[test]
    fn garbage_is_not_a_feed() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("<html><body><h1>Sign in to the hotel Wi-Fi</h1></body></html>"), None);
        assert_eq!(parse("{\"error\": \"rate limited\"}"), None);
        // A feed cut off half-way gives the whole notes it still holds.
        let cut = &FEED_XML[..FEED_XML.find("zabbix").unwrap()];
        assert_eq!(parse(cut).unwrap().len(), 2);
        assert_eq!(parse("<rss><channel></channel></rss>"), Some(Vec::new()));
        // Odd bytes around tags and entities do not trip it.
        assert_eq!(parse("<rss><channel><item><title>&bogus; & <b</title><pubDate>1 Jan 2026</pubDate></item><item><title>cut").unwrap().len(), 1);
        assert_eq!(unescape("a &amp;&lt; &#8217; &#x41; &nope; & é"), "a &< \u{2019} A &nope; & é");
    }

    #[test]
    fn links_are_web_pages_only() {
        let x = "<rss><channel><item><title>x requires manual intervention</title><link>javascript:alert(1)</link><pubDate>1 Jan 2026 00:00:00 +0000</pubDate></item></channel></rss>";
        assert_eq!(parse(x).unwrap()[0].link, "");
    }

    #[test]
    fn the_words_that_count() {
        assert!(asks_for_hand("linux-firmware >= 20250613.12fe085f-5 upgrade requires manual intervention"));
        assert!(asks_for_hand("Plasma 6.4.0 will need manual intervention if you are on X11"));
        assert!(asks_for_hand("Manual Intervention required for the openblas upgrade"));
        assert!(asks_for_hand("It works. If you still have them, manual intervention is required: remove those sections."));
        assert!(!asks_for_hand("NVIDIA 590 driver drops Pascal and lower support"));
        assert!(!asks_for_hand("Users are recommended to migrate; no manual intervention is needed until then."));
        assert!(!asks_for_hand("This update does not require manual intervention."));
        assert!(!asks_for_hand("Manual intervention is not required for most users."));
        assert!(!asks_for_hand("The upgrade goes through without manual intervention"));
        assert!(!asks_for_hand("This shouldn't need manual intervention."));
        // One calm sentence does not hide a real one.
        assert!(asks_for_hand("Most need no manual intervention. With an encrypted root, manual intervention is required."));
    }

    #[test]
    fn only_notes_between_the_two_days_hold() {
        let items = parse(FEED_XML).unwrap();
        let hold = |from: &str, to: &str| holding(&items, day(from), day(to), &[], &unknown);
        // The firmware note of 21 June and the Plasma one of the day before.
        assert_eq!(titles(&hold("2025-06-10", "2025-06-25")), ["linux-firmware", "Plasma"]);
        // The package date already past them: nothing holds.
        assert!(hold("2025-06-22", "2025-07-30").is_empty());
        // Not yet as far as the note: nothing holds either.
        assert!(hold("2025-06-01", "2025-06-19").is_empty());
        // Both ends count.
        assert_eq!(titles(&hold("2025-06-21", "2025-06-28")), ["linux-firmware"]);
        assert_eq!(titles(&hold("2025-06-14", "2025-06-20")), ["Plasma"]);
        // News without the words never holds, whatever the days: NVIDIA, Valkey ("no manual intervention").
        assert!(hold("2025-12-01", "2025-12-31").is_empty());
        assert!(hold("2025-04-01", "2025-04-30").is_empty());
        // The words in the text alone are enough.
        assert_eq!(titles(&hold("2025-02-01", "2025-02-28")), ["Cleaning"]);
        // A long gap gathers every one of them.
        assert_eq!(hold("2025-01-01", "2025-12-31").len(), 5);
    }

    #[test]
    fn a_program_that_is_not_here_holds_nothing() {
        assert_eq!(headline_package("zabbix >= 7.4.1-2 may require manual intervention").as_deref(), Some("zabbix"));
        assert_eq!(headline_package("openssh 9.8p1 needs manual intervention").as_deref(), Some("openssh"));
        assert_eq!(headline_package("Plasma 6.4.0 will need manual intervention if you are on X11").as_deref(), Some("plasma"));
        assert_eq!(headline_package("Critical rsync security release 3.4.0"), None);
        assert_eq!(headline_package("Cleaning up old repositories"), None);
        assert_eq!(headline_package(""), None);

        let items = parse(FEED_XML).unwrap();
        // zabbix: a package, not installed. waydroid: installed. "plasma" is no package name.
        let here = |p: &str| match p {
            "zabbix" => Some(false),
            "waydroid" | "linux-firmware" => Some(true),
            _ => None,
        };
        let held = holding(&items, day("2025-06-01"), day("2025-11-01"), &[], &here);
        assert_eq!(titles(&held), ["waydroid", "linux-firmware", "Plasma"]);
    }

    fn scratch(name: &str) -> Layout {
        let dir = std::env::temp_dir().join(format!("discovery-news-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Layout { top: dir.join("top"), esp: dir.join("efi"), state: dir.join("state"), logdir: dir.join("log"), run: dir.join("run") }
    }

    #[test]
    fn update_anyway_settles_a_note_for_good() {
        let l = scratch("anyway");
        let items = parse(FEED_XML).unwrap();
        let (from, to) = (day("2025-06-10"), day("2025-06-25"));
        assert_eq!(Record::load(&l), Record::default(), "no record yet reads as empty");

        let mut rec = Record::load(&l);
        rec.held = holding(&items, from, to, &rec.passed, &unknown);
        rec.save(&l).unwrap();
        let rec = Record::load(&l);
        assert_eq!(rec.held.len(), 2);
        assert_eq!(rec.held[0].title, "linux-firmware >= 20250613.12fe085f-5 upgrade requires manual intervention");
        assert_eq!(rec.held[0].day, "2025-06-21");
        assert_eq!(rec.held[0].text, "", "the text is not kept");
        assert_eq!(waiting(&l).len(), 2);

        // --anyway: both are settled, and nothing waits.
        let mut rec = rec;
        let held = rec.held.clone();
        rec.pass(&held);
        rec.pass(&held);
        rec.save(&l).unwrap();
        let rec = Record::load(&l);
        assert!(rec.held.is_empty());
        assert_eq!(rec.passed.len(), 2, "each once");
        assert!(holding(&items, from, to, &rec.passed, &unknown).is_empty(), "they never hold again");
        // A later note still does.
        assert_eq!(titles(&holding(&items, from, day("2025-10-20"), &rec.passed, &unknown)), ["waydroid", "zabbix"]);

        // A damaged record reads as empty instead of stopping updates.
        std::fs::write(l.news_file(), "{ not json").unwrap();
        assert_eq!(Record::load(&l), Record::default());
        let _ = std::fs::remove_dir_all(l.state.parent().unwrap());
    }

    #[test]
    fn the_list_of_settled_notes_stays_short() {
        let mut rec = Record::default();
        for n in 0..(PASSED_KEPT + 5) {
            rec.pass(&[Item { title: format!("note {n}"), link: format!("https://archlinux.org/news/{n}/"), day: "2026-01-01".into(), text: String::new() }]);
        }
        assert_eq!(rec.passed.len(), PASSED_KEPT);
        assert_eq!(rec.passed.last().unwrap(), &format!("https://archlinux.org/news/{}/", PASSED_KEPT + 4));
        // A note without a link is known by its headline.
        rec.pass(&[Item { title: "no link".into(), ..Item::default() }]);
        assert_eq!(rec.passed.last().unwrap(), "no link");
    }

    /// The whole decision, with the feed in a file (as when archlinux.org
    /// answers) and with nothing to read (offline).
    #[test]
    fn check_holds_waits_and_carries_on() {
        // Which packages the computer running the tests has does not matter here.
        let chk = |l: &Layout, from: Day, to: Day, anyway: bool| check_with(l, from, to, anyway, &[], &unknown, day("2026-12-14"));
        // One test for everything that sets DISCOVERY_NEWS_URL: tests run side by side.
        let l = scratch("check");
        let feed = l.state.parent().unwrap().join("feed.xml");
        std::fs::write(&feed, FEED_XML).unwrap();
        let (from, to) = (day("2025-06-18"), day("2025-06-25"));

        std::env::set_var("DISCOVERY_NEWS_URL", format!("file://{}", feed.display()));
        if !util::have("curl") {
            std::env::remove_var("DISCOVERY_NEWS_URL");
            return;
        }
        // Nothing to move: not even asked, nothing recorded.
        assert!(chk(&l, to, to, false).is_empty());
        assert!(!l.news_file().exists());
        // Held, and recorded for the notice and Ground Control.
        let held = chk(&l, from, to, false);
        assert_eq!(titles(&held), ["linux-firmware", "Plasma"]);
        assert_eq!(waiting(&l), Record::load(&l).held);
        assert_eq!(waiting(&l).len(), 2);

        // archlinux.org does not answer: what was found before still holds…
        std::env::set_var("DISCOVERY_NEWS_URL", format!("file://{}.gone", feed.display()));
        assert_eq!(chk(&l, from, to, false).len(), 2);
        // …but only for the days it is about.
        assert!(chk(&l, day("2025-06-22"), day("2025-06-30"), false).is_empty());
        assert!(waiting(&l).is_empty(), "past it: nothing waits any more");
        // A note held for the words in its text alone (the record keeps
        // only the headline) still holds when the feed cannot be read.
        let (f2, t2) = (day("2025-02-01"), day("2025-02-28"));
        std::env::set_var("DISCOVERY_NEWS_URL", format!("file://{}", feed.display()));
        assert_eq!(titles(&chk(&l, f2, t2, false)), ["Cleaning"]);
        std::env::set_var("DISCOVERY_NEWS_URL", format!("file://{}.gone", feed.display()));
        assert_eq!(titles(&chk(&l, f2, t2, false)), ["Cleaning"], "offline, it still waits");
        // Nothing to move to any more: nothing waits, so no "Update anyway" with nothing to do.
        assert!(chk(&l, t2, f2, false).is_empty());
        assert!(waiting(&l).is_empty());
        // With nothing found before, an unreadable feed holds nothing.
        assert!(chk(&l, from, to, false).is_empty());
        // The same for an answer that is not a feed.
        std::fs::write(&feed, "<html>Service unavailable</html>").unwrap();
        std::env::set_var("DISCOVERY_NEWS_URL", format!("file://{}", feed.display()));
        assert!(chk(&l, from, to, false).is_empty());
        // Switched off.
        std::env::set_var("DISCOVERY_NEWS_URL", "off");
        assert!(chk(&l, from, to, false).is_empty());

        // Back online: held again, then "update anyway".
        std::fs::write(&feed, FEED_XML).unwrap();
        std::env::set_var("DISCOVERY_NEWS_URL", format!("file://{}", feed.display()));
        assert_eq!(chk(&l, from, to, false).len(), 2);
        assert!(chk(&l, from, to, true).is_empty());
        let rec = Record::load(&l);
        assert!(rec.held.is_empty());
        assert_eq!(rec.passed.len(), 2);
        // From now on the weekly update goes ahead by itself.
        assert!(chk(&l, from, to, false).is_empty());
        // --anyway with nothing held changes nothing.
        let before = Record::load(&l);
        assert!(chk(&l, day("2025-12-01"), day("2025-12-25"), true).is_empty());
        assert_eq!(Record::load(&l), before);

        // A held update never goes ahead by itself: weeks later it still
        // waits, and the record knows since when (for the reminder).
        let l = scratch("since");
        let (from, to) = (day("2025-06-18"), day("2025-06-25"));
        let at = |l: &Layout, d: &str| check_with(l, from, to, false, &[], &unknown, day(d));
        assert_eq!(at(&l, "2026-12-01").len(), 2);
        assert_eq!(Record::load(&l).since, "2026-12-01");
        assert_eq!(at(&l, "2027-03-01").len(), 2, "months later it still waits");
        assert_eq!(Record::load(&l).since, "2026-12-01", "the first day is kept");
        assert!(check_with(&l, from, to, true, &[], &unknown, day("2027-03-02")).is_empty());
        assert_eq!(Record::load(&l).since, "", "settled: nothing waits");

        // A build that says it takes care of a note: that note holds nothing,
        // the other one still does, and nothing is marked as settled.
        let l = scratch("handled");
        let fw = "https://archlinux.org/news/linux-firmware-2025061312fe085f-5-upgrade-requires-manual-intervention/".to_string();
        let held = check_with(&l, from, to, false, std::slice::from_ref(&fw), &unknown, day("2026-12-14"));
        assert_eq!(titles(&held), ["Plasma"]);
        assert!(Record::load(&l).passed.is_empty(), "a build's word is not the person's OK");
        let both = [fw, "Plasma 6.4.0 will need manual intervention if you are on X11".to_string()];
        assert!(check_with(&l, from, to, false, &both, &unknown, day("2026-12-14")).is_empty());
        assert_eq!(Record::load(&l).since, "");
        // An empty entry in a build's list covers nothing.
        assert_eq!(check_with(&l, from, to, false, &[String::new()], &unknown, day("2026-12-14")).len(), 2);

        std::env::remove_var("DISCOVERY_NEWS_URL");
        let _ = std::fs::remove_dir_all(l.state.parent().unwrap());
    }

    #[test]
    fn a_long_wait_brings_a_reminder_not_an_update() {
        assert_eq!(reminder(0), None);
        assert_eq!(reminder(REMIND_AFTER_DAYS - 1), None);
        assert!(reminder(REMIND_AFTER_DAYS).unwrap().starts_with("It has waited 2 weeks"));
        assert!(reminder(60).unwrap().starts_with("It has waited 8 weeks"));
        assert!(reminder(60).unwrap().contains("will not go ahead by itself"));
    }

    #[test]
    fn builds_list_the_notes_they_take_care_of() {
        let r = crate::release::Release::parse(r#"{"version":"6","history":[{"version":"6","news":["https://archlinux.org/news/a/"]},{"version":"5.99"},{"version":"5","news":["https://archlinux.org/news/b/"]}]}"#).unwrap();
        assert_eq!(handled_by(&r), ["https://archlinux.org/news/a/", "https://archlinux.org/news/b/"]);
        // The shipped release.json reads, with or without a list.
        let shipped = crate::release::Release::parse(include_str!("../../../data/release.json")).unwrap();
        assert!(handled_by(&shipped).iter().all(|h| h.starts_with("https://archlinux.org/news/")));
    }
}
