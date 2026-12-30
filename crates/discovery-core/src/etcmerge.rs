//! Carry settings changed in the running system over to a freshly updated one.
//!
//! An update is prepared in a copy of the system. Between preparing it and
//! restarting, the person may still change settings in /etc (a new Wi-Fi
//! network, a new password). Just before the restart we compare three trees:
//!
//!   base  /etc as it was when the copy was made
//!   old   /etc of the running system now
//!   new   /etc of the updated copy (changed by the package manager)
//!
//! Whatever differs between base and old is the person's change, and it is
//! applied to new. If the update changed the same file, the person's version
//! wins and the update's version is kept next to it as `<name>.pacnew`, which
//! is the package manager's own convention.
//!
//! Running the merge twice gives the same result as running it once.

use crate::util::{self, Context, Result};
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Files that belong to one system version and must never be carried over.
const SKIP_EXACT: &[&str] = &[
    ".updated",
    ".pwd.lock",
    "ld.so.cache",
    "mtab",
    "os-release",
    "kernel/cmdline",
    "pacman.d/mirrorlist",
    "udev/hwdb.bin",
    "passwd-",
    "shadow-",
    "group-",
    "gshadow-",
    "subuid-",
    "subgid-",
];

const SKIP_PREFIX: &[&str] = &[
    "discovery/",
    "pacman.d/gnupg/",
    "ssl/certs/",
    "ca-certificates/extracted/",
    "mkinitcpio.d/",
    "mkinitcpio.conf.d/",
];

/// Account files are merged entry by entry, because an update may add system
/// accounts to the same file in which the person changed a password.
const KEYED: &[&str] = &["passwd", "shadow", "group", "gshadow", "subuid", "subgid"];

#[derive(Debug, Default)]
pub struct Report {
    pub copied: Vec<String>,
    pub deleted: Vec<String>,
    pub conflicts: Vec<String>,
    pub merged_accounts: Vec<String>,
    pub skipped: Vec<String>,
}

impl Report {
    pub fn is_empty(&self) -> bool {
        self.copied.is_empty() && self.deleted.is_empty() && self.conflicts.is_empty() && self.merged_accounts.is_empty()
    }
    pub fn summary(&self) -> String {
        format!(
            "{} carried over, {} removed, {} account files merged, {} kept alongside the update's version",
            self.copied.len(),
            self.deleted.len(),
            self.merged_accounts.len(),
            self.conflicts.len()
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    File,
    Link(PathBuf),
    Dir,
    Other,
}

#[derive(Debug, Clone)]
struct Node {
    kind: Kind,
    mode: u32,
    uid: u32,
    gid: u32,
    path: PathBuf,
}

fn node(path: &Path) -> Option<Node> {
    let m = fs::symlink_metadata(path).ok()?;
    let ft = m.file_type();
    let kind = if ft.is_symlink() {
        Kind::Link(fs::read_link(path).ok()?)
    } else if ft.is_dir() {
        Kind::Dir
    } else if ft.is_file() {
        Kind::File
    } else {
        Kind::Other
    };
    Some(Node { kind, mode: m.mode() & 0o7777, uid: m.uid(), gid: m.gid(), path: path.to_path_buf() })
}

fn same(a: &Option<Node>, b: &Option<Node>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            if a.kind != b.kind {
                return false;
            }
            match a.kind {
                // The mode of a symbolic link carries no meaning.
                Kind::Link(_) => a.uid == b.uid && a.gid == b.gid,
                Kind::File => {
                    a.mode == b.mode && a.uid == b.uid && a.gid == b.gid && util::same_bytes(&a.path, &b.path)
                }
                _ => a.mode == b.mode && a.uid == b.uid && a.gid == b.gid,
            }
        }
        _ => false,
    }
}

/// Switches the person sets in /etc/discovery. The rest of that folder
/// describes one system version (its number, its package date) and must not
/// travel, but these must: a switch flipped after an update was prepared
/// would otherwise flip back at the next start.
const PERSON_SET: &[&str] = &[
    "discovery/hotspot-updates", "discovery/power-saver", "discovery/read-write", "discovery/apparmor-off", "discovery/apparmor-enforce",
    "discovery/fast-mirror", "discovery/package-lists", "discovery/animations", "discovery/android-shares", "discovery/android-autostop-off",
];

fn skipped(rel: &str) -> bool {
    if PERSON_SET.contains(&rel) {
        return false;
    }
    SKIP_EXACT.contains(&rel) || SKIP_PREFIX.iter().any(|p| rel.starts_with(p)) || rel.ends_with(".pacnew")
}

fn walk(root: &Path, rel: &Path, out: &mut BTreeSet<String>) {
    let Ok(rd) = fs::read_dir(root.join(rel)) else { return };
    for e in rd.flatten() {
        let r = rel.join(e.file_name());
        let Some(s) = r.to_str().map(|s| s.to_string()) else { continue };
        let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
        out.insert(s);
        if is_dir {
            walk(root, &r, out);
        }
    }
}

/// Copy one file or symbolic link with all its attributes, replacing `dst` in one step.
fn copy_over(src: &Path, dst: &Path) -> Result<()> {
    let parent = dst.parent().ok_or("no parent directory")?;
    let tmp = parent.join(format!(
        ".{}.discovery-merge",
        dst.file_name().and_then(|n| n.to_str()).unwrap_or("x")
    ));
    let _ = fs::remove_file(&tmp);
    let res = util::run_ok(&["cp", "-a", "--reflink=auto", "-T", "--", util::path_str(src), util::path_str(&tmp)])
        .and_then(|_| fs::rename(&tmp, dst).ctx(format!("could not replace {}", dst.display())));
    if res.is_err() {
        // Half a copy (a full drive) is not left in the new version's settings.
        let _ = fs::remove_file(&tmp);
    }
    res
}

/// True when every folder on the way to `rel` inside `root` is a real folder
/// or is not there yet. Where one is a file, nothing can be put below it;
/// where one is a link, a change would land wherever the link leads, which
/// may be outside the version being prepared.
fn way_is_clear(root: &Path, rel: &str) -> bool {
    let mut p = root.to_path_buf();
    let mut parts: Vec<&str> = rel.split('/').collect();
    parts.pop();
    for part in parts {
        p.push(part);
        match fs::symlink_metadata(&p) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return false,
            Err(_) => return true,
        }
    }
    true
}

fn make_dir_like(src: &Node, dst: &Path) -> Result<()> {
    if !dst.exists() {
        fs::create_dir(dst).ctx(format!("could not create {}", dst.display()))?;
    }
    fs::set_permissions(dst, fs::Permissions::from_mode(src.mode))?;
    std::os::unix::fs::chown(dst, Some(src.uid), Some(src.gid))?;
    Ok(())
}

/// The folders on the way to `rel` that the update no longer has, made as
/// they are in the running system.
fn make_way(old: &Path, new: &Path, rel: &str) -> Result<()> {
    for (i, _) in rel.match_indices('/') {
        let dir = new.join(&rel[..i]);
        if fs::symlink_metadata(&dir).is_ok() {
            continue;
        }
        match node(&old.join(&rel[..i])).filter(|n| n.kind == Kind::Dir) {
            Some(like) => make_dir_like(&like, &dir)?,
            None => fs::create_dir(&dir).ctx(format!("could not create {}", dir.display()))?,
        }
    }
    Ok(())
}

pub fn merge_etc(base: &Path, old: &Path, new: &Path) -> Result<Report> {
    for d in [base, old, new] {
        if !d.is_dir() {
            return Err(util::Error(format!("{} is not a folder", d.display())));
        }
    }
    let mut report = Report::default();
    let mut all = BTreeSet::new();
    walk(base, Path::new(""), &mut all);
    walk(old, Path::new(""), &mut all);

    let mut deletions: Vec<String> = Vec::new();
    // Folders the person put a file or a link in the place of.
    let mut instead: Vec<(String, Node)> = Vec::new();

    for rel in &all {
        if skipped(rel) {
            continue;
        }
        let b = node(&base.join(rel));
        // Not through a link the person put in a folder's place: what is
        // behind it is not in /etc.
        let o = if way_is_clear(old, rel) { node(&old.join(rel)) } else { None };
        if same(&b, &o) {
            continue; // not changed by the person since the copy was made
        }
        // The update has a file or a link where this change needs a folder:
        // the change has no place to go, so the update's side is kept.
        if !way_is_clear(new, rel) {
            // (Something removed is not there either way.)
            if o.is_some() {
                report.skipped.push(rel.clone());
            }
            continue;
        }
        let n = node(&new.join(rel));

        if KEYED.contains(&rel.as_str()) {
            if let (Some(on), Some(nn)) = (&o, &n) {
                if on.kind == Kind::File && nn.kind == Kind::File {
                    // An account file that is not plain text (one odd byte in
                    // a name) cannot be merged entry by entry. It is carried
                    // over whole below, like any other file, instead of
                    // stopping the update from ever being switched to.
                    if let (Ok(old_txt), Ok(new_txt)) = (fs::read_to_string(&on.path), fs::read_to_string(&nn.path)) {
                        let base_txt = fs::read_to_string(base.join(rel)).unwrap_or_default();
                        // subuid and subgid may hold several ranges per name:
                        // there each whole line is an entry of its own.
                        let merged = if rel.starts_with("sub") { merge_lines(&base_txt, &old_txt, &new_txt) } else { merge_keyed(&base_txt, &old_txt, &new_txt) };
                        if merged != new_txt {
                            util::write_atomic(&nn.path, merged.as_bytes(), nn.mode)?;
                            std::os::unix::fs::chown(&nn.path, Some(nn.uid), Some(nn.gid))?;
                            report.merged_accounts.push(rel.clone());
                        }
                        continue;
                    }
                }
            }
        }

        match &o {
            None => {
                // Removed by the person. Only remove it from the update if the update left it alone.
                if n.is_some() && same(&n, &b) {
                    deletions.push(rel.clone());
                }
            }
            Some(on) => {
                if same(&o, &n) {
                    continue;
                }
                match on.kind {
                    Kind::Other => report.skipped.push(rel.clone()),
                    Kind::Dir => match &n {
                        // A folder now, where a file or a link was: the
                        // update's is kept only if it changed that too.
                        Some(nn) if nn.kind != Kind::Dir && !same(&n, &b) => report.skipped.push(rel.clone()),
                        _ => {
                            if n.as_ref().is_some_and(|nn| nn.kind != Kind::Dir) {
                                fs::remove_file(new.join(rel)).ctx(format!("could not replace /etc/{rel}"))?;
                            }
                            // The update may have dropped the folder it is in.
                            make_way(old, new, rel)?;
                            make_dir_like(on, &new.join(rel))?;
                            report.copied.push(format!("{rel}/"));
                        }
                    },
                    Kind::File | Kind::Link(_) => {
                        let target = new.join(rel);
                        if let Some(nn) = &n {
                            if nn.kind == Kind::Dir {
                                if b.as_ref().is_some_and(|b| b.kind == Kind::Dir) {
                                    // Once what was in the folder is gone.
                                    instead.push((rel.clone(), on.clone()));
                                } else {
                                    report.skipped.push(rel.clone());
                                }
                                continue;
                            }
                            // Both sides changed it: keep the update's version alongside.
                            if !same(&n, &b) && nn.kind == Kind::File {
                                let keep = PathBuf::from(format!("{}.pacnew", target.display()));
                                // A carry-over that is repeated (the switch
                                // did not finish last time) finds the
                                // person's earlier copy here, and the
                                // update's version already set aside: that
                                // one is kept, not overwritten.
                                if fs::symlink_metadata(&keep).is_err() {
                                    fs::rename(&target, &keep)?;
                                }
                                report.conflicts.push(rel.clone());
                            }
                        }
                        make_way(old, new, rel)?;
                        copy_over(&on.path, &target)?;
                        report.copied.push(rel.clone());
                    }
                }
            }
        }
    }

    // Children before parents.
    deletions.sort_by(|a, b| b.cmp(a));
    for rel in deletions {
        let target = new.join(&rel);
        let Some(n) = node(&target) else { continue };
        let done = if n.kind == Kind::Dir { fs::remove_dir(&target).is_ok() } else { fs::remove_file(&target).is_ok() };
        if done {
            report.deleted.push(rel);
        }
    }
    for (rel, on) in instead {
        let target = new.join(&rel);
        // Not empty: the update has something of its own in it, which stays.
        if fs::symlink_metadata(&target).is_ok_and(|m| m.is_dir()) && fs::remove_dir(&target).is_err() {
            report.skipped.push(rel);
            continue;
        }
        copy_over(&on.path, &target)?;
        report.copied.push(rel);
    }
    Ok(report)
}

fn key_of(line: &str) -> Option<&str> {
    let t = line.trim_end();
    if t.is_empty() || t.starts_with('#') {
        return None;
    }
    t.split(':').next().filter(|k| !k.is_empty())
}

/// A whole line as its own entry (comments and empty lines are not entries).
fn line_key(line: &str) -> Option<&str> {
    let t = line.trim_end();
    (!t.is_empty() && !t.starts_with('#')).then_some(t)
}

/// Three-way merge of files where every line stands for itself (subuid,
/// subgid: `name:start:count`, several per name): lines the person added are
/// added, lines the person removed are removed, the update's own stay.
pub fn merge_lines(base: &str, old: &str, new: &str) -> String {
    merge_by(base, old, new, line_key)
}

/// Three-way merge of files made of `name:...` lines (passwd, shadow, group...).
pub fn merge_keyed(base: &str, old: &str, new: &str) -> String {
    merge_by(base, old, new, key_of)
}

fn merge_by(base: &str, old: &str, new: &str, key_of: fn(&str) -> Option<&str>) -> String {
    let find = |text: &str, key: &str| -> Option<String> { text.lines().find(|l| key_of(l) == Some(key)).map(str::to_string) };
    let mut keys: Vec<&str> = Vec::new();
    for l in base.lines().chain(old.lines()) {
        if let Some(k) = key_of(l) {
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
    }
    let mut lines: Vec<String> = new.lines().map(|l| l.to_string()).collect();
    for k in keys {
        let b = find(base, k);
        let o = find(old, k);
        if b == o {
            continue; // unchanged by the person
        }
        let pos = lines.iter().position(|l| key_of(l) == Some(k));
        match (o, pos) {
            (Some(o), Some(i)) => lines[i] = o.to_string(),
            (Some(o), None) => lines.push(o.to_string()),
            (None, Some(i)) => {
                // Removed by the person; drop it unless the update changed that entry.
                if b.as_deref() == Some(lines[i].as_str()) {
                    lines.remove(i);
                }
            }
            (None, None) => {}
        }
    }
    let mut out = lines.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("discovery-etcmerge-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn put(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn get(root: &Path, rel: &str) -> Option<String> {
        fs::read_to_string(root.join(rel)).ok()
    }

    fn three(name: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
        let t = tmp(name);
        let (b, o, n) = (t.join("base"), t.join("old"), t.join("new"));
        for d in [&b, &o, &n] {
            fs::create_dir_all(d).unwrap();
        }
        (t, b, o, n)
    }

    #[test]
    fn keyed_merge_keeps_both_sides() {
        let base = "root:x:0:0::/root:/bin/bash\nal:x:1000:1000:Al:/home/al:/bin/bash\nold:x:1001:1001::/home/old:/bin/bash\n";
        // the person renamed themselves, added a user and removed one
        let old = "root:x:0:0::/root:/bin/bash\nal:x:1000:1000:Al S:/home/al:/bin/bash\nsam:x:1002:1002::/home/sam:/bin/bash\n";
        // the update added a system account
        let new = format!("{base}waydroid:x:970:970::/:/usr/bin/nologin\n");
        let m = merge_keyed(base, old, &new);
        assert!(m.contains("al:x:1000:1000:Al S:"));
        assert!(m.contains("sam:x:1002:1002"));
        assert!(m.contains("waydroid:x:970:970"));
        assert!(!m.contains("old:x:1001"));
        assert!(m.ends_with('\n'));
        // idempotent
        assert_eq!(merge_keyed(base, old, &m), m);
    }

    #[test]
    fn keyed_merge_password_change() {
        let base = "root:!:19000::::::\nal:$y$OLD:19000:0:99999:7:::\n";
        let old = "root:!:19000::::::\nal:$y$NEW:19500:0:99999:7:::\n";
        let new = "root:!:19000::::::\nal:$y$OLD:19000:0:99999:7:::\ncups:!*:19400::::::\n";
        let m = merge_keyed(base, old, new);
        assert!(m.contains("al:$y$NEW:19500"));
        assert!(!m.contains("$y$OLD"));
        assert!(m.contains("cups:!*"));
    }

    #[test]
    fn tree_merge() {
        let (t, b, o, n) = three("tree");
        for d in [&b, &o, &n] {
            put(d, "hostname", "allt\n");
            put(d, "pacman.conf", "[options]\n");
            put(d, "fstab", "# fstab\n");
            put(d, "gone.conf", "x\n");
            put(d, "NetworkManager/conf.d/a.conf", "a\n");
            put(d, "pacman.d/mirrorlist", "old date\n");
            put(d, "locale.conf", "LANG=en_US.UTF-8\n");
            put(d, "samba/smb.conf", "v1\n");
        }
        // The person: changed hostname, added a Wi-Fi network, removed a file, edited smb.conf
        put(&o, "hostname", "samdt\n");
        put(&o, "NetworkManager/system-connections/home.nmconnection", "secret\n");
        fs::remove_file(o.join("gone.conf")).unwrap();
        put(&o, "samba/smb.conf", "mine\n");
        put(&o, "pacman.d/mirrorlist", "tampered\n");
        symlink("/usr/share/zoneinfo/America/Denver", o.join("localtime")).unwrap();
        // The update: changed pacman.conf, the mirror date, smb.conf, and added a file
        put(&n, "pacman.conf", "[options]\nColor\n");
        put(&n, "pacman.d/mirrorlist", "new date\n");
        put(&n, "samba/smb.conf", "v2\n");
        put(&n, "newpkg.conf", "hello\n");

        let r = merge_etc(&b, &o, &n).unwrap();
        assert_eq!(get(&n, "hostname").as_deref(), Some("samdt\n"));
        assert_eq!(get(&n, "NetworkManager/system-connections/home.nmconnection").as_deref(), Some("secret\n"));
        assert!(!n.join("gone.conf").exists());
        assert_eq!(get(&n, "pacman.conf").as_deref(), Some("[options]\nColor\n"));
        assert_eq!(get(&n, "pacman.d/mirrorlist").as_deref(), Some("new date\n"));
        assert_eq!(get(&n, "newpkg.conf").as_deref(), Some("hello\n"));
        assert_eq!(get(&n, "samba/smb.conf").as_deref(), Some("mine\n"));
        assert_eq!(get(&n, "samba/smb.conf.pacnew").as_deref(), Some("v2\n"));
        assert_eq!(fs::read_link(n.join("localtime")).unwrap(), PathBuf::from("/usr/share/zoneinfo/America/Denver"));
        assert_eq!(r.conflicts, vec!["samba/smb.conf".to_string()]);
        assert!(r.deleted.contains(&"gone.conf".to_string()));

        // Second run changes nothing.
        let r2 = merge_etc(&b, &o, &n).unwrap();
        assert!(r2.is_empty(), "{r2:?}");
        assert_eq!(get(&n, "samba/smb.conf.pacnew").as_deref(), Some("v2\n"));
        let _ = fs::remove_dir_all(t);
    }

    #[test]
    fn deletion_respects_update_changes() {
        let (t, b, o, n) = three("del");
        for d in [&b, &o, &n] {
            put(d, "a.conf", "1\n");
            put(d, "dir/x", "1\n");
        }
        fs::remove_file(o.join("a.conf")).unwrap();
        fs::remove_dir_all(o.join("dir")).unwrap();
        put(&n, "a.conf", "2\n"); // update changed it, so it stays
        merge_etc(&b, &o, &n).unwrap();
        assert_eq!(get(&n, "a.conf").as_deref(), Some("2\n"));
        assert!(!n.join("dir").exists());
        let _ = fs::remove_dir_all(t);
    }

    #[test]
    fn mode_change_is_carried() {
        let (t, b, o, n) = three("mode");
        for d in [&b, &o, &n] {
            put(d, "secret", "s\n");
        }
        fs::set_permissions(o.join("secret"), fs::Permissions::from_mode(0o600)).unwrap();
        merge_etc(&b, &o, &n).unwrap();
        assert_eq!(fs::metadata(n.join("secret")).unwrap().mode() & 0o777, 0o600);
        let _ = fs::remove_dir_all(t);
    }

    #[test]
    fn account_file_that_is_not_text_is_carried_whole() {
        let (t, b, o, n) = three("bytes");
        let start = b"root:x:0:0::/root:/bin/bash\nguest:x:1000:1000:Guest:/home/guest:/bin/bash\n".to_vec();
        for d in [&b, &o, &n] {
            fs::write(d.join("passwd"), &start).unwrap();
        }
        // The person: a name with a letter in an old encoding. The update: a new system account.
        let mine = b"root:x:0:0::/root:/bin/bash\nguest:x:1000:1000:Guest \xe9:/home/guest:/bin/bash\n".to_vec();
        fs::write(o.join("passwd"), &mine).unwrap();
        fs::write(n.join("passwd"), [start.as_slice(), b"pkg:x:970:970::/:/usr/bin/nologin\n"].concat()).unwrap();
        let r = merge_etc(&b, &o, &n).expect("one odd byte must not stop the update");
        assert_eq!(fs::read(n.join("passwd")).unwrap(), mine);
        assert!(get(&n, "passwd.pacnew").unwrap().contains("pkg:x:970"), "the update's version is kept alongside");
        assert_eq!(r.conflicts, vec!["passwd".to_string()]);
        assert!(merge_etc(&b, &o, &n).unwrap().is_empty(), "a second run changes nothing");
        let _ = fs::remove_dir_all(t);
    }

    #[test]
    fn a_file_where_a_folder_is_needed_does_not_stop_the_merge() {
        let (t, b, o, n) = three("shape");
        for d in [&b, &o, &n] {
            put(d, "thing", "a file\n");
            put(d, "hostname", "one\n");
        }
        // The update has a new one of its own.
        put(&n, "thing", "a newer file\n");
        // The person turned the file into a folder, and changed something else too.
        fs::remove_file(o.join("thing")).unwrap();
        put(&o, "thing/inner.conf", "x\n");
        put(&o, "hostname", "two\n");
        let r = merge_etc(&b, &o, &n).expect("the rest is still carried over");
        assert_eq!(get(&n, "thing").as_deref(), Some("a newer file\n"), "the update's side is kept");
        assert_eq!(get(&n, "hostname").as_deref(), Some("two\n"));
        assert_eq!(r.skipped, vec!["thing".to_string(), "thing/inner.conf".to_string()]);
        let _ = fs::remove_dir_all(t);
    }

    #[test]
    fn a_folder_the_update_dropped_does_not_stop_the_merge() {
        let (t, b, o, n) = three("dropped");
        for d in [&b, &o] {
            put(d, "app/main.conf", "1\n");
        }
        fs::set_permissions(o.join("app"), fs::Permissions::from_mode(0o750)).unwrap();
        fs::set_permissions(b.join("app"), fs::Permissions::from_mode(0o750)).unwrap();
        // The update removed the program; the person added a folder to its settings.
        put(&o, "app/more/mine.conf", "2\n");
        for _ in 0..2 {
            merge_etc(&b, &o, &n).expect("this stopped the update from ever being switched to");
            assert_eq!(get(&n, "app/more/mine.conf").as_deref(), Some("2\n"));
            assert!(get(&n, "app/main.conf").is_none(), "what the update dropped stays gone");
            assert_eq!(fs::metadata(n.join("app")).unwrap().mode() & 0o777, 0o750);
        }
        let _ = fs::remove_dir_all(t);
    }

    #[test]
    fn a_file_or_folder_put_in_the_others_place_is_carried_over() {
        let (t, b, o, n) = three("place");
        for d in [&b, &o, &n] {
            put(d, "web/site.conf", "1\n");
            put(d, "db/main.conf", "1\n");
            put(d, "hosts.d", "one file\n");
        }
        // The settings of two programs moved elsewhere, with a link left in
        // their place, and one file became a folder of several.
        let moved = t.join("moved");
        put(&moved, "site.conf", "1\n");
        for f in ["web", "db"] {
            fs::remove_dir_all(o.join(f)).unwrap();
            symlink(&moved, o.join(f)).unwrap();
        }
        fs::remove_file(o.join("hosts.d")).unwrap();
        put(&o, "hosts.d/home", "mine\n");
        // The update brought something new in one of them.
        put(&n, "db/new.conf", "2\n");
        for _ in 0..2 {
            let r = merge_etc(&b, &o, &n).unwrap();
            assert_eq!(fs::read_link(n.join("web")).unwrap(), moved);
            assert_eq!(get(&n, "hosts.d/home").as_deref(), Some("mine\n"));
            assert_eq!(get(&n, "db/new.conf").as_deref(), Some("2\n"), "the update's own stays");
            assert_eq!(r.skipped, vec!["db".to_string()]);
        }
        assert_eq!(get(&moved, "site.conf").as_deref(), Some("1\n"));
        let _ = fs::remove_dir_all(t);
    }

    #[test]
    fn changes_never_follow_a_link_out_of_the_new_version() {
        let (t, b, o, n) = three("link");
        for d in [&b, &o] {
            put(d, "app/a.conf", "1\n");
            put(d, "app/b.conf", "1\n");
        }
        // The update replaced the folder by a link to a folder somewhere else.
        let outside = t.join("outside");
        put(&outside, "a.conf", "1\n");
        put(&outside, "b.conf", "1\n");
        symlink(&outside, n.join("app")).unwrap();
        // The person changed one file in the folder, removed another and added a folder.
        put(&o, "app/a.conf", "2\n");
        fs::remove_file(o.join("app/b.conf")).unwrap();
        put(&o, "app/more/c.conf", "3\n");
        let r = merge_etc(&b, &o, &n).unwrap();
        assert_eq!(get(&outside, "a.conf").as_deref(), Some("1\n"));
        assert_eq!(get(&outside, "b.conf").as_deref(), Some("1\n"));
        assert!(!outside.join("more").exists());
        assert!(r.copied.is_empty() && r.deleted.is_empty(), "{r:?}");
        let _ = fs::remove_dir_all(t);
    }

    #[test]
    fn a_copy_that_fails_leaves_nothing_behind() {
        let t = tmp("halfcopy");
        put(&t, "src.conf", "mine\n");
        // A folder that is not empty cannot be replaced by a file.
        put(&t, "dst.conf/inner", "x\n");
        assert!(copy_over(&t.join("src.conf"), &t.join("dst.conf")).is_err());
        assert!(!t.join(".dst.conf.discovery-merge").exists(), "the temporary copy is removed");
        assert!(copy_over(&t.join("src.conf"), &t.join("new.conf")).is_ok());
        assert_eq!(get(&t, "new.conf").as_deref(), Some("mine\n"));
        let _ = fs::remove_dir_all(t);
    }

    #[test]
    fn accounts_in_tree() {
        let (t, b, o, n) = three("acct");
        for d in [&b, &o, &n] {
            put(d, "shadow", "root:!:1::::::\nal:OLD:1::::::\n");
        }
        put(&o, "shadow", "root:!:1::::::\nal:NEW:2::::::\n");
        put(&n, "shadow", "root:!:1::::::\nal:OLD:1::::::\npkg:!*:3::::::\n");
        fs::set_permissions(n.join("shadow"), fs::Permissions::from_mode(0o600)).unwrap();
        let r = merge_etc(&b, &o, &n).unwrap();
        assert_eq!(get(&n, "shadow").as_deref(), Some("root:!:1::::::\nal:NEW:2::::::\npkg:!*:3::::::\n"));
        assert_eq!(fs::metadata(n.join("shadow")).unwrap().mode() & 0o777, 0o600);
        assert_eq!(r.merged_accounts, vec!["shadow".to_string()]);
        assert!(!n.join("shadow.pacnew").exists());
        let _ = fs::remove_dir_all(t);
    }
    #[test]
    fn extra_id_ranges_are_carried_over() {
        // Two ranges for one name: the second one the person added must not be lost.
        let base = "guest:100000:65536\n";
        let old = "guest:100000:65536\nguest:300000:1000\n";
        let new = "guest:100000:65536\nbuilder:200000:65536\n";
        let m = merge_lines(base, old, new);
        assert_eq!(m, "guest:100000:65536\nbuilder:200000:65536\nguest:300000:1000\n");
        assert_eq!(merge_lines(base, old, &m), m, "the same again changes nothing");
        // A range the person removed goes, unless the update changed it.
        assert_eq!(merge_lines("a:1:1\nb:2:2\n", "a:1:1\n", "a:1:1\nb:2:2\n"), "a:1:1\n");
    }

    #[test]
    fn a_repeated_carry_over_keeps_the_updates_version_aside() {
        let d = tmp("repeat");
        let (b, o, n) = (d.join("base"), d.join("old"), d.join("new"));
        put(&b, "conf", "as shipped\n");
        put(&o, "conf", "mine\n");
        put(&n, "conf", "the update's\n");
        let r = merge_etc(&b, &o, &n).unwrap();
        assert_eq!(r.conflicts, vec!["conf".to_string()]);
        assert_eq!(fs::read_to_string(n.join("conf.pacnew")).unwrap(), "the update's\n");
        // The switch did not finish; the person changes the file again and it is carried over once more.
        put(&o, "conf", "mine, changed again\n");
        merge_etc(&b, &o, &n).unwrap();
        assert_eq!(fs::read_to_string(n.join("conf")).unwrap(), "mine, changed again\n");
        assert_eq!(fs::read_to_string(n.join("conf.pacnew")).unwrap(), "the update's\n", "still the update's version");
    }

}
