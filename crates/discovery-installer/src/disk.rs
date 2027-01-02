//! Drives and their partitions: reading what is there, and working out a
//! plan for where DiscoveryOS goes.
//!
//! Everything here that decides something is a plain function of what was
//! read, so it can be tested without a drive. The plan is worked out by the
//! window, shown to the person on the review step, and then checked again by
//! the root helper against a fresh reading before anything is written.
//!
//! Positions and sizes are in bytes. New partitions always start and end on
//! whole mebibytes.

use discovery_core::bail;
use discovery_core::util::{self, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const MIB: u64 = 1 << 20;
pub const GIB: u64 = 1 << 30;
/// The least room DiscoveryOS is installed into (startup partition included).
pub const MIN_SPACE: u64 = 25 * GIB;
/// Room left to Windows on top of what it already uses.
pub const WINDOWS_ROOM: u64 = 25 * GIB;
/// The least an existing startup partition must have free to be shared.
pub const SHARED_ESP_FREE: u64 = 300 * MIB;

const T_ESP: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
const T_MSR: &str = "e3c9e316-0b5c-4db8-817d-f92df00215ae";
const T_RECOVERY: &str = "de94bba4-06d1-4d40-a16a-bfd50179d6ac";
const T_SWAP: &str = "0657fd6d-a4ab-43c4-84e5-0933c84b4f4f";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub number: u32,
    pub node: String,
    pub start: u64,
    pub size: u64,
    /// Partition type, lower case (a GUID on modern drives).
    pub ptype: String,
    pub name: String,
    pub fstype: String,
    pub label: String,
    /// For Windows partitions: the smallest size it can be shrunk to. 0 when not known.
    #[serde(default)]
    pub ntfs_min: u64,
    /// Why this partition cannot be made smaller, in plain words. Empty when it can.
    #[serde(default)]
    pub problem: String,
    /// The system installed on it, by name ("Windows 11", "Fedora Linux"), when it could be read.
    #[serde(default)]
    pub os: String,
}

impl Part {
    pub fn end(&self) -> u64 {
        self.start + self.size
    }
    pub fn is_esp(&self) -> bool {
        self.ptype == T_ESP
    }
    pub fn is_windows(&self) -> bool {
        matches!(self.fstype.as_str(), "ntfs" | "BitLocker") && !self.is_small_system()
    }
    pub fn bitlocker(&self) -> bool {
        self.fstype == "BitLocker"
    }
    /// The small partitions an operating system keeps for itself.
    pub fn is_small_system(&self) -> bool {
        self.is_esp() || self.ptype == T_MSR || self.ptype == T_RECOVERY
    }
    /// What it is, for someone who has never seen a partition table.
    pub fn what(&self) -> String {
        let named = |base: &str| if self.label.is_empty() { base.to_string() } else { format!("{base} \u{201c}{}\u{201d}", self.label) };
        if self.is_esp() {
            "Startup partition".into()
        } else if self.ptype == T_MSR {
            "Windows reserved space".into()
        } else if self.ptype == T_RECOVERY {
            "Windows recovery".into()
        } else if self.ptype == T_SWAP || self.fstype == "swap" {
            "Linux swap".into()
        } else {
            match self.fstype.as_str() {
                "BitLocker" => "Windows (locked with BitLocker)".into(),
                "ntfs" => named("Windows"),
                "crypto_LUKS" => "Locked Linux partition".into(),
                "btrfs" | "ext4" | "ext3" | "ext2" | "xfs" | "f2fs" => named(&format!("Linux ({})", self.fstype)),
                "vfat" | "exfat" => named("Files"),
                "apfs" | "hfsplus" => named("macOS"),
                "" => "Empty partition".into(),
                other => named(&format!("Files ({other})")),
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Disk {
    pub path: String,
    pub size: u64,
    /// "gpt", "dos" or "" when the drive has no partition table.
    pub table: String,
    /// The range partitions may use: from `first` up to (not including) `end`.
    pub first: u64,
    pub end: u64,
    pub parts: Vec<Part>,
}

pub fn up(v: u64) -> u64 {
    v.div_ceil(MIB) * MIB
}

pub fn down(v: u64) -> u64 {
    v / MIB * MIB
}

impl Disk {
    pub fn part(&self, number: u32) -> Option<&Part> {
        self.parts.iter().find(|p| p.number == number)
    }

    /// Unused stretches, trimmed to whole mebibytes, as (start, size).
    pub fn free(&self) -> Vec<(u64, u64)> {
        free_between(self.first, self.end, self.parts.iter().map(|p| (p.start, p.end())).collect())
    }

    #[cfg(test)]
    pub fn has_windows(&self) -> bool {
        self.parts.iter().any(|p| p.is_windows())
    }

    pub fn has_bitlocker(&self) -> bool {
        self.parts.iter().any(|p| p.bitlocker())
    }

    /// The Windows partition that would be made smaller: the largest one.
    pub fn windows_part(&self) -> Option<&Part> {
        self.parts.iter().filter(|p| p.is_windows()).max_by_key(|p| p.size)
    }

    /// The systems found on this drive, by name, for "This removes …".
    pub fn systems(&self) -> Vec<String> {
        let mut out: Vec<String> = self.parts.iter().filter(|p| !p.os.is_empty()).map(|p| p.os.clone()).collect();
        out.dedup();
        // Windows locked with BitLocker cannot be read but is still named, once.
        // (An NTFS partition with no Windows in it only holds files.)
        if self.parts.iter().any(|p| p.bitlocker()) && !out.iter().any(|n| n.starts_with("Windows")) {
            out.insert(0, "Windows".into());
        }
        out
    }

    /// The name of the Windows that "Install next to" would keep.
    pub fn windows_name(&self) -> String {
        // The name read from any Windows partition (a bigger data partition may hold no Windows).
        self.parts
            .iter()
            .find(|p| p.is_windows() && p.os.starts_with("Windows"))
            .map(|p| p.os.clone())
            .unwrap_or_else(|| "Windows".into())
    }

    /// A Linux system on this drive, by name. Installing next to it is not offered yet.
    pub fn linux_name(&self) -> Option<String> {
        self.parts.iter().find(|p| !p.os.is_empty() && !p.is_windows()).map(|p| p.os.clone())
    }

    /// Partitions that could be handed over whole to DiscoveryOS.
    pub fn replaceable(&self) -> Vec<&Part> {
        self.parts.iter().filter(|p| !p.is_small_system()).collect()
    }

    pub fn largest_free(&self) -> Option<(u64, u64)> {
        self.free().into_iter().max_by_key(|f| f.1)
    }
}

fn free_between(first: u64, end: u64, mut used: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    used.sort();
    let mut out = Vec::new();
    let mut at = first;
    for (s, e) in used {
        if s > at {
            let (a, b) = (up(at), down(s));
            if b > a {
                out.push((a, b - a));
            }
        }
        at = at.max(e);
    }
    let (a, b) = (up(at), down(end));
    if b > a {
        out.push((a, b - a));
    }
    out
}

// ------------------------------------------------------------------ the plan

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PartRef {
    pub number: u32,
    pub start: u64,
    pub size: u64,
}

impl PartRef {
    pub fn of(p: &Part) -> PartRef {
        PartRef { number: p.number, start: p.start, size: p.size }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Shrink {
    pub part: PartRef,
    pub new_size: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NewPart {
    pub start: u64,
    pub size: u64,
    /// "esp", "root" or "" for a partition that is only created.
    pub role: String,
}

/// What happens to one drive. The default (mode "erase") clears all of it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DiskPlan {
    /// erase, alongside, free, replace or manual. Only tells the screens what to say.
    pub mode: String,
    #[serde(default)]
    pub shrink: Option<Shrink>,
    #[serde(default)]
    pub delete: Vec<PartRef>,
    #[serde(default)]
    pub create: Vec<NewPart>,
    /// An existing startup partition to share (when none is created).
    #[serde(default)]
    pub esp: Option<PartRef>,
    #[serde(default)]
    pub esp_format: bool,
    /// An existing partition that becomes DiscoveryOS as it stands (always erased).
    #[serde(default)]
    pub root: Option<PartRef>,
}

impl DiskPlan {
    pub fn erase() -> DiskPlan {
        DiskPlan { mode: "erase".into(), ..Default::default() }
    }
    pub fn is_erase(&self) -> bool {
        self.mode.is_empty() || self.mode == "erase"
    }
    pub fn new_with(&self, role: &str) -> Option<&NewPart> {
        self.create.iter().find(|c| c.role == role)
    }
    /// Size of the partition DiscoveryOS itself goes on.
    pub fn root_size(&self) -> u64 {
        self.new_with("root").map(|c| c.size).or(self.root.as_ref().map(|r| r.size)).unwrap_or(0)
    }
    /// True when DiscoveryOS shares a startup partition that other systems use.
    pub fn shares_esp(&self) -> bool {
        self.new_with("esp").is_none() && self.esp.is_some() && !self.esp_format
    }
}

/// Size of the startup partition DiscoveryOS makes for itself.
pub fn esp_size_for(space: u64) -> u64 {
    if space >= 60 * GIB { 2 * GIB } else { GIB }
}

/// Split a stretch of drive into Discovery's own startup partition and the rest.
fn carve(start: u64, size: u64) -> Vec<NewPart> {
    let esp = esp_size_for(size);
    vec![NewPart { start, size: esp, role: "esp".into() }, NewPart { start: start + esp, size: size - esp, role: "root".into() }]
}

/// Install into unused space, touching nothing that exists.
pub fn plan_free(d: &Disk) -> Option<DiskPlan> {
    if d.table != "gpt" {
        return None;
    }
    let (start, size) = d.largest_free()?;
    (size >= MIN_SPACE).then(|| DiskPlan { mode: "free".into(), create: carve(start, size), ..Default::default() })
}

/// How much room DiscoveryOS can be given next to Windows: (least, most).
/// None when the Windows partition cannot be made smaller by enough.
pub fn alongside_range(p: &Part) -> Option<(u64, u64)> {
    if !p.is_windows() || p.bitlocker() || p.ntfs_min == 0 || !p.problem.is_empty() {
        return None;
    }
    let keep = up(p.ntfs_min + WINDOWS_ROOM);
    let most = down(p.size.checked_sub(keep)?);
    (most >= MIN_SPACE).then_some((MIN_SPACE, most))
}

/// Make the Windows partition smaller and install in the room that frees up.
pub fn plan_alongside(d: &Disk, number: u32, room: u64) -> Option<DiskPlan> {
    if d.table != "gpt" {
        return None;
    }
    let p = d.part(number)?;
    let (least, most) = alongside_range(p)?;
    let room = down(room.clamp(least, most));
    // The new space starts on a whole mebibyte and runs to where the partition used to end.
    let free_end = down(p.end());
    let free_start = free_end - room;
    let new_size = free_start.checked_sub(p.start)?;
    Some(DiskPlan {
        mode: "alongside".into(),
        shrink: Some(Shrink { part: PartRef::of(p), new_size }),
        create: carve(free_start, room),
        ..Default::default()
    })
}

/// Hand one whole partition over to DiscoveryOS.
pub fn plan_replace(d: &Disk, number: u32) -> Option<DiskPlan> {
    if d.table != "gpt" {
        return None;
    }
    let p = d.part(number)?;
    let (start, end) = (up(p.start), down(p.end()));
    if p.is_small_system() || end <= start || end - start < MIN_SPACE {
        return None;
    }
    Some(DiskPlan { mode: "replace".into(), delete: vec![PartRef::of(p)], create: carve(start, end - start), ..Default::default() })
}

/// Check a plan against what is on the drive right now. The root helper runs
/// this on a fresh reading before it writes anything.
pub fn validate(d: &Disk, plan: &DiskPlan) -> Result<()> {
    if plan.is_erase() {
        return Ok(());
    }
    if d.table != "gpt" {
        bail!("this drive uses an old partition layout, so it can only be erased as a whole");
    }
    let same = |r: &PartRef| d.part(r.number).map(|p| p.start == r.start && p.size == r.size).unwrap_or(false);
    let changed = "the drive has changed since you made your choices. Go back to the drive step and choose again.";
    let mut used: Vec<(u64, u64, u32)> = d.parts.iter().map(|p| (p.start, p.end(), p.number)).collect();
    if let Some(s) = &plan.shrink {
        if !same(&s.part) {
            bail!("{changed}");
        }
        let p = d.part(s.part.number).unwrap();
        if !p.is_windows() || p.bitlocker() {
            bail!("only an unlocked Windows partition can be made smaller");
        }
        if s.new_size == 0 || s.new_size >= p.size || s.new_size % 512 != 0 {
            // (Not whole mebibytes: a partition from a cloned drive may start
            // between two, and then ends where the new space starts.)
            bail!("the new size for Windows is not valid");
        }
        if p.ntfs_min > 0 && s.new_size < p.ntfs_min {
            bail!("Windows needs more room than that");
        }
        for u in used.iter_mut().filter(|u| u.2 == p.number) {
            u.1 = p.start + s.new_size;
        }
    }
    for r in &plan.delete {
        if !same(r) {
            bail!("{changed}");
        }
        used.retain(|u| u.2 != r.number);
    }
    let gone = |n: u32| plan.delete.iter().any(|r| r.number == n);
    for r in [&plan.esp, &plan.root].into_iter().flatten() {
        if !same(r) || gone(r.number) {
            bail!("{changed}");
        }
    }
    if let (Some(a), Some(b)) = (&plan.esp, &plan.root) {
        if a.number == b.number {
            bail!("one partition cannot be both the startup partition and DiscoveryOS");
        }
    }
    if let Some(s) = &plan.shrink {
        if [&plan.esp, &plan.root].into_iter().flatten().any(|r| r.number == s.part.number) {
            bail!("the Windows partition cannot also be used for DiscoveryOS");
        }
    }
    let free = free_between(d.first, d.end, used.iter().map(|u| (u.0, u.1)).collect());
    let mut news: Vec<&NewPart> = plan.create.iter().collect();
    news.sort_by_key(|c| c.start);
    for (i, c) in news.iter().enumerate() {
        if c.start % MIB != 0 || c.size % MIB != 0 || c.size == 0 {
            bail!("a new partition does not line up properly");
        }
        if !free.iter().any(|(s, len)| c.start >= *s && c.start + c.size <= s + len) {
            bail!("a new partition would overlap something that is being kept");
        }
        if i > 0 && news[i - 1].start + news[i - 1].size > c.start {
            bail!("two new partitions overlap");
        }
        if !matches!(c.role.as_str(), "" | "esp" | "root") {
            bail!("a new partition has an unknown purpose");
        }
    }
    let count = |role: &str| plan.create.iter().filter(|c| c.role == role).count();
    let esps = count("esp") + plan.esp.is_some() as usize;
    let roots = count("root") + plan.root.is_some() as usize;
    if esps != 1 {
        bail!("exactly one startup partition is needed");
    }
    if roots != 1 {
        bail!("exactly one partition for DiscoveryOS is needed");
    }
    let esp_size = plan.new_with("esp").map(|c| c.size).or(plan.esp.as_ref().map(|r| r.size)).unwrap_or(0);
    if esp_size < 260 * MIB {
        bail!("the startup partition is too small");
    }
    if plan.root_size() < MIN_SPACE - 2 * GIB {
        bail!("the partition for DiscoveryOS is too small. It needs about 25 GB.");
    }
    if let Some(r) = &plan.esp {
        let p = d.part(r.number).unwrap();
        if !plan.esp_format && p.fstype != "vfat" {
            bail!("the startup partition you picked is not in the right format. Tick Erase for it, or pick another.");
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ describing a plan

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    Erase,
    Shrink,
    Add,
    Keep,
}

impl Tag {
    pub fn word(self) -> &'static str {
        match self {
            Tag::Erase => "Erase",
            Tag::Shrink => "Shrink",
            Tag::Add => "Add",
            Tag::Keep => "Keep",
        }
    }
}

/// What the plan does, as plain lines for the review step.
pub fn lines(d: &Disk, plan: &DiskPlan) -> Vec<(Tag, String)> {
    let gb = util::human_size;
    let mut out = Vec::new();
    if plan.is_erase() {
        out.push((Tag::Erase, "Everything on this drive".to_string()));
        out.push((Tag::Add, "DiscoveryOS, using the whole drive".to_string()));
        return out;
    }
    let mut touched: Vec<u32> = Vec::new();
    if let Some(s) = &plan.shrink {
        out.push((Tag::Shrink, format!("Windows, from {} to {}. Your Windows files stay.", gb(s.part.size), gb(s.new_size))));
        touched.push(s.part.number);
    }
    for r in &plan.delete {
        if let Some(p) = d.part(r.number) {
            out.push((Tag::Erase, format!("{} ({})", p.what(), gb(p.size))));
        }
        touched.push(r.number);
    }
    if let Some(r) = &plan.root {
        if let Some(p) = d.part(r.number) {
            out.push((Tag::Erase, format!("{} ({}), which becomes DiscoveryOS", p.what(), gb(p.size))));
        }
        touched.push(r.number);
    }
    if let Some(r) = &plan.esp {
        if plan.esp_format {
            out.push((Tag::Erase, format!("The startup partition ({}). Other systems that start from it will stop starting.", gb(r.size))));
        } else {
            out.push((Tag::Keep, format!("The startup partition ({}), shared: DiscoveryOS adds its files next to the others", gb(r.size))));
        }
        touched.push(r.number);
    }
    for c in &plan.create {
        out.push((
            Tag::Add,
            match c.role.as_str() {
                "esp" => format!("A startup partition for DiscoveryOS ({})", gb(c.size)),
                "root" => format!("DiscoveryOS ({})", gb(c.size)),
                _ => format!("An empty partition ({})", gb(c.size)),
            },
        ));
    }
    let kept: Vec<String> = d.parts.iter().filter(|p| !touched.contains(&p.number) && !p.is_small_system()).map(|p| format!("{} ({})", p.what(), gb(p.size))).collect();
    let small = d.parts.iter().filter(|p| !touched.contains(&p.number) && p.is_small_system()).count();
    if !kept.is_empty() {
        out.push((Tag::Keep, kept.join(", ")));
    }
    if small > 0 {
        out.push((Tag::Keep, "The small partitions other systems start from".to_string()));
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegKind {
    /// Something that exists and stays.
    Kept,
    Windows,
    /// DiscoveryOS itself.
    Ours,
    /// Discovery's startup partition.
    Startup,
    Free,
    /// Shown in the "now" bar for what is about to go.
    Going,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Seg {
    pub start: u64,
    pub size: u64,
    pub kind: SegKind,
    pub label: String,
}

fn fill_free(d: &Disk, mut segs: Vec<Seg>) -> Vec<Seg> {
    segs.sort_by_key(|s| s.start);
    let mut out = Vec::new();
    let mut at = d.first;
    for s in segs {
        if s.start > at + 8 * MIB {
            out.push(Seg { start: at, size: s.start - at, kind: SegKind::Free, label: "Unused".into() });
        }
        at = at.max(s.start + s.size);
        out.push(s);
    }
    if d.end > at + 8 * MIB {
        out.push(Seg { start: at, size: d.end - at, kind: SegKind::Free, label: "Unused".into() });
    }
    out
}

fn seg_of(p: &Part) -> Seg {
    let kind = if p.is_windows() { SegKind::Windows } else { SegKind::Kept };
    Seg { start: p.start, size: p.size, kind, label: p.what() }
}

/// The drive as it is now. Parts the plan removes are marked.
pub fn bar_now(d: &Disk, plan: &DiskPlan) -> Vec<Seg> {
    let going = |n: u32| plan.is_erase() || plan.delete.iter().any(|r| r.number == n) || plan.root.as_ref().map(|r| r.number) == Some(n) || (plan.esp_format && plan.esp.as_ref().map(|r| r.number) == Some(n));
    let segs = d
        .parts
        .iter()
        .map(|p| {
            let mut s = seg_of(p);
            if going(p.number) {
                s.kind = SegKind::Going;
            }
            s
        })
        .collect();
    fill_free(d, segs)
}

/// The drive as it will be afterwards.
pub fn bar_after(d: &Disk, plan: &DiskPlan) -> Vec<Seg> {
    if plan.is_erase() {
        let esp = esp_size_for(d.size);
        let first = d.first.max(MIB);
        return vec![
            Seg { start: first, size: esp, kind: SegKind::Startup, label: "Startup".into() },
            Seg { start: first + esp, size: d.end.saturating_sub(first + esp), kind: SegKind::Ours, label: "DiscoveryOS".into() },
        ];
    }
    let mut segs = Vec::new();
    for p in &d.parts {
        if plan.delete.iter().any(|r| r.number == p.number) {
            continue;
        }
        let mut s = seg_of(p);
        if let Some(sh) = plan.shrink.as_ref().filter(|sh| sh.part.number == p.number) {
            s.size = sh.new_size;
        }
        if plan.root.as_ref().map(|r| r.number) == Some(p.number) {
            s.kind = SegKind::Ours;
            s.label = "DiscoveryOS".into();
        }
        if plan.esp.as_ref().map(|r| r.number) == Some(p.number) {
            s.kind = SegKind::Startup;
            s.label = "Startup".into();
        }
        segs.push(s);
    }
    for c in &plan.create {
        let (kind, label) = match c.role.as_str() {
            "esp" => (SegKind::Startup, "Startup"),
            "root" => (SegKind::Ours, "DiscoveryOS"),
            _ => (SegKind::Kept, "Empty partition"),
        };
        segs.push(Seg { start: c.start, size: c.size, kind, label: label.into() });
    }
    fill_free(d, segs)
}

// ------------------------------------------------------------------ setting partitions up by hand

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Left exactly as it is (or, for a new partition, left empty).
    None,
    Esp,
    Root,
}

impl Role {
    pub const ALL: [Role; 3] = [Role::None, Role::Esp, Role::Root];
}

impl std::fmt::Display for Role {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Role::None => "Leave it alone",
            Role::Esp => "Startup (EFI)",
            Role::Root => "DiscoveryOS",
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SlotKind {
    Existing(Part),
    New,
    Free,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    pub kind: SlotKind,
    pub start: u64,
    pub size: u64,
    pub role: Role,
    /// For an existing startup partition: wipe it instead of sharing it.
    pub erase: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Good,
    Warn,
    Bad,
}

/// The working copy of a drive while someone sets its partitions up by hand.
/// Nothing here touches the drive; `plan` turns it into the list of changes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Manual {
    pub slots: Vec<Slot>,
    deleted: Vec<PartRef>,
    /// The deleted partitions in plain words, for the list of what is erased.
    deleted_names: Vec<String>,
    first: u64,
    end: u64,
}

impl Manual {
    pub fn from_disk(d: &Disk) -> Manual {
        let mut m = Manual { slots: Vec::new(), deleted: Vec::new(), deleted_names: Vec::new(), first: d.first, end: d.end };
        for p in &d.parts {
            m.slots.push(Slot { kind: SlotKind::Existing(p.clone()), start: p.start, size: p.size, role: Role::None, erase: false });
        }
        m.tidy();
        m
    }

    /// Rebuild the free stretches between what is kept.
    fn tidy(&mut self) {
        self.slots.retain(|s| s.kind != SlotKind::Free);
        let used = self.slots.iter().map(|s| (s.start, s.start + s.size)).collect();
        for (start, size) in free_between(self.first, self.end, used) {
            if size >= 2 * MIB {
                self.slots.push(Slot { kind: SlotKind::Free, start, size, role: Role::None, erase: false });
            }
        }
        self.slots.sort_by_key(|s| s.start);
    }

    /// Delete an existing partition, or take back a new one.
    pub fn delete(&mut self, i: usize) {
        let Some(s) = self.slots.get(i).cloned() else { return };
        match &s.kind {
            SlotKind::Existing(p) => {
                self.deleted.push(PartRef::of(p));
                self.deleted_names.push(format!("{} ({})", p.what(), util::human_size(p.size)));
            }
            SlotKind::New => {}
            SlotKind::Free => return,
        }
        self.slots.remove(i);
        self.tidy();
    }

    /// Make a new partition at the start of the free stretch `i`.
    pub fn create(&mut self, i: usize, size: u64) {
        let Some(s) = self.slots.get(i).cloned() else { return };
        if s.kind != SlotKind::Free {
            return;
        }
        let size = down(size.min(s.size)).max(MIB);
        self.slots[i] = Slot { kind: SlotKind::New, start: s.start, size, role: Role::None, erase: false };
        self.tidy();
    }

    /// Change the size of a new partition, within the room that follows it.
    pub fn resize(&mut self, i: usize, size: u64) {
        let Some(s) = self.slots.get(i).cloned() else { return };
        if s.kind != SlotKind::New {
            return;
        }
        let room = match self.slots.get(i + 1) {
            Some(n) if n.kind == SlotKind::Free => s.size + n.size,
            _ => s.size,
        };
        self.slots[i].size = down(size.clamp(MIB, room));
        self.tidy();
    }

    pub fn set_role(&mut self, i: usize, role: Role) {
        if role != Role::None {
            // Only one partition can have each purpose.
            for s in self.slots.iter_mut().filter(|s| s.role == role) {
                s.role = Role::None;
            }
        }
        if let Some(s) = self.slots.get_mut(i) {
            if s.kind != SlotKind::Free {
                s.role = role;
                s.erase = false;
            }
        }
    }

    pub fn set_erase(&mut self, i: usize, on: bool) {
        if let Some(s) = self.slots.get_mut(i) {
            s.erase = on;
        }
    }

    fn with(&self, role: Role) -> Option<&Slot> {
        self.slots.iter().find(|s| s.role == role)
    }

    /// The checks shown under the table. Anything `Bad` blocks continuing.
    pub fn checks(&self) -> Vec<(Level, String)> {
        let gb = util::human_size;
        let mut out = Vec::new();
        match self.with(Role::Esp) {
            None => out.push((Level::Bad, "Pick or create a startup (EFI) partition. About 1 GB is right.".to_string())),
            Some(s) if s.size < 260 * MIB => out.push((Level::Bad, format!("The startup partition is only {}. It needs at least 300 MB.", gb(s.size)))),
            Some(s) => {
                let existing = matches!(&s.kind, SlotKind::Existing(_));
                if let (SlotKind::Existing(p), false) = (&s.kind, s.erase) {
                    if p.fstype != "vfat" {
                        out.push((Level::Bad, "That partition is not in the startup format. Tick Erase for it, or pick another.".to_string()));
                    } else {
                        out.push((Level::Good, format!("Startup partition: shared with what is already on it ({})", gb(s.size))));
                    }
                } else {
                    out.push((Level::Good, format!("Startup partition: {}{}", gb(s.size), if existing { ", erased" } else { "" })));
                }
                if s.size < 900 * MIB {
                    out.push((Level::Warn, "A startup partition under 1 GB keeps fewer earlier versions to go back to.".to_string()));
                }
            }
        }
        match self.with(Role::Root) {
            None => out.push((Level::Bad, "Pick or create the partition DiscoveryOS goes on.".to_string())),
            Some(s) if s.size < MIN_SPACE - 2 * GIB => out.push((Level::Bad, format!("The partition for DiscoveryOS is {}. It needs about 25 GB.", gb(s.size)))),
            Some(s) => out.push((Level::Good, format!("DiscoveryOS: {}", gb(s.size)))),
        }
        let erased = self.erased();
        if erased.is_empty() {
            out.push((Level::Good, "Nothing that exists now is erased.".to_string()));
        } else {
            out.push((Level::Warn, format!("Will be erased: {}.", erased.join(", "))));
        }
        out
    }

    /// Everything that loses its contents, in plain words.
    pub fn erased(&self) -> Vec<String> {
        let gb = util::human_size;
        let mut out: Vec<String> = Vec::new();
        for s in &self.slots {
            if let SlotKind::Existing(p) = &s.kind {
                if s.role == Role::Root || (s.role == Role::Esp && s.erase) {
                    out.push(format!("{} ({})", p.what(), gb(p.size)));
                }
            }
        }
        out.extend(self.deleted_names.iter().cloned());
        out
    }

    pub fn ready(&self) -> bool {
        self.checks().iter().all(|c| c.0 != Level::Bad)
    }

    pub fn plan(&self) -> DiskPlan {
        let mut plan = DiskPlan { mode: "manual".into(), delete: self.deleted.clone(), ..Default::default() };
        for s in &self.slots {
            match (&s.kind, s.role) {
                (SlotKind::New, role) => plan.create.push(NewPart {
                    start: s.start,
                    size: s.size,
                    role: match role {
                        Role::Esp => "esp",
                        Role::Root => "root",
                        Role::None => "",
                    }
                    .into(),
                }),
                (SlotKind::Existing(p), Role::Esp) => {
                    plan.esp = Some(PartRef::of(p));
                    plan.esp_format = s.erase;
                }
                (SlotKind::Existing(p), Role::Root) => plan.root = Some(PartRef::of(p)),
                _ => {}
            }
        }
        plan
    }
}

// ------------------------------------------------------------------ reading a drive (needs root)

fn num(v: &Value, key: &str) -> u64 {
    match v.get(key) {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("")
}

/// Turn `sfdisk --json` output into a drive. `size` is the drive's full size in bytes.
pub fn disk_from(path: &str, size: u64, sfdisk_json: &str) -> Disk {
    let mut d = Disk { path: path.to_string(), size, table: String::new(), first: MIB, end: down(size), parts: Vec::new() };
    let Ok(v) = serde_json::from_str::<Value>(sfdisk_json) else { return d };
    let Some(t) = v.get("partitiontable") else { return d };
    d.table = text(t, "label").to_string();
    let sector = num(t, "sectorsize").max(512);
    if d.table == "gpt" {
        d.first = (num(t, "firstlba") * sector).max(MIB);
        let last = num(t, "lastlba");
        if last > 0 {
            d.end = down((last + 1) * sector);
        }
    }
    if let Some(parts) = t.get("partitions").and_then(|p| p.as_array()) {
        for p in parts {
            let node = text(p, "node").to_string();
            let digits: String = node.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<String>().chars().rev().collect();
            d.parts.push(Part {
                number: digits.parse().unwrap_or(0),
                node,
                start: num(p, "start") * sector,
                size: num(p, "size") * sector,
                ptype: text(p, "type").to_lowercase(),
                name: text(p, "name").to_string(),
                ..Default::default()
            });
        }
    }
    d.parts.sort_by_key(|p| p.start);
    d
}

fn is_block(path: &str) -> bool {
    use std::os::unix::fs::FileTypeExt;
    std::fs::metadata(path).map(|m| m.file_type().is_block_device()).unwrap_or(false)
}

fn blkid_fields(out: &str) -> (String, String) {
    let get = |key: &str| out.lines().find_map(|l| l.strip_prefix(key)).unwrap_or("").trim().to_string();
    (get("TYPE="), get("LABEL="))
}

/// Read a drive's partitions and what is on each. Works on a real drive and,
/// for rehearsals, on an image file.
pub fn read_disk(path: &str) -> Result<Disk> {
    let size = if is_block(path) {
        util::run_ok(&["blockdev", "--getsize64", path])?.trim().parse().unwrap_or(0)
    } else {
        std::fs::metadata(path)?.len()
    };
    if size == 0 {
        bail!("could not read the size of {path}");
    }
    let json = util::run(&["sfdisk", "--json", path]).map(|o| o.out).unwrap_or_default();
    let mut d = disk_from(path, size, &json);
    for p in d.parts.iter_mut() {
        let out = if is_block(&p.node) {
            util::run(&["blkid", "-p", "-o", "export", &p.node])
        } else {
            util::run(&["blkid", "-p", "-O", &p.start.to_string(), "-S", &p.size.to_string(), "-o", "export", path])
        };
        if let Ok(o) = out {
            let (fstype, label) = blkid_fields(&o.out);
            p.fstype = fstype;
            p.label = label;
        }
    }
    Ok(d)
}

/// Pull the smallest possible size out of what `ntfsresize --info` prints.
pub fn ntfs_min_from(out: &str) -> Option<u64> {
    let at = out.find("You might resize at ")?;
    out[at + 20..].split_whitespace().next()?.parse().ok()
}

/// Why Windows cannot be shrunk right now, from what ntfsresize printed.
pub fn ntfs_problem_from(out: &str) -> String {
    let low = out.to_lowercase();
    if low.contains("hibernat") || low.contains("fast restart") || low.contains("unsafe state") {
        "Windows was not shut down completely (Fast Startup or hibernation is on). Start Windows, hold Shift while you click Shut down, then come back.".into()
    } else if low.contains("chkdsk") || low.contains("inconsistent") || low.contains("scheduled for check") || low.contains("dirty") {
        "Windows wants to check this drive first. Start Windows once, let it finish checking, shut it down, then come back.".into()
    } else if low.contains("bitlocker") || low.contains("encrypted") {
        "This Windows partition is locked with BitLocker, so it can only be made smaller from inside Windows.".into()
    } else {
        "Windows on this drive could not be read, so it cannot be made smaller from here.".into()
    }
}

/// Is Windows only asleep on this partition (Fast Startup, hibernation)?
pub fn ntfs_asleep(node: &str) -> bool {
    discovery_core::ntfs::left(Path::new(node)) == Some(discovery_core::ntfs::Left::Asleep)
}

/// Ask how small a Windows partition can go. `node` must be a block device.
pub fn probe_ntfs(node: &str) -> (u64, String) {
    // ntfsresize has words for a Windows that is only asleep, but never looks:
    // it made the drive smaller under it, and threw its log away (found for 5.187).
    if ntfs_asleep(node) {
        return (0, ntfs_problem_from("hibernated"));
    }
    match util::run(&["ntfsresize", "--info", "--no-progress-bar", node]) {
        Ok(o) => {
            let all = format!("{}\n{}", o.out, o.err);
            match (o.code, ntfs_min_from(&all)) {
                (0, Some(min)) => (min, String::new()),
                _ => (0, ntfs_problem_from(&all)),
            }
        }
        Err(_) => (0, "The tool that resizes Windows partitions is missing.".into()),
    }
}

/// Windows 10 or 11, from the build number kept in Windows' SOFTWARE
/// registry file. Looks for the "CurrentBuildNumber" value records directly,
/// so the file never has to be understood as a whole.
pub fn windows_from_hive(hive: &[u8]) -> Option<String> {
    const NAME: &[u8] = b"CurrentBuildNumber";
    const BINS: usize = 4096;
    let u32_at = |at: usize| hive.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let mut best: Option<u32> = None;
    let mut at = 0;
    while let Some(i) = hive[at..].windows(NAME.len()).position(|w| w == NAME) {
        let name_at = at + i;
        at = name_at + NAME.len();
        // A value record ("vk") keeps its name 20 bytes after its signature.
        let Some(vk) = name_at.checked_sub(0x14) else { continue };
        if hive.get(vk..vk + 2) != Some(b"vk") || hive.get(vk + 2..vk + 4) != Some(&(NAME.len() as u16).to_le_bytes()) {
            continue;
        }
        let (Some(len), Some(off)) = (u32_at(vk + 4), u32_at(vk + 8)) else { continue };
        if len & 0x8000_0000 != 0 || len > 64 {
            continue;
        }
        // The text lives in its own cell: a 4-byte size, then UTF-16 letters.
        let start = BINS + off + 4;
        let Some(data) = hive.get(start..start + len) else { continue };
        let digits: String = data.chunks(2).map(|c| c[0] as char).take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(n) = digits.parse::<u32>() {
            best = best.max(Some(n));
        }
    }
    match best? {
        n if n >= 22000 => Some("Windows 11".into()),
        n if n >= 10240 => Some("Windows 10".into()),
        _ => None,
    }
}

/// The NAME line of an os-release file.
pub fn os_release_name(text: &str) -> Option<String> {
    let line = text.lines().find(|l| l.starts_with("NAME="))?;
    let v = line[5..].trim().trim_matches('"').trim_matches('\'').trim();
    (!v.is_empty()).then(|| v.to_string())
}

/// The most of a file read from another system's partition.
const PROBE_MAX: u64 = 64 * 1024;

/// A small text file of the system mounted at `root`, read as that system
/// would see it (5.84): a link inside it is followed within it, never out to
/// this computer's own files (such as an endless /dev/zero), and only the
/// first PROBE_MAX bytes of a plain file are read.
pub fn read_within(root: &Path, rel: &str) -> Option<String> {
    use std::io::Read;
    let mut p = PathBuf::from(rel.trim_start_matches('/'));
    for _ in 0..8 {
        // Resolve the folders on the way lexically inside root, then the last name.
        let mut clean = PathBuf::new();
        for c in p.components() {
            match c {
                std::path::Component::ParentDir => {
                    clean.pop();
                }
                std::path::Component::Normal(n) => clean.push(n),
                _ => {}
            }
        }
        let full = root.join(&clean);
        // A folder on the way that is a link is not followed at all.
        let mut at = root.to_path_buf();
        for c in clean.parent().unwrap_or(Path::new("")).components() {
            at.push(c);
            if std::fs::symlink_metadata(&at).map(|m| !m.is_dir()).unwrap_or(true) {
                return None;
            }
        }
        let m = std::fs::symlink_metadata(&full).ok()?;
        if m.file_type().is_symlink() {
            let to = std::fs::read_link(&full).ok()?;
            p = if to.is_absolute() { to.strip_prefix("/").ok()?.to_path_buf() } else { clean.parent().unwrap_or(Path::new("")).join(to) };
            continue;
        }
        if !m.is_file() {
            return None;
        }
        use std::os::unix::fs::OpenOptionsExt;
        let f = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(&full).ok()?;
        let mut buf = Vec::new();
        f.take(PROBE_MAX).read_to_end(&mut buf).ok()?;
        return Some(String::from_utf8_lossy(&buf).to_string());
    }
    None
}

/// Which system is on a partition, looked at without changing anything.
fn probe_os(node: &str, fstype: &str) -> String {
    if fstype == "ntfs" {
        // A failing drive must not leave the drive step waiting: everything here has a time limit.
        let out = std::process::Command::new("timeout")
            .args(["20", "ntfscat", node, "Windows/System32/config/SOFTWARE"])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output();
        return out.ok().filter(|o| o.status.success()).and_then(|o| windows_from_hive(&o.stdout)).unwrap_or_default();
    }
    // Mount options that never write, not even to replay a journal.
    let opts = match fstype {
        "ext4" | "ext3" => "ro,noload,nodev,nosuid,noexec",
        "btrfs" => "ro,rescue=nologreplay,nodev,nosuid,noexec",
        "xfs" => "ro,norecovery,nodev,nosuid,noexec",
        _ => return String::new(),
    };
    let dir = format!("/run/discovery-probe-{}", std::process::id());
    if std::fs::create_dir_all(&dir).is_err() {
        return String::new();
    }
    let mut name = String::new();
    if util::run(&["timeout", "20", "mount", "-t", fstype, "-o", opts, node, &dir]).map(|o| o.code == 0).unwrap_or(false) {
        // Btrfs systems usually live in a subvolume such as "@" or "root".
        for sub in ["", "@/", "root/", "@rootfs/"] {
            for f in ["usr/lib/os-release", "etc/os-release"] {
                if let Some(n) = read_within(Path::new(&format!("{dir}/{sub}")), f).and_then(|t| os_release_name(&t)) {
                    name = n;
                    break;
                }
            }
            if !name.is_empty() {
                break;
            }
            // Fedora Atomic, Bazzite, Bluefin and other ostree systems keep
            // theirs inside ostree/deploy/OS/deploy/HASH.0/ (build 5.32).
            if let Some(n) = ostree_name(&Path::new(&dir).join(sub)) {
                name = n;
                break;
            }
        }
        // If a normal unmount fails, detach it anyway so the drive is never left busy.
        if !util::run(&["timeout", "20", "umount", &dir]).map(|o| o.code == 0).unwrap_or(false) {
            let _ = util::run(&["umount", "-l", &dir]);
        }
    }
    let _ = std::fs::remove_dir(&dir);
    name
}

/// The system name inside an ostree deployment folder, if there is one.
fn ostree_name(top: &Path) -> Option<String> {
    let osdirs = std::fs::read_dir(top.join("ostree/deploy")).ok()?;
    for os in osdirs.flatten() {
        let Ok(deps) = std::fs::read_dir(os.path().join("deploy")) else { continue };
        for dep in deps.flatten() {
            if let Some(n) = read_within(&dep.path(), "usr/lib/os-release").and_then(|t| os_release_name(&t)) {
                return Some(n);
            }
        }
    }
    None
}

/// Read a drive and, for Windows partitions, how small each can go. This is
/// what the window asks the root helper for when a drive is picked.
pub fn probe(path: &str) -> Result<Disk> {
    let mut d = read_disk(path)?;
    let image = !is_block(path);
    for p in d.parts.iter_mut().filter(|p| p.fstype == "ntfs" && !p.is_small_system()) {
        let (node, temp) = if image {
            match util::run_ok(&["losetup", "--find", "--show", "-r", "-o", &p.start.to_string(), "--sizelimit", &p.size.to_string(), path]) {
                Ok(dev) => (dev.trim().to_string(), true),
                Err(_) => continue,
            }
        } else {
            (p.node.clone(), false)
        };
        let (min, problem) = probe_ntfs(&node);
        p.ntfs_min = min;
        p.problem = problem;
        p.os = probe_os(&node, "ntfs");
        if temp {
            let _ = util::run(&["losetup", "-d", &node]);
        }
    }
    if !image {
        for p in d.parts.iter_mut().filter(|p| matches!(p.fstype.as_str(), "ext4" | "ext3" | "btrfs" | "xfs")) {
            p.os = probe_os(&p.node, &p.fstype.clone());
        }
    }
    Ok(d)
}

pub fn exists(path: &str) -> bool {
    Path::new(path).exists()
}

/// A made-up drive with Windows on it, for looking at the screens without a drive.
pub fn demo_disk(path: &str, size: u64, windows: bool) -> Disk {
    let mut d = Disk { path: path.into(), size, table: "gpt".into(), first: MIB, end: down(size) - MIB, parts: Vec::new() };
    let mut at = MIB;
    let add = |number: u32, size: u64, ptype: &str, fstype: &str, label: &str, at: &mut u64| {
        let p = Part { number, node: format!("{path}p{number}"), start: *at, size, ptype: ptype.into(), fstype: fstype.into(), label: label.into(), ..Default::default() };
        *at += size;
        p
    };
    if windows {
        let basic = "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7";
        d.parts.push(add(1, 260 * MIB, T_ESP, "vfat", "SYSTEM", &mut at));
        d.parts.push(add(2, 16 * MIB, T_MSR, "", "", &mut at));
        let win = down(size * 62 / 100);
        let mut p = add(3, win, basic, "ntfs", "Windows", &mut at);
        p.ntfs_min = size * 21 / 100;
        d.parts.push(p);
        let data = down(size * 30 / 100);
        d.parts.push(add(4, data, basic, "ntfs", "Games", &mut at));
        let rest = d.end - at - GIB;
        at += rest;
        d.parts.push(add(5, GIB, T_RECOVERY, "ntfs", "", &mut at));
    } else {
        d.parts.push(add(1, down(size) - 3 * MIB, "0fc63daf-8483-4772-8e79-3d69d8477de4", "ext4", "storage", &mut at));
    }
    d
}

#[cfg(test)]
mod tests {
    #[test]
    fn another_systems_files_are_read_within_it() {
        use std::os::unix::fs::symlink;
        let r = std::env::temp_dir().join(format!("discovery-within-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&r);
        std::fs::create_dir_all(r.join("usr/lib")).unwrap();
        std::fs::create_dir_all(r.join("etc")).unwrap();
        std::fs::write(r.join("usr/lib/os-release"), "NAME=\"Fedora Linux\"\n").unwrap();
        // Arch's own way: a relative link.
        symlink("../usr/lib/os-release", r.join("etc/os-release")).unwrap();
        assert_eq!(read_within(&r, "etc/os-release").and_then(|t| os_release_name(&t)).as_deref(), Some("Fedora Linux"));
        // An absolute link means that system's own file, not this computer's.
        std::fs::remove_file(r.join("etc/os-release")).unwrap();
        symlink("/usr/lib/os-release", r.join("etc/os-release")).unwrap();
        assert_eq!(read_within(&r, "etc/os-release").and_then(|t| os_release_name(&t)).as_deref(), Some("Fedora Linux"));
        std::fs::remove_file(r.join("etc/os-release")).unwrap();
        symlink("/dev/zero", r.join("etc/os-release")).unwrap();
        assert!(read_within(&r, "etc/os-release").is_none());
        // A folder on the way that is a link out is not followed.
        std::fs::remove_dir_all(r.join("usr/lib")).unwrap();
        symlink("/usr/lib", r.join("usr/lib")).unwrap();
        assert!(read_within(&r, "usr/lib/os-release").is_none());
        // A huge file: only the start is read.
        std::fs::remove_file(r.join("usr/lib")).unwrap();
        std::fs::create_dir_all(r.join("usr/lib")).unwrap();
        std::fs::write(r.join("usr/lib/os-release"), "NAME=Big\n".repeat(100_000)).unwrap();
        assert!(read_within(&r, "usr/lib/os-release").unwrap().len() as u64 <= PROBE_MAX);
        let _ = std::fs::remove_dir_all(&r);
    }

    use super::*;

    fn windows_disk() -> Disk {
        // 500 GB: startup 100 MB, reserved 16 MB, Windows ~ 450 GB (120 GB used), recovery 1 GB.
        let json = r#"{"partitiontable":{"label":"gpt","id":"X","device":"/dev/nvme0n1","unit":"sectors","firstlba":34,"lastlba":976773134,"sectorsize":512,"partitions":[
          {"node":"/dev/nvme0n1p1","start":2048,"size":204800,"type":"C12A7328-F81F-11D2-BA4B-00A0C93EC93B","uuid":"A","name":"EFI system partition"},
          {"node":"/dev/nvme0n1p2","start":206848,"size":32768,"type":"E3C9E316-0B5C-4DB8-817D-F92DF00215AE","uuid":"B","name":"Microsoft reserved partition"},
          {"node":"/dev/nvme0n1p3","start":239616,"size":974434304,"type":"EBD0A0A2-B9E5-4433-87C0-68B6B72699C7","uuid":"C","name":"Basic data partition"},
          {"node":"/dev/nvme0n1p4","start":974673920,"size":2097152,"type":"DE94BBA4-06D1-4D40-A16A-BFD50179D6AC","uuid":"D"}]}}"#;
        let mut d = disk_from("/dev/nvme0n1", 500_107_862_016, json);
        d.parts[0].fstype = "vfat".into();
        d.parts[2].fstype = "ntfs".into();
        d.parts[2].ntfs_min = 120 * GIB;
        d.parts[3].fstype = "ntfs".into();
        d
    }

    #[test]
    fn reads_a_table() {
        let d = windows_disk();
        assert_eq!(d.table, "gpt");
        assert_eq!(d.parts.len(), 4);
        assert_eq!(d.parts[2].number, 3);
        assert_eq!(d.parts[2].start, 239616 * 512);
        assert!(d.parts[0].is_esp() && d.parts[2].is_windows() && !d.parts[3].is_windows());
        assert_eq!(d.parts[3].what(), "Windows recovery");
        assert!(d.has_windows() && !d.has_bitlocker());
        // Only slivers are unused.
        assert!(d.free().iter().all(|f| f.1 < 4 * MIB), "{:?}", d.free());
        assert!(plan_free(&d).is_none());
    }

    /// Cloned and converted drives have partitions that start between two
    /// whole mebibytes. The installer offered the room and then refused.
    #[test]
    fn next_to_windows_on_a_cloned_drive() {
        let mut d = windows_disk();
        let p = d.parts.iter_mut().find(|p| p.number == 3).unwrap();
        p.start += 63 * 512;
        p.size -= 63 * 512;
        let p = p.clone();
        let plan = plan_alongside(&d, 3, 100 * GIB).unwrap();
        validate(&d, &plan).unwrap();
        let (s, esp) = (plan.shrink.as_ref().unwrap(), plan.new_with("esp").unwrap());
        assert_ne!(s.new_size % MIB, 0);
        assert_eq!(esp.start % MIB, 0);
        assert_eq!(p.start + s.new_size, esp.start);
    }

    #[test]
    fn next_to_windows() {
        let d = windows_disk();
        let p = d.windows_part().unwrap();
        let (least, most) = alongside_range(p).unwrap();
        assert_eq!(least, MIN_SPACE);
        assert!(most > 250 * GIB && most <= p.size - 145 * GIB);
        let plan = plan_alongside(&d, 3, 100 * GIB).unwrap();
        validate(&d, &plan).unwrap();
        let s = plan.shrink.as_ref().unwrap();
        assert_eq!(s.new_size % MIB, 0);
        let (esp, root) = (plan.new_with("esp").unwrap(), plan.new_with("root").unwrap());
        assert_eq!(esp.size, 2 * GIB);
        assert_eq!(esp.start, p.start + s.new_size);
        assert_eq!(root.start, esp.start + esp.size);
        assert_eq!(root.start + root.size, down(p.end()));
        assert_eq!(esp.size + root.size, 100 * GIB);
        // Asking for too much or too little is pulled into range.
        assert_eq!(plan_alongside(&d, 3, GIB).unwrap().root_size() + GIB, MIN_SPACE);
        let big = plan_alongside(&d, 3, 4000 * GIB).unwrap();
        assert!(big.shrink.unwrap().new_size >= 145 * GIB);
        // The pictures and words.
        let l = lines(&d, &plan);
        assert_eq!(l[0].0, Tag::Shrink);
        assert!(l.iter().any(|x| x.0 == Tag::Add && x.1.starts_with("DiscoveryOS (")));
        assert!(l.iter().any(|x| x.0 == Tag::Keep));
        assert!(!l.iter().any(|x| x.0 == Tag::Erase));
        let after = bar_after(&d, &plan);
        assert_eq!(after.iter().filter(|s| s.kind == SegKind::Ours).count(), 1);
        assert!(after.windows(2).all(|w| w[0].start + w[0].size <= w[1].start + MIB));
    }

    #[test]
    fn a_small_windows_still_gets_a_sound_slider() {
        // The slider on the drive step moves in whole GiB from least to most,
        // rounded down, so its low end is only right while this holds.
        assert_eq!(MIN_SPACE % GIB, 0);
        let mut d = windows_disk();
        // Windows can spare 25 GiB and a little: the slider has a single stop.
        d.parts[2].ntfs_min = d.parts[2].size - WINDOWS_ROOM - MIN_SPACE - 300 * MIB;
        let (least, most) = alongside_range(&d.parts[2]).unwrap();
        assert_eq!((least / GIB, most / GIB), (25, 25));
        let plan = plan_alongside(&d, 3, 25 * GIB).unwrap();
        validate(&d, &plan).unwrap();
        assert_eq!(plan.root_size() + GIB, 25 * GIB);
        assert!(plan.shrink.unwrap().new_size >= d.parts[2].ntfs_min + WINDOWS_ROOM);
        // A little less to spare and it is not offered at all, rather than offered and refused.
        d.parts[2].ntfs_min += 301 * MIB;
        assert!(alongside_range(&d.parts[2]).is_none());
        assert!(plan_alongside(&d, 3, 25 * GIB).is_none());
    }

    #[test]
    fn windows_that_cannot_shrink() {
        let mut d = windows_disk();
        d.parts[2].ntfs_min = d.parts[2].size - 30 * GIB;
        assert!(alongside_range(&d.parts[2]).is_none());
        d.parts[2].ntfs_min = 100 * GIB;
        d.parts[2].problem = "hibernated".into();
        assert!(alongside_range(&d.parts[2]).is_none());
        d.parts[2].problem.clear();
        d.parts[2].fstype = "BitLocker".into();
        assert!(alongside_range(&d.parts[2]).is_none() && d.has_bitlocker());
    }

    #[test]
    fn replace_and_free() {
        let mut d = windows_disk();
        let plan = plan_replace(&d, 3).unwrap();
        validate(&d, &plan).unwrap();
        assert_eq!(plan.delete.len(), 1);
        assert!(plan.new_with("esp").unwrap().start >= d.parts[2].start);
        assert!(plan_replace(&d, 1).is_none(), "the startup partition is never offered");
        assert!(plan_replace(&d, 4).is_none(), "too small");
        assert!(lines(&d, &plan).iter().any(|x| x.0 == Tag::Erase && x.1.starts_with("Windows")));
        // Shrink Windows inside Windows first: the freed space can then be used as it is.
        d.parts[2].size -= 80 * GIB;
        let free = plan_free(&d).unwrap();
        validate(&d, &free).unwrap();
        assert!(free.delete.is_empty() && free.shrink.is_none());
        assert_eq!(free.root_size() + 2 * GIB, 80 * GIB);
        assert!(bar_now(&d, &free).iter().any(|s| s.kind == SegKind::Free));
    }

    #[test]
    fn a_changed_drive_is_refused() {
        let d = windows_disk();
        let plan = plan_alongside(&d, 3, 60 * GIB).unwrap();
        let mut other = d.clone();
        other.parts[2].size -= 512;
        assert!(validate(&other, &plan).is_err());
        let mut bad = plan.clone();
        bad.create[1].size += GIB;
        assert!(validate(&d, &bad).is_err(), "overlaps the recovery partition");
        let mut bad = plan.clone();
        bad.create.remove(0);
        assert!(validate(&d, &bad).is_err(), "no startup partition");
        let mut old = d.clone();
        old.table = "dos".into();
        assert!(validate(&old, &plan).is_err());
        assert!(validate(&old, &DiskPlan::erase()).is_ok());
    }

    #[test]
    fn by_hand() {
        let d = windows_disk();
        let mut m = Manual::from_disk(&d);
        assert_eq!(m.slots.iter().filter(|s| matches!(s.kind, SlotKind::Existing(_))).count(), 4);
        assert!(!m.ready());
        // A 100 MB startup partition, as Windows makes, is too small to share.
        m.set_role(0, Role::Esp);
        m.set_role(2, Role::Root);
        assert!(!m.ready());
        assert!(m.checks().iter().any(|c| c.0 == Level::Bad && c.1.contains("at least 300 MB")));
        // A roomier one can be shared; Windows is replaced.
        let mut roomy = d.clone();
        roomy.parts.remove(1);
        roomy.parts[0].size = 600 * MIB;
        roomy.parts[1].start += 600 * MIB;
        roomy.parts[1].size -= 600 * MIB;
        let mut m = Manual::from_disk(&roomy);
        m.set_role(0, Role::Esp);
        let win = m.slots.iter().position(|s| matches!(&s.kind, SlotKind::Existing(p) if p.is_windows())).unwrap();
        m.set_role(win, Role::Root);
        assert!(m.ready(), "{:?}", m.checks());
        assert!(m.checks().iter().any(|c| c.0 == Level::Warn && c.1.contains("under 1 GB")));
        assert_eq!(m.erased().len(), 1);
        let plan = m.plan();
        validate(&roomy, &plan).unwrap();
        assert!(plan.shares_esp() && plan.root.is_some() && plan.create.is_empty());
        let l = lines(&roomy, &plan);
        assert!(l.iter().any(|x| x.0 == Tag::Keep && x.1.contains("shared")));

        // Delete Windows, then make a startup partition and a system partition in its place.
        let mut m = Manual::from_disk(&d);
        m.delete(2);
        let free = m.slots.iter().position(|s| s.kind == SlotKind::Free && s.size > GIB).unwrap();
        m.create(free, GIB);
        m.set_role(free, Role::Esp);
        let free = m.slots.iter().position(|s| s.kind == SlotKind::Free && s.size > GIB).unwrap();
        m.create(free, 200 * GIB);
        m.set_role(free, Role::Root);
        assert!(m.ready(), "{:?}", m.checks());
        let plan = m.plan();
        validate(&d, &plan).unwrap();
        assert_eq!(plan.delete.len(), 1);
        assert_eq!(plan.root_size(), 200 * GIB);
        // A purpose belongs to one partition only.
        m.set_role(0, Role::Esp);
        assert_eq!(m.slots.iter().filter(|s| s.role == Role::Esp).count(), 1);
        // Resize the new system partition, then take it back.
        let i = m.slots.iter().position(|s| s.role == Role::Root).unwrap();
        m.resize(i, 10 * GIB);
        assert!(!m.ready());
        m.delete(i);
        assert!(m.slots.iter().all(|s| s.role != Role::Root));
        // An existing partition in the wrong format cannot be shared as the startup partition.
        let mut m = Manual::from_disk(&d);
        m.set_role(3, Role::Esp);
        assert!(m.checks().iter().any(|c| c.0 == Level::Bad));
    }

    #[test]
    fn what_ntfsresize_says() {
        let ok = "Checking filesystem consistency ...\nCluster size       : 4096 bytes\nYou might resize at 5372022784 bytes or 5373 MB (freeing 4627 MB).\nPlease make a test run using both the -n and -s options before real resizing!\n";
        assert_eq!(ntfs_min_from(ok), Some(5372022784));
        assert!(ntfs_problem_from("The NTFS partition is hibernated. Please resume Windows").contains("Fast Startup"));
        assert!(ntfs_problem_from("ERROR: Volume is scheduled for check.\nRun chkdsk /f and please try again").contains("check this drive"));
        assert_eq!(ntfs_min_from("nothing"), None);
    }

    #[test]
    fn made_up_drive_is_sound() {
        let d = demo_disk("/dev/demo0", 1_000_204_886_016, true);
        assert!(d.has_windows());
        let plan = plan_alongside(&d, 3, 200 * GIB).unwrap();
        validate(&d, &plan).unwrap();
        assert!(plan_replace(&d, 4).is_some());
    }

    #[test]
    fn windows_version_from_its_registry() {
        // A made-up SOFTWARE file: one value record and the cell holding its text.
        let mut hive = vec![0u8; 4096 + 512];
        let vk = 4096 + 64;
        hive[vk..vk + 2].copy_from_slice(b"vk");
        hive[vk + 2..vk + 4].copy_from_slice(&18u16.to_le_bytes());
        let text: Vec<u8> = "22631\0".encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        hive[vk + 4..vk + 8].copy_from_slice(&(text.len() as u32).to_le_bytes());
        hive[vk + 8..vk + 12].copy_from_slice(&256u32.to_le_bytes());
        hive[vk + 0x14..vk + 0x14 + 18].copy_from_slice(b"CurrentBuildNumber");
        hive[4096 + 256 + 4..4096 + 256 + 4 + text.len()].copy_from_slice(&text);
        assert_eq!(windows_from_hive(&hive).as_deref(), Some("Windows 11"));
        let ten: Vec<u8> = "19045\0".encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        hive[4096 + 256 + 4..4096 + 256 + 4 + ten.len()].copy_from_slice(&ten);
        assert_eq!(windows_from_hive(&hive).as_deref(), Some("Windows 10"));
        assert_eq!(windows_from_hive(b"CurrentBuildNumber with no record around it"), None);
    }

    #[test]
    fn ostree_systems_are_named() {
        let top = std::env::temp_dir().join(format!("dos-ostree-{}", std::process::id()));
        let dep = top.join("ostree/deploy/fedora/deploy/abc123.0/usr/lib");
        std::fs::create_dir_all(&dep).unwrap();
        std::fs::write(dep.join("os-release"), "NAME=\"Fedora Linux\"\nVARIANT=\"COSMIC Atomic\"\n").unwrap();
        assert_eq!(ostree_name(&top).as_deref(), Some("Fedora Linux"));
        assert_eq!(ostree_name(&top.join("nothing")), None);
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn linux_name_from_os_release() {
        assert_eq!(os_release_name("NAME=\"Fedora Linux\"\nVERSION=\"43\"\n").as_deref(), Some("Fedora Linux"));
        assert_eq!(os_release_name("ID=arch\nNAME=Arch Linux\n").as_deref(), Some("Arch Linux"));
        assert_eq!(os_release_name("PRETTY_NAME=x\n"), None);
        let mut d = demo_disk("/dev/x", 500 * GIB, true);
        assert_eq!(d.windows_name(), "Windows");
        d.parts.iter_mut().find(|p| p.is_windows()).unwrap().os = "Windows 11".into();
        assert_eq!(d.windows_name(), "Windows 11");
        assert_eq!(d.systems(), vec!["Windows 11".to_string()]);
        assert_eq!(d.linux_name(), None);
    }
}
