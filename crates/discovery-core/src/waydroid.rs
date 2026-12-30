//! Android's system image, fetched so that a dropped connection carries on
//! from where it stopped (5.62).
//!
//! `waydroid init` downloads two images (about 1 GB together) by itself, with
//! no time limit and no way to carry on: a phone hotspot that drops once
//! means the whole gigabyte again, and a connection that ends early leaves a
//! file whose checksum is wrong. So the images are fetched here first, the
//! way every other big download is (curl, carrying on, with progress for
//! Ground Control), checked against the checksum Waydroid's own list gives,
//! unpacked, and noted in Waydroid's settings file exactly as Waydroid notes
//! them. `waydroid init` then finds nothing newer to download and only does
//! the rest of its set-up. If anything here is not as expected, nothing is
//! lost: `waydroid init` downloads the images itself as before.

use crate::util::{self, Context, Result};
use std::path::{Path, PathBuf};

pub const WORK: &str = "/var/lib/waydroid";
const CACHE: &str = "/var/cache/discovery/android-image";
const CHANNELS: &str = "/usr/share/waydroid-extra/channels.cfg";
/// Room the images need while they are unpacked, beside the download.
const NEED_FREE: u64 = 4 << 30;

/// Where Waydroid looks for its images (its own defaults, or the file a
/// distribution ships to change them).
#[derive(Debug, Clone, PartialEq)]
pub struct Channels {
    pub system: String,
    pub vendor: String,
    pub rom: String,
}

/// The value of `key` in an ini-style file ("key = value"), whatever section.
pub fn ini_value(text: &str, key: &str) -> Option<String> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim().to_string())
}

pub fn channels(cfg: &str) -> Channels {
    let get = |k: &str, d: &str| {
        ini_value(cfg, k)
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| d.to_string())
    };
    Channels {
        system: get("system_channel", "https://ota.waydro.id/system"),
        vendor: get("vendor_channel", "https://ota.waydro.id/vendor"),
        rom: get("rom_type", "lineage"),
    }
}

/// The two lists Waydroid reads on an ordinary computer: (system, vendor).
pub fn ota_urls(ch: &Channels, gapps: bool) -> (String, String) {
    (
        format!(
            "{}/{}/waydroid_x86_64/{}.json",
            ch.system,
            ch.rom,
            if gapps { "GAPPS" } else { "VANILLA" }
        ),
        format!("{}/waydroid_x86_64/MAINLINE.json", ch.vendor),
    )
}

/// One image a list offers.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub url: String,
    pub file: String,
    pub sha256: String,
    pub datetime: u64,
}

/// The image Waydroid would take from a list: the first one in it.
pub fn newest(json: &str) -> Option<Image> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let r = v["response"].as_array()?.first()?;
    let im = Image {
        url: r["url"].as_str()?.to_string(),
        file: r["filename"].as_str()?.to_string(),
        sha256: r["id"].as_str()?.to_lowercase(),
        datetime: r["datetime"].as_u64()?,
    };
    let plain = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
            && !s.starts_with('.')
    };
    (im.url.starts_with("https://")
        && plain(&im.file)
        && im.sha256.len() == 64
        && im.sha256.chars().all(|c| c.is_ascii_hexdigit())
        && im.datetime > 0)
        .then_some(im)
}

/// Android is fully set up: both images are there, and Waydroid noted them
/// (it does that only after an image is unpacked whole) and wrote its own
/// files. A set-up cut short by a restart leaves half of this, and used to
/// count as done because one image file was there.
pub fn ready(root: &Path) -> bool {
    let w = root.join(WORK.trim_start_matches('/'));
    let cfg = util::read_opt(&w.join("waydroid.cfg")).unwrap_or_default();
    let noted = |k: &str| ini_value(&cfg, k).is_some_and(|v| v != "0" && !v.is_empty());
    let images = ini_value(&cfg, "images_path")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| root.join(p.strip_prefix("/").unwrap_or(&p)))
        .unwrap_or_else(|| w.join("images"));
    // Images that came with the system (not downloaded) have no dates.
    let own = images == w.join("images");
    images.join("system.img").exists()
        && images.join("vendor.img").exists()
        && w.join("waydroid_base.prop").is_file()
        && (!own || (noted("system_datetime") && noted("vendor_datetime")))
}

/// The kernel can run Android's "binder" at all. Only when this is false is
/// a failed set-up blamed on the computer.
pub fn kernel_can() -> bool {
    Path::new("/dev/binderfs").exists()
        || Path::new("/dev/binder").exists()
        || util::read_opt(Path::new("/proc/filesystems")).is_some_and(|t| {
            t.lines()
                .any(|l| l.split_whitespace().last() == Some("binder"))
        })
        || util::run(&["modprobe", "-n", "-q", "binder_linux"])
            .map(|o| o.code == 0)
            .unwrap_or(false)
}

/// Write keys into a section of Waydroid's settings file the way Waydroid
/// does (Python's configparser), keeping everything else in it.
fn note_in_cfg(cfg: &Path, section: &str, pairs: &[(&str, &str)]) -> Result<()> {
    const PY: &str = "import configparser,os,sys\nf,sec=sys.argv[1],sys.argv[2]\nc=configparser.ConfigParser()\nc.read(f)\nif sec not in c: c[sec]={}\na=sys.argv[3:]\nfor i in range(0,len(a),2): c[sec][a[i]]=a[i+1]\nwith open(f+'.new','w') as o: c.write(o)\nos.chmod(f+'.new',0o644)\nos.replace(f+'.new',f)\n";
    let mut argv = vec!["python3", "-I", "-c", PY, util::path_str(cfg), section];
    for (k, v) in pairs {
        argv.push(k);
        argv.push(v);
    }
    util::run_ok(&argv).map(|_| ())
}

/// A computer whose only graphics card is an NVIDIA one. Android can't draw
/// through NVIDIA's driver: its windows stay black or it never starts. It
/// can draw with the processor instead (slower, but it works).
pub fn only_nvidia(drm: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir(drm) else {
        return false;
    };
    let vendors: Vec<String> = rd
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.starts_with("card") && !n.contains('-')
        })
        .filter_map(|e| {
            std::fs::read_to_string(e.path().join("device/vendor"))
                .ok()
                .map(|v| v.trim().to_string())
        })
        .collect();
    vendors.iter().any(|v| v == "0x10de") && !vendors.iter().any(|v| v == "0x1002" || v == "0x8086")
}

/// On a computer with only an NVIDIA card, have Android draw with the
/// processor (Waydroid's documented settings for that). Asked once, after
/// Android is set up; `waydroid upgrade --offline` takes it into use.
pub fn draw_without_the_card_if_needed() {
    if !only_nvidia(Path::new("/sys/class/drm")) {
        return;
    }
    let cfg = Path::new(WORK).join("waydroid.cfg");
    if util::read_opt(&cfg)
        .unwrap_or_default()
        .contains("ro.hardware.egl")
    {
        return;
    }
    match note_in_cfg(
        &cfg,
        "properties",
        &[
            ("ro.hardware.gralloc", "default"),
            ("ro.hardware.egl", "swiftshader"),
        ],
    ) {
        Ok(()) => {
            util::log("Android: only an NVIDIA card here, so Android draws with the processor");
            let _ = util::run(&["waydroid", "upgrade", "--offline"]);
        }
        Err(e) => util::log(&format!(
            "Android: could not switch to drawing with the processor: {e}"
        )),
    }
}

fn sha256_of(file: &Path) -> Option<String> {
    util::run(&["sha256sum", util::path_str(file)])
        .ok()
        .filter(|o| o.code == 0)
        .and_then(|o| o.out.split_whitespace().next().map(str::to_lowercase))
}

/// Fetch and unpack the images `waydroid init` would download. An error
/// whose words say "could not be downloaded" is the connection's fault and
/// is tried again later; any other error means: let Waydroid do it itself.
pub fn prefetch(gapps: bool) -> Result<()> {
    // Without SSE4.2 Waydroid picks other images; left to Waydroid.
    if !util::read_opt(Path::new("/proc/cpuinfo"))
        .unwrap_or_default()
        .contains("sse4_2")
    {
        return Ok(());
    }
    let ch = channels(&util::read_opt(Path::new(CHANNELS)).unwrap_or_default());
    let (system_ota, vendor_ota) = ota_urls(&ch, gapps);
    let work = Path::new(WORK);
    let (cfg_path, images, cache) = (
        work.join("waydroid.cfg"),
        work.join("images"),
        Path::new(CACHE),
    );
    std::fs::create_dir_all(&images)?;
    std::fs::create_dir_all(cache)?;
    for (kind, ota, img) in [
        ("system", system_ota.as_str(), "system.img"),
        ("vendor", vendor_ota.as_str(), "vendor.img"),
    ] {
        let list = util::run(&[
            "curl",
            "-fsSL",
            "--connect-timeout",
            "30",
            "--max-time",
            "60",
            ota,
        ])?;
        if list.code != 0 {
            return Err(format!("Android's list of downloads could not be reached, so it could not be downloaded ({})", list.err.trim().lines().last().unwrap_or("")).into());
        }
        let Some(im) = newest(&list.out) else {
            return Err(format!("Android's list at {ota} was not as expected").into());
        };
        let cfg = util::read_opt(&cfg_path).unwrap_or_default();
        let (k_ota, k_time) = (format!("{kind}_ota"), format!("{kind}_datetime"));
        let stamp = im.datetime.to_string();
        if images.join(img).is_file()
            && ini_value(&cfg, &k_ota).as_deref() == Some(ota)
            && ini_value(&cfg, &k_time).as_deref() == Some(stamp.as_str())
        {
            continue; // here already, from an earlier try
        }
        let free = util::free_bytes(work).unwrap_or(u64::MAX);
        if free < NEED_FREE {
            return Err(format!(
                "Android needs {} free and the drive has {}; free some room and it is tried again",
                util::human_size(NEED_FREE),
                util::human_size(free)
            )
            .into());
        }
        // Parts of an older image are no longer needed.
        let part = cache.join(format!("{}.part", im.file));
        if let Ok(rd) = std::fs::read_dir(cache) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.contains(&format!("-{kind}")) && e.path() != part {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        if sha256_of(&part).as_deref() != Some(im.sha256.as_str()) {
            let total = crate::setup::remote_size(&im.url);
            let mut said = String::new();
            let code = util::download_carrying_on(&part, 15, true, || {
                let (code, err) = crate::setup::download_watched(
                    &[
                        "curl",
                        "-fsSL",
                        "--connect-timeout",
                        "30",
                        "--speed-limit",
                        "1024",
                        "--speed-time",
                        "120",
                        "-C",
                        "-",
                        "-o",
                        util::path_str(&part),
                        &im.url,
                    ],
                    &part,
                    total,
                )?;
                said = err;
                Ok(util::curl_code(code, &said))
            })?;
            if code != 0 {
                return Err(format!("Android's {kind} image could not be downloaded: 'curl' failed (exit {code}): {said}").into());
            }
            if sha256_of(&part).as_deref() != Some(im.sha256.as_str()) {
                let _ = std::fs::remove_file(&part);
                return Err(format!("Android's {kind} image did not arrive whole, so it could not be downloaded this time").into());
            }
        }
        // Unpacked beside its place, then moved in whole.
        let tmp = images.join(format!(".new-{kind}"));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp)?;
        util::run_ok(&[
            "python3",
            "-I",
            "-c",
            "import zipfile,sys\nzipfile.ZipFile(sys.argv[1]).extract(sys.argv[3], sys.argv[2])\n",
            util::path_str(&part),
            util::path_str(&tmp),
            img,
        ])
        .ctx("Android's image could not be unpacked")?;
        // On the drive first: cut short by a power cut, it would count as there.
        crate::setup::finish_download(&tmp.join(img), &images.join(img))?;
        let _ = std::fs::remove_dir_all(&tmp);
        note_in_cfg(
            &cfg_path,
            "waydroid",
            &[(k_ota.as_str(), ota), (k_time.as_str(), stamp.as_str())],
        )?;
        let _ = std::fs::remove_file(&part);
        util::log(&format!(
            "Android: {img} fetched and unpacked ({})",
            im.file
        ));
    }
    let _ = std::fs::remove_dir_all(cache);
    Ok(())
}

/// Why `waydroid init` failed, said so that the right thing happens next:
/// a download problem is tried again, and only a kernel without Android
/// support is called that.
pub fn init_error(raw: &str, kernel_can: bool) -> String {
    let l = raw.to_lowercase();
    if l.contains("timed out") {
        return raw.to_string();
    }
    if !kernel_can {
        return format!(
            "Android could not be set up (this needs Android support in the kernel): {raw}"
        );
    }
    const NET: [&str; 9] = [
        "urlopen error",
        "hash doesn't match",
        "ota channel",
        "incompleteread",
        "connection",
        "http error",
        "no images found",
        "remote end closed",
        "temporary failure",
    ];
    if NET.iter().any(|s| l.contains(s)) {
        return format!("Android's system could not be downloaded: {raw}");
    }
    format!("Android could not be set up: {raw}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_and_settings_are_read_the_way_waydroid_reads_them() {
        let ch = channels("");
        assert_eq!(
            ota_urls(&ch, false),
            (
                "https://ota.waydro.id/system/lineage/waydroid_x86_64/VANILLA.json".to_string(),
                "https://ota.waydro.id/vendor/waydroid_x86_64/MAINLINE.json".to_string()
            )
        );
        let ch =
            channels("[channels]\nsystem_channel = https://example.org/s\nrom_type=lineage-20\n");
        assert_eq!(
            ota_urls(&ch, true).0,
            "https://example.org/s/lineage-20/waydroid_x86_64/GAPPS.json"
        );
        let json = r#"{"response":[{"datetime":1760000000,"filename":"lineage-20.0-20261101-VANILLA-waydroid_x86_64-system.zip","id":"AB12000000000000000000000000000000000000000000000000000000000000","romtype":"VANILLA","size":"900","url":"https://sourceforge.net/projects/waydroid/files/x.zip/download","version":"20.0"},{"datetime":1,"filename":"old.zip","id":"00","url":"https://x"}]}"#;
        let im = newest(json).unwrap();
        assert_eq!(
            (
                im.datetime,
                im.sha256.len(),
                im.file.ends_with("system.zip")
            ),
            (1760000000, 64, true)
        );
        assert!(im.sha256.starts_with("ab12"));
        // Nothing odd is ever used as a file name or fetched over plain http.
        assert!(newest(&json.replace("lineage-20.0-20261101", "../../etc")).is_none());
        assert!(newest(&json.replace("https://sourceforge", "http://sourceforge")).is_none());
        assert!(newest("{\"response\":[]}").is_none());
        assert_eq!(
            ini_value(
                "[waydroid]\nsystem_datetime = 1760000000\narch = x86_64\n",
                "system_datetime"
            )
            .as_deref(),
            Some("1760000000")
        );
    }

    #[test]
    fn half_a_set_up_is_not_ready() {
        let t = std::env::temp_dir().join(format!("waydroid-ready-{}", std::process::id()));
        let w = t.join("var/lib/waydroid");
        std::fs::create_dir_all(w.join("images")).unwrap();
        assert!(!ready(&t));
        std::fs::write(w.join("images/system.img"), "s").unwrap();
        std::fs::write(
            w.join("waydroid.cfg"),
            "[waydroid]\nsystem_datetime = 5\nvendor_datetime = 0\n",
        )
        .unwrap();
        assert!(!ready(&t), "one image only");
        std::fs::write(w.join("images/vendor.img"), "v").unwrap();
        std::fs::write(w.join("waydroid_base.prop"), "x").unwrap();
        assert!(!ready(&t), "the second image was never noted as whole");
        std::fs::write(w.join("waydroid.cfg"), "[waydroid]\nimages_path = /var/lib/waydroid/images\nsystem_datetime = 5\nvendor_datetime = 6\n").unwrap();
        assert!(ready(&t));
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn a_failed_download_is_not_blamed_on_the_computer() {
        let e = init_error("'waydroid init -f' failed (exit 1): ERROR: Downloaded system image hash doesn't match, expected: ab", true);
        assert!(e.contains("could not be downloaded"), "{e}");
        assert!(crate::setup::is_transient(&e));
        assert!(init_error(
            "ERROR: <urlopen error [Errno -3] Temporary failure in name resolution>",
            true
        )
        .contains("could not be downloaded"));
        assert!(init_error("ERROR: binder node not found", false)
            .contains("Android support in the kernel"));
        assert!(!init_error("ERROR: something else", true).contains("kernel"));
    }

    /// A rehearsal against a stand-in download site (see tests/android-image.sh):
    /// run by hand, as root, never by the ordinary test run.
    #[test]
    #[ignore]
    fn rehearsal_fetches_for_real() {
        prefetch(std::env::var_os("REHEARSAL_GAPPS").is_some()).unwrap();
    }
}
