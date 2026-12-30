//! A second look at the few commands that can end a computer's day (build 5.28).
//!
//! Typed in a terminal, `dd`, `mkfs`, `wipefs` and friends aimed at the drive
//! this computer starts from, or `rm -r`, `chmod -R` and `chown -R` aimed at
//! a whole system folder, are stopped before they run, with one line on why.
//! Putting the word `really` in front runs them anyway.
//!
//! This catches mistakes, not intent: it only looks at commands typed into
//! an interactive terminal (the functions in /usr/share/discovery/bashrc ask
//! `discovery careful`), never at scripts or other programs.

use std::path::{Component, Path, PathBuf};

/// The drives and partitions the system needs, by their /dev names.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drives {
    /// Whole drives ("/dev/nvme0n1").
    pub disks: Vec<String>,
    /// The system's own partitions and the unlocked drive ("/dev/nvme0n1p2", "/dev/dm-0").
    pub parts: Vec<String>,
}

fn sys_name(dev: &str) -> Option<String> {
    let real = std::fs::canonicalize(dev).ok()?;
    real.strip_prefix("/dev").ok().map(|p| p.to_string_lossy().replace('/', "!"))
}

fn add_with_parents(name: &str, d: &mut Drives, depth: u8) {
    if depth > 8 {
        return;
    }
    let sys = PathBuf::from(format!("/sys/class/block/{name}"));
    let Ok(real) = std::fs::canonicalize(&sys) else {
        return;
    };
    let dev = format!("/dev/{}", name.replace('!', "/"));
    if real.join("partition").exists() {
        if !d.parts.contains(&dev) {
            d.parts.push(dev);
        }
        if let Some(parent) = real.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()) {
            add_with_parents(parent, d, depth + 1);
        }
        return;
    }
    let slaves: Vec<String> = std::fs::read_dir(real.join("slaves")).map(|r| r.flatten().filter_map(|e| e.file_name().into_string().ok()).collect()).unwrap_or_default();
    if slaves.is_empty() {
        if !d.disks.contains(&dev) {
            d.disks.push(dev);
        }
    } else {
        // An unlocked or combined device: it counts, and so does what is under it.
        if !d.parts.contains(&dev) {
            d.parts.push(dev);
        }
        for s in slaves {
            add_with_parents(&s, d, depth + 1);
        }
    }
}

/// The device a mount point comes from, read from /proc/self/mountinfo text.
pub fn mount_source(mountinfo: &str, at: &str) -> Option<String> {
    mountinfo
        .lines()
        .filter_map(|l| {
            let (left, right) = l.split_once(" - ")?;
            let f: Vec<&str> = left.split(' ').collect();
            let r: Vec<&str> = right.split(' ').collect();
            (f.len() > 4 && f[4] == at && r.len() > 1).then(|| r[1].to_string())
        })
        .last()
}

/// The drives under "/" and under the startup partition.
pub fn system_drives(esp: &Path) -> Drives {
    let mut d = Drives::default();
    let info = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    for at in ["/", esp.to_str().unwrap_or("/efi")] {
        if let Some(name) = mount_source(&info, at).filter(|s| s.starts_with("/dev/")).and_then(|s| sys_name(&s)) {
            add_with_parents(&name, &mut d, 0);
        }
    }
    d
}

/// A path as typed, made absolute and tidied without touching the disk.
pub fn tidy(arg: &str, cwd: &Path) -> String {
    let p = if arg.starts_with('/') { PathBuf::from(arg) } else { cwd.join(arg) };
    let mut out: Vec<String> = Vec::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(s) => out.push(s.to_string_lossy().to_string()),
            _ => {}
        }
    }
    format!("/{}", out.join("/"))
}

/// Folders the system cannot do without. `rm -r`, `chmod -R` and `chown -R`
/// on one of them (not on something inside) is almost never meant.
pub fn system_folder(path: &str) -> bool {
    const EXACT: &[&str] = &[
        "/", "/home", "/etc", "/usr", "/var", "/efi", "/boot", "/root", "/etc/pam.d", "/bin", "/sbin", "/lib", "/lib64", "/usr/bin", "/usr/lib", "/usr/lib32", "/usr/lib64", "/usr/share", "/usr/local", "/usr/include",
        "/var/lib", "/var/lib/discovery", "/var/lib/pacman", "/var/lib/flatpak", "/efi/EFI", "/efi/EFI/Linux", "/efi/EFI/systemd", "/efi/EFI/BOOT", "/efi/loader", "/run/discovery/top",
    ];
    if EXACT.contains(&path) {
        return true;
    }
    // The whole drive as Discovery mounts it: @home, @sys, each version.
    if let Some(rest) = path.strip_prefix("/run/discovery/top/") {
        let parts: Vec<&str> = rest.split('/').collect();
        return parts.len() == 1 || (parts.len() == 2 && parts[0] == "@sys");
    }
    false
}

/// A whole home folder ("/home/al").
fn home_folder(path: &str, home: &str) -> bool {
    path == home.trim_end_matches('/') || path.strip_prefix("/home/").map(|r| !r.is_empty() && !r.contains('/')).unwrap_or(false)
}

fn base(cmd: &str) -> &str {
    cmd.rsplit('/').next().unwrap_or(cmd)
}

/// In a word of one-letter options ("-vt", "-tDIR", "-Eu"), the first letter
/// that takes a value, and whether that value is the next word (true) or
/// the rest of this one.
fn short_value(word: &str, takes: &[char]) -> Option<(char, bool)> {
    let s = word.strip_prefix('-').filter(|s| !s.starts_with('-'))?;
    let (at, c) = s.char_indices().find(|(_, c)| takes.contains(c))?;
    Some((c, at + c.len_utf8() == s.len()))
}

/// Take away what stands in front of the real command: sudo and its options,
/// env and its assignments, nice, time and the like.
pub fn unwrap_command(argv: &[String]) -> &[String] {
    let mut a = argv;
    loop {
        let Some(first) = a.first() else {
            return a;
        };
        let takes_value: &[&str] = match base(first) {
            "sudo" | "doas" => &["-u", "-g", "-h", "-p", "-C", "-D", "-R", "-T", "-U", "-r", "-t", "--user", "--group", "--host", "--prompt", "--chdir", "--chroot"],
            "env" => &["-u", "--unset", "-C", "--chdir"],
            "nice" => &["-n", "--adjustment"],
            "ionice" => &["-c", "-n", "-p", "--class", "--classdata"],
            "time" | "command" | "exec" | "nohup" | "pkexec" | "really" | "builtin" => &[],
            _ => return a,
        };
        // `env A=1 cmd`, and sudo's own `sudo A=1 cmd`.
        let is_env = matches!(base(first), "env" | "sudo");
        // The one-letter ones, for when they are written together: `sudo -Eu root`.
        let letters: Vec<char> = takes_value.iter().filter(|t| t.len() == 2).filter_map(|t| t.chars().nth(1)).collect();
        a = &a[1..];
        while let Some(w) = a.first() {
            if w == "--" {
                a = &a[1..];
                break;
            }
            if takes_value.contains(&w.as_str()) || matches!(short_value(w, &letters), Some((_, true))) {
                a = &a[a.len().min(2)..];
            } else if w.starts_with('-') || (is_env && w.contains('=')) {
                a = &a[1..];
            } else {
                break;
            }
        }
    }
}

/// One of these options is there. A long one may be cut short, as the
/// commands themselves read it ("--recurs").
fn has_flag(args: &[String], short: &[char], long: &[&str]) -> bool {
    args.iter().take_while(|a| a.as_str() != "--").any(|a| {
        if let Some(l) = a.strip_prefix("--") {
            let name = l.split('=').next().unwrap_or(l);
            !name.is_empty() && long.iter().any(|x| x.starts_with(name))
        } else if let Some(s) = a.strip_prefix('-') {
            !s.is_empty() && s.chars().any(|c| short.contains(&c))
        } else {
            false
        }
    })
}

/// What the check needs to know about the computer.
pub struct Scene<'a> {
    pub drives: &'a Drives,
    pub home: &'a str,
    pub cwd: &'a Path,
    /// What is in the home folder (not the hidden entries), for `rm -r ~/*`.
    pub home_entries: &'a [String],
    /// Turns a typed device into its real /dev name (follows links such as
    /// /dev/disk/by-label/…). None when it is not there.
    pub real_dev: &'a dyn Fn(&str) -> Option<String>,
}

impl Scene<'_> {
    /// Why this device must not be written to, if it is one of the system's.
    fn device_reason(&self, arg: &str) -> Option<String> {
        let abs = tidy(arg, self.cwd);
        if !abs.starts_with("/dev/") {
            return None;
        }
        let real = (self.real_dev)(&abs).unwrap_or(abs);
        if self.drives.disks.contains(&real) {
            Some(format!("{arg} is the drive this computer starts from"))
        } else if self.drives.parts.contains(&real) {
            Some(format!("{arg} holds DiscoveryOS and your files"))
        } else {
            None
        }
    }
    fn whole_disk(&self, arg: &str) -> bool {
        let abs = tidy(arg, self.cwd);
        let real = (self.real_dev)(&abs).unwrap_or(abs);
        self.drives.disks.contains(&real)
    }
}

fn plain_args(args: &[String]) -> impl Iterator<Item = &String> {
    args.iter().filter(|a| !a.starts_with('-'))
}

/// One simple command. Some(reason) when it should not run without `really`.
fn check_one(argv: &[String], s: &Scene) -> Option<String> {
    let argv = unwrap_command(argv);
    let (cmd, args) = (base(argv.first()?), &argv[1..]);
    // A shell given its commands as one text: look inside.
    if matches!(cmd, "sh" | "bash" | "zsh" | "dash") {
        let text = args.iter().position(|a| a == "-c" || (a.starts_with('-') && !a.starts_with("--") && a.ends_with('c'))).and_then(|i| args.get(i + 1))?;
        return check_line(text, s);
    }
    let dev = |a: &String| s.device_reason(a);
    match cmd {
        "dd" => args.iter().filter_map(|a| a.strip_prefix("of=")).find_map(|t| s.device_reason(t)).map(|r| format!("dd would overwrite it: {r}")),
        "mkswap" | "mke2fs" | "blkdiscard" | "shred" | "badblocks" | "mkntfs" | "mkdosfs" | "mkexfatfs" => plain_args(args).find_map(dev).map(|r| format!("{cmd} would erase it: {r}")),
        c if c == "mkfs" || c.starts_with("mkfs.") => plain_args(args).find_map(dev).map(|r| format!("{cmd} would erase it: {r}")),
        "wipefs" => {
            // Without -a or -o it only lists what is there.
            if !has_flag(args, &['a', 'o'], &["all", "offset"]) {
                return None;
            }
            plain_args(args).find_map(dev).map(|r| format!("wipefs would erase its signatures: {r}"))
        }
        "cryptsetup" => {
            let harmless = ["open", "close", "status", "luksDump", "isLuks", "luksUUID", "luksOpen", "luksClose", "luksHeaderBackup", "benchmark", "token", "luksAddKey", "luksChangeKey", "tcryptDump", "bitlkDump", "resize", "refresh"];
            let action = plain_args(args).next()?;
            if harmless.contains(&action.as_str()) {
                return None;
            }
            plain_args(args).skip(1).find_map(dev).map(|r| format!("cryptsetup {action} can make the drive unreadable: {r}"))
        }
        "nvme" => {
            let action = plain_args(args).next()?;
            if !matches!(action.as_str(), "format" | "sanitize" | "write-zeroes" | "write-uncor" | "delete-ns") {
                return None;
            }
            plain_args(args).skip(1).find_map(dev).map(|r| format!("nvme {action} would erase it: {r}"))
        }
        "hdparm" => {
            if !args.iter().any(|a| a.starts_with("--security-erase") || a == "--trim-sector-ranges" || a.starts_with("--security-set-pass")) {
                return None;
            }
            plain_args(args).find_map(dev).map(|r| format!("hdparm would erase or lock it: {r}"))
        }
        "fdisk" | "gdisk" | "cfdisk" | "cgdisk" | "sfdisk" | "sgdisk" | "parted" => {
            // Looking is fine; changing the partitions of the system's own drive is not.
            let looking = match cmd {
                "fdisk" => has_flag(args, &['l', 'x'], &["list", "list-details"]),
                "gdisk" => has_flag(args, &['l'], &[]),
                "sfdisk" => has_flag(args, &['l', 'd', 'J', 'F', 's', 'V'], &["list", "dump", "json", "list-free", "show-size", "verify"]),
                "sgdisk" => !args.is_empty() && args.iter().filter(|a| a.starts_with('-')).all(|a| ["-p", "--print", "-i", "-v", "--verify", "-P", "--pretend", "-O", "--print-mbr", "-D", "--display-alignment", "-E", "--end-of-largest", "-F", "--first-aligned-in-largest", "-L", "--list-types"].contains(&a.as_str()) || a.starts_with("--info") || a.starts_with("-i")),
                "parted" => has_flag(args, &['l'], &["list"]) || parted_only_prints(&plain_args(args).skip(1).map(|a| a.as_str()).collect::<Vec<_>>()),
                _ => false,
            };
            if looking {
                return None;
            }
            let hit = plain_args(args).find(|a| s.whole_disk(a) || s.device_reason(a).is_some())?;
            Some(format!("{cmd} would change the partitions of the drive this computer starts from ({hit}). One wrong step there and it no longer starts"))
        }
        "rm" => {
            if !has_flag(args, &['r', 'R'], &["recursive"]) {
                return None;
            }
            let targets: Vec<String> = plain_args(args).map(|a| tidy(a, s.cwd)).collect();
            if let Some(t) = targets.iter().find(|t| system_folder(t)) {
                return Some(format!("rm would delete {t} and everything in it, which the system needs"));
            }
            if let Some(t) = targets.iter().find(|t| home_folder(t, s.home)) {
                return Some(format!("rm would delete the whole home folder {t}"));
            }
            // `rm -r ~/*` arrives as a list of everything in the home folder.
            let home = s.home.trim_end_matches('/');
            if s.home_entries.len() >= 3 && s.home_entries.iter().all(|e| targets.contains(&format!("{home}/{e}"))) {
                return Some(format!("rm would delete everything in your home folder ({} folders and files)", s.home_entries.len()));
            }
            None
        }
        "chmod" | "chown" | "chgrp" => {
            if !has_flag(args, &['R'], &["recursive"]) {
                return None;
            }
            // The first plain word is the mode or owner, the rest are targets.
            // Not when the mode starts with a dash (`-x`), or is taken from
            // another file (`--reference=FILE`): then all are targets.
            let dash_mode = |a: &String| cmd == "chmod" && a.strip_prefix('-').is_some_and(|m| m.starts_with(|c: char| "rwxXstugo01234567".contains(c)));
            let no_word = args.iter().any(|a| dash_mode(a) || a.starts_with("--ref") && a.contains('='));
            let t = plain_args(args).skip(usize::from(!no_word)).map(|a| tidy(a, s.cwd)).find(|t| system_folder(t))?;
            Some(format!("{cmd} -R on {t} changes who may read and run the whole system; sign-in, sudo and the network stop working after it"))
        }
        "mv" => {
            // `mv -t FOLDER things`: the folder comes first and everything
            // else is moved; -S takes a word that is not a file either.
            // Both also come written together with other letters (`-vt
            // FOLDER`, `-tFOLDER`) and with their long names cut short
            // (`--target=FOLDER`), as mv itself reads them.
            let (mut plain, mut all_moved, mut skip) = (Vec::new(), false, false);
            for a in args {
                if std::mem::take(&mut skip) {
                    continue;
                }
                if let Some(long) = a.strip_prefix("--") {
                    let (name, apart) = long.split_once('=').map_or((long, true), |(n, _)| (n, false));
                    if !name.is_empty() && "target-directory".starts_with(name) {
                        (all_moved, skip) = (true, apart);
                    } else if name.len() > 1 && "suffix".starts_with(name) {
                        skip = apart;
                    }
                } else if a.starts_with('-') {
                    match short_value(a, &['t', 'S']) {
                        Some(('t', apart)) => (all_moved, skip) = (true, apart),
                        Some((_, apart)) => skip = apart,
                        None => {}
                    }
                } else {
                    plain.push(tidy(a, s.cwd));
                }
            }
            let moved = if all_moved { plain.len() } else { plain.len().saturating_sub(1) };
            if plain.len() < 2 && !all_moved {
                return None;
            }
            let t = plain[..moved].iter().find(|t| system_folder(t) || home_folder(t, "/nonexistent"))?;
            Some(format!("mv would move {t} away from where the system looks for it"))
        }
        _ => None,
    }
}

/// After the drive's name, does parted only look? `print` (with what to
/// print), and `unit X` before it. Anything else on the line is carried
/// out too (`unit GB rm 2`, `print rm 2`), so it does not count as looking.
fn parted_only_prints(words: &[&str]) -> bool {
    let (mut i, mut printed) = (0, false);
    while i < words.len() {
        match words[i] {
            "unit" if i + 1 < words.len() => i += 2,
            "print" | "p" => {
                printed = true;
                i += 1;
                if words.get(i).map_or(false, |w| ["free", "all", "list", "devices"].contains(w) || w.chars().all(|c| c.is_ascii_digit())) {
                    i += 1;
                }
            }
            _ => return false,
        }
    }
    printed
}

/// A whole line, as given to `sh -c`: each command between ; && || | is checked.
fn check_line(text: &str, s: &Scene) -> Option<String> {
    let spaced = text.replace("&&", " ; ").replace("||", " ; ").replace('|', " ; ").replace('\n', " ; ");
    spaced.split(';').find_map(|part| {
        let words: Vec<String> = part.split_whitespace().map(|w| w.trim_matches(|c| c == '"' || c == '\'').to_string()).collect();
        if words.is_empty() { None } else { check_one(&words, s) }
    })
}

/// The command as typed (sudo and all). Some(reason) when it should be
/// stopped until the person says `really`.
pub fn verdict(argv: &[String], s: &Scene) -> Option<String> {
    check_one(argv, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(line: &str) -> Option<String> {
        let drives = Drives { disks: vec!["/dev/sda".into()], parts: vec!["/dev/sda1".into(), "/dev/sda2".into(), "/dev/dm-0".into()] };
        let entries = vec!["Documents".to_string(), "Downloads".to_string(), "Pictures".to_string()];
        let real = |d: &str| match d {
            "/dev/mapper/discovery" => Some("/dev/dm-0".to_string()),
            "/dev/disk/by-label/DISCOVERY" => Some("/dev/sda1".to_string()),
            other => Some(other.to_string()),
        };
        let s = Scene { drives: &drives, home: "/home/al", cwd: Path::new("/home/al"), home_entries: &entries, real_dev: &real };
        let argv: Vec<String> = line.split_whitespace().map(|w| w.to_string()).collect();
        verdict(&argv, &s)
    }

    #[test]
    fn stops_writes_to_the_system_drive() {
        for line in [
            "dd if=discovery.iso of=/dev/sda bs=4M status=progress",
            "sudo dd if=/dev/zero of=/dev/sda2",
            "sudo -E env LANG=C dd of=/dev/mapper/discovery if=x",
            "mkfs.ext4 /dev/sda2",
            "sudo mkfs -t vfat /dev/disk/by-label/DISCOVERY",
            "sudo mkfs.btrfs -f /dev/dm-0",
            "wipefs -a /dev/sda",
            "sudo wipefs --all /dev/sda1",
            "blkdiscard /dev/sda",
            "sudo cryptsetup luksFormat /dev/sda2",
            "cryptsetup erase /dev/sda2",
            "nvme format /dev/sda",
            "sudo sgdisk --zap-all /dev/sda",
            "sudo parted /dev/sda mklabel gpt",
            "sudo fdisk /dev/sda",
            "sudo sfdisk --delete /dev/sda 2",
            "shred -n1 /dev/sda1",
            "mkswap /dev/sda2",
        ] {
            assert!(v(line).is_some(), "should stop: {line}");
        }
        assert!(v("sudo bash -c 'dd if=a.iso of=/dev/sda'").is_none(), "split on spaces in this test, so the text is not one word");
        let argv: Vec<String> = vec!["sudo".into(), "bash".into(), "-c".into(), "echo hi && dd if=a.iso of=/dev/sda".into()];
        let drives = Drives { disks: vec!["/dev/sda".into()], parts: vec![] };
        let real = |d: &str| Some(d.to_string());
        let s = Scene { drives: &drives, home: "/home/al", cwd: Path::new("/"), home_entries: &[], real_dev: &real };
        assert!(verdict(&argv, &s).is_some(), "looks inside sh -c");
        let argv: Vec<String> = vec!["sudo".into(), "bash".into(), "-c".into(), "echo hi; rm -rf /usr".into()];
        assert!(verdict(&argv, &s).is_some(), "looks inside sh -c after a semicolon");
        let argv: Vec<String> = vec!["sh".into(), "-ec".into(), "cd /tmp\nchmod -R 777 /etc".into()];
        assert!(verdict(&argv, &s).is_some(), "and on a later line");
        let argv: Vec<String> = vec!["sudo".into(), "--".into(), "sh".into(), "-c".into(), "rm -rf /usr".into()];
        assert!(verdict(&argv, &s).is_some(), "and behind sudo --");
    }

    #[test]
    fn leaves_other_drives_and_harmless_commands_alone() {
        for line in [
            "dd if=discovery.iso of=/dev/sdb bs=4M",
            "sudo dd if=/dev/sda of=backup.img",
            "mkfs.ext4 /dev/sdb1",
            "wipefs /dev/sda",
            "sudo fdisk -l /dev/sda",
            "sudo fdisk -l",
            "sudo parted /dev/sda print",
            "sudo parted -l",
            "sudo sgdisk -p /dev/sda",
            "sudo sfdisk -d /dev/sda",
            "cryptsetup luksDump /dev/sda2",
            "sudo cryptsetup status discovery",
            "sudo cryptsetup luksAddKey /dev/sda2",
            "nvme list",
            "nvme smart-log /dev/sda",
            "shred -u secrets.txt",
            "sudo gdisk /dev/sdb",
            "sudo pacman -Syu",
            "ls -la /dev/sda",
        ] {
            assert_eq!(v(line), None, "should run: {line}");
        }
    }

    #[test]
    fn stops_recursive_changes_to_system_folders() {
        for line in [
            "sudo rm -rf /usr",
            "sudo rm -rf --no-preserve-root /",
            // `rm -rf /*` and `rm -rf $EMPTY/*` arrive as the list of what is in /.
            "sudo rm -rf /bin /boot /dev /efi /etc /home /lib /opt /usr /var",
            "sudo rm -rf -- /usr",
            "sudo LANG=C rm -rf /usr",
            "sudo rm -fr /etc/",
            "sudo rm -r /efi/EFI/Linux",
            "rm -rf /home/al",
            "rm -rf ../al",
            "rm -rf .",
            "sudo rm -rf /home",
            "rm -rf Documents Downloads Pictures notes.txt",
            "rm -rf /home/al/Documents /home/al/Downloads /home/al/Pictures",
            "sudo rm -rf /run/discovery/top/@home",
            "sudo rm -rf /run/discovery/top/@sys/20261207.101500",
            "sudo chmod -R 777 /",
            "sudo chmod -R 777 /etc",
            "sudo chown -R al:al /usr",
            "sudo chown --recursive al /var",
            "sudo mv /etc /etc.old",
            "sudo mv /home/al /home/alex",
        ] {
            assert!(v(line).is_some(), "should stop: {line}");
        }
    }

    #[test]
    fn everyday_file_work_runs() {
        for line in [
            "rm -rf Downloads/old",
            "rm -rf Documents Downloads",
            "rm -rf /home/al/.cache",
            "rm notes.txt",
            "rm -f /etc/pacman.d/hooks/my.hook",
            "sudo rm -rf /etc/NetworkManager/system-connections/old",
            "sudo rm -rf /var/cache/pacman/pkg",
            "sudo chown -R al:al /home/al",
            "sudo chown -R al:al .",
            "chmod -R u+w Projects",
            "sudo chmod 644 /etc/fstab",
            "mv Downloads/a.zip Documents/",
            "sudo mv /etc/fstab /etc/fstab.bak",
        ] {
            assert_eq!(v(line), None, "should run: {line}");
        }
    }

    #[test]
    fn peels_off_sudo_and_friends() {
        let a: Vec<String> = "sudo -u root -E nice -n 5 env A=1 dd if=x of=y".split(' ').map(|s| s.to_string()).collect();
        assert_eq!(unwrap_command(&a)[0], "dd");
        let b: Vec<String> = "sudo -- rm -rf /usr".split(' ').map(|s| s.to_string()).collect();
        assert_eq!(unwrap_command(&b)[0], "rm");
        let c: Vec<String> = "sudo LANG=C rm -rf /usr".split(' ').map(|s| s.to_string()).collect();
        assert_eq!(unwrap_command(&c)[0], "rm");
        let d: Vec<String> = "sudo dd if=x of=y".split(' ').map(|s| s.to_string()).collect();
        assert_eq!(unwrap_command(&d)[0], "dd", "dd's own words are not sudo's");
    }

    #[test]
    fn reads_the_device_of_a_mount() {
        let info = "22 1 0:25 /@sys/20261204.120000 / rw,noatime shared:1 - btrfs /dev/mapper/discovery rw,compress=zstd:1\n40 22 259:1 / /efi rw,noatime shared:9 - vfat /dev/nvme0n1p1 rw,fmask=0077\n";
        assert_eq!(mount_source(info, "/").as_deref(), Some("/dev/mapper/discovery"));
        assert_eq!(mount_source(info, "/efi").as_deref(), Some("/dev/nvme0n1p1"));
        assert_eq!(mount_source(info, "/home"), None);
    }

    #[test]
    fn tidies_typed_paths() {
        assert_eq!(tidy("../al/./x/..", Path::new("/home/al")), "/home/al");
        assert_eq!(tidy("/usr//lib/", Path::new("/")), "/usr/lib");
        assert_eq!(tidy(".", Path::new("/")), "/");
    }

    /// 5.78: `unit GB rm 2` is not looking, and `mv -t` names the folder first.
    #[test]
    fn parted_units_and_mv_targets_are_read_right() {
        for line in ["sudo parted /dev/sda unit GB rm 2", "sudo parted /dev/sda print rm 2", "sudo parted /dev/sda unit GB", "mv -t /tmp /etc", "sudo mv --target-directory=/tmp /usr"] {
            assert!(v(line).is_some(), "{line}");
        }
        for line in ["sudo parted /dev/sda unit GB print free", "sudo parted /dev/sda p", "sudo parted /dev/sda print 2", "sudo mv -t /etc my.conf", "mv -S .old a /etc", "mv a b"] {
            assert!(v(line).is_none(), "{line}");
        }
    }

    /// The folder is found whatever way the rest is written.
    #[test]
    fn modes_with_a_dash_and_shortened_names_do_not_hide_the_folder() {
        let missed: Vec<&str> = [
            "sudo chmod -R -x /usr",
            "sudo chmod -R -rwx,u+r /etc",
            "sudo chmod -R --reference=notes.txt /etc",
            "sudo chown --reference notes.txt -R /usr",
            "sudo rm --recurs --force /usr",
            "sudo chmod --rec 777 /",
            // `rm -rf /etc/*` arrives as the list of what is in /etc.
            "sudo rm -rf /etc/fstab /etc/pam.d /etc/passwd",
        ]
        .into_iter()
        .filter(|l| v(l).is_none())
        .collect();
        assert!(missed.is_empty(), "should stop: {missed:#?}");
        for line in ["sudo gdisk -l /dev/sda", "chmod -R -x Projects", "chmod -x /usr", "sudo chmod -R --reference=/etc Projects"] {
            assert_eq!(v(line), None, "should run: {line}");
        }
    }

    /// One-letter options written together, and long names cut short, are
    /// read as the commands themselves read them.
    #[test]
    fn options_written_together_are_read_right() {
        assert_eq!(short_value("-vt", &['t', 'S']), Some(('t', true)));
        assert_eq!(short_value("-t/tmp", &['t', 'S']), Some(('t', false)));
        assert_eq!(short_value("-bS.old", &['t', 'S']), Some(('S', false)));
        assert_eq!(short_value("-v", &['t', 'S']), None);
        assert_eq!(short_value("-", &['t', 'S']), None);
        assert_eq!(short_value("--target-directory", &['t', 'S']), None);
        for line in [
            "mv -vt /tmp /etc",
            "sudo mv -fvt /tmp /usr /opt/x",
            "mv -t/tmp /etc",
            "mv -vt/tmp /etc",
            "sudo mv --target=/tmp /usr",
            "sudo mv --target /tmp /usr",
            "mv -vS .old /etc /tmp/etc",
            "mv -bS.old /etc /tmp/etc",
            "mv --suff .old /etc /tmp/etc",
            "sudo -Eu root rm -rf /usr",
            "sudo -Hu root -- rm -rf /usr",
            "sudo -u root rm -rf /usr",
            "env -iu LANG rm -rf /usr",
        ] {
            assert!(v(line).is_some(), "should stop: {line}");
        }
        for line in [
            "sudo mv -vt /etc my.conf",
            "sudo mv -vt /etc my.conf other.conf",
            "sudo mv --target=/etc my.conf",
            "mv -vS .old a /etc",
            "mv -bS.old a /etc",
            "mv --suffix=.old a /etc",
            "mv -v a /etc",
            "sudo -Eu root rm -rf Downloads/old",
            "sudo -Eu root mv Downloads/a.zip /etc",
        ] {
            assert_eq!(v(line), None, "should run: {line}");
        }
        let a: Vec<String> = "sudo -Eu root nice -n5 rm -rf /usr".split(' ').map(|s| s.to_string()).collect();
        assert_eq!(unwrap_command(&a)[0], "rm");
        let b: Vec<String> = "sudo -uroot rm -rf /usr".split(' ').map(|s| s.to_string()).collect();
        assert_eq!(unwrap_command(&b)[0], "rm", "a value written onto its letter takes no second word");
    }
}
