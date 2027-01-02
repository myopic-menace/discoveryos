//! Forge's offline Android kit: everything it takes to make a native Android
//! app in Java without internet, and without Gradle or Android Studio. Fetched
//! only when the person asks for it, as one of Local AI's add-ons
//! (localai_addons), and described in docs/ANDROID-KIT.md.
//!
//!   jdk/          Java, from Eclipse Temurin
//!   platform/     Android 16's own classes, from Google, under Google's terms
//!   aapt2/        packs pictures, texts and the manifest
//!   r8.jar dx.jar make what phones run of compiled Java (new way, old way)
//!   apksig.jar    signs an app
//!   node/         runs an app's JavaScript tests
//!   look/ android-all/  Robolectric: opens an app and draws its screens without a phone
//!   bin/ tool/ starter/  our own part (data/android-kit), written here as the last step
//!   system/ drawing/     made here as the last step
//!
//! Nothing in it is written to once it is ready, so a build in a sealed box
//! can have it read-only. No key to sign apps with is ever in it.

use crate::localai_addons::{self as addons, Addon, Part, Unpack};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const KEY: &str = "android";
/// What all of it takes on the drive once it is ready.
const TAKES: u64 = 1_050_000_000;
const TERMS: &str = include_str!("../../../data/android-kit/GOOGLE-TERMS.txt");

/// Archives, and what is taken out of each.
const ARCHIVES: [(&str, &str, u64, Unpack); 5] = [
    (
        "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jdk_x64_linux_hotspot_21.0.13.1_2.tar.gz",
        "bb8a93f9ae6e7a693b2b721e85dbeff26ae1a77447985a8d7afcdd9c7cf6222e",
        207_869_899,
        Unpack::Merge { into: "jdk", strip: 1, keep: &[], skip: &["*/lib/src.zip", "*/jmods", "*/jmods/*", "*/man", "*/man/*"] },
    ),
    (
        "https://nodejs.org/dist/v24.24.0/node-v24.24.0-linux-x64.tar.xz",
        "e18f625c59096773a08eabc889e41a9b44a265478ca3ad36441b66f8216dde17",
        32_331_820,
        Unpack::Merge { into: "node", strip: 1, keep: &["*/bin/node", "*/LICENSE"], skip: &["*/lib/*", "*/include/*"] },
    ),
    (
        "https://dl.google.com/android/repository/platform-36_r02.zip",
        "37607369a28c5b640b3a7998868d45898ebcb777565a0e85f9acf36f29631d2e",
        65_878_410,
        Unpack::Merge { into: "platform", strip: 1, keep: &["android-36/android.jar", "android-36/android-stubs-src.jar"], skip: &[] },
    ),
    (
        "https://dl.google.com/dl/android/maven2/com/android/tools/build/aapt2/9.5.3-16666295/aapt2-9.5.3-16666295-linux.jar",
        "fa1014cb1431622d292ef55ba870e75882ea19987bec541698b912f446a2d08f",
        2_451_278,
        Unpack::Merge { into: "aapt2", strip: 0, keep: &["aapt2", "NOTICE"], skip: &[] },
    ),
    (
        "https://dl.google.com/dl/android/maven2/androidx/test/monitor/1.8.0/monitor-1.8.0.aar",
        "56cb7496a06d9f2dca7d3ff76c50a8a30bd18e00a24a3b267d5a31437b278e67",
        103_877,
        Unpack::Merge { into: "look", strip: 0, keep: &["classes.jar"], skip: &[] },
    ),
];
/// Files kept as they are: (address, name in the kit, checksum, size). dx is
/// the older tool some apps are still built with, the very file they use.
const FILES: [(&str, &str, &str, u64); 3] = [
    ("https://dl.google.com/dl/android/maven2/com/android/tools/r8/9.6.3/r8-9.6.3.jar", "r8.jar", "1b6a1ae2e088c7821256c71e1e5df7b0d0b1e4ed397bede779bfe116754895ac", 21_410_657),
    ("https://dl.google.com/dl/android/maven2/com/android/tools/build/apksig/9.5.3/apksig-9.5.3.jar", "apksig.jar", "7ae2e5980c77d853e3513074ee7c822bbdcdcde1668889d17faa7fe8bc8aa821", 506_609),
    ("https://raw.githubusercontent.com/LineageOS/android_prebuilts_build-tools/f61cfbcb609173e1040753a2b9e8fbe8517343f9/common/framework/dx.jar", "dx.jar", "5f6487da171f50eb500abe1f1a465f19b1978ca3ef4cbfcc05ce01418bfaba3a", 1_048_793),
];
/// Maven Central, where these addresses never change.
const CENTRAL: &str = "https://repo1.maven.org/maven2";
/// Robolectric 4.18.1 with all it needs, and org.json for tests on the computer.
#[rustfmt::skip]
const CENTRALS: [(&str, &str, &str, u64); 35] = [
    ("org/robolectric/annotations/4.18.1/annotations-4.18.1.jar", "look/annotations-4.18.1.jar", "1ed14d1d099dd083042a70e70babc0f03874fd56167094e3f430527dc6035773", 28_986),
    ("org/ow2/asm/asm/9.11.1/asm-9.11.1.jar", "look/asm-9.11.1.jar", "ae4e6e10d59d0a1500317764b21881ad883f8550e33c66e6142f7032c6fb566c", 131_138),
    ("org/ow2/asm/asm-commons/9.11.1/asm-commons-9.11.1.jar", "look/asm-commons-9.11.1.jar", "6a5095ec53726156a78b2cd2efd45bc4e877754eca7c234f61224a53d6bfa661", 77_923),
    ("org/ow2/asm/asm-tree/9.11.1/asm-tree-9.11.1.jar", "look/asm-tree-9.11.1.jar", "2b15c3c1b288a9fad3bb2cd6d988ba9521554914ed1f2a2029141fa3f483154a", 51_957),
    ("com/google/auto/value/auto-value-annotations/1.11.1/auto-value-annotations-1.11.1.jar", "look/auto-value-annotations-1.11.1.jar", "6c61a11420a5cddf3313888e9d335d5eedfbeb9a8da26591470fbfe61f5bf859", 7_492),
    ("org/bouncycastle/bcprov-jdk18on/1.86/bcprov-jdk18on-1.86.jar", "look/bcprov-jdk18on-1.86.jar", "2af190b300cbb0b35e248ccf5f4a06b6072030aeb3da7a98ec73abe5b4cb371f", 7_224_011),
    ("org/conscrypt/conscrypt-openjdk-uber/2.8.0/conscrypt-openjdk-uber-2.8.0.jar", "look/conscrypt-openjdk-uber-2.8.0.jar", "4022024808c54211275c7d58ed81e4e13ed8ba170351588cba19f6b947478668", 6_997_816),
    ("com/google/errorprone/error_prone_annotations/2.50.0/error_prone_annotations-2.50.0.jar", "look/error_prone_annotations-2.50.0.jar", "4667724877f1d37a689202da191e23efa7657c62eef93ccdac406eccfe5cdd0a", 20_252),
    ("com/google/guava/failureaccess/1.0.3/failureaccess-1.0.3.jar", "look/failureaccess-1.0.3.jar", "cbfc3906b19b8f55dd7cfd6dfe0aa4532e834250d7f080bd8d211a3e246b59cb", 10_763),
    ("com/google/guava/guava/33.7.2-jre/guava-33.7.2-jre.jar", "look/guava-33.7.2-jre.jar", "b530942257fb935f8b2cfaa5f8eb5bd59c555fd8e8d01b8ce98912e077ea606c", 3_057_659),
    ("org/hamcrest/hamcrest-core/1.3/hamcrest-core-1.3.jar", "look/hamcrest-core-1.3.jar", "66fdef91e9739348df7a096aa384a5685f4e875584cce89386a7a47251c4d8e9", 45_024),
    ("com/ibm/icu/icu4j/79.1/icu4j-79.1.jar", "look/icu4j-79.1.jar", "28b292e60d0d00c496bae88a15b2615f89f781be13670aeac9dc90f189570e07", 15_257_985),
    ("com/google/j2objc/j2objc-annotations/3.1/j2objc-annotations-3.1.jar", "look/j2objc-annotations-3.1.jar", "84d3a150518485f8140ea99b8a985656749629f6433c92b80c75b36aba3b099b", 16_762),
    ("javax/annotation/javax.annotation-api/1.3.2/javax.annotation-api-1.3.2.jar", "look/javax.annotation-api-1.3.2.jar", "e04ba5195bcd555dc95650f7cc614d151e4bcd52d29a10b8aa2197f3ab89ab9b", 26_586),
    ("javax/inject/javax.inject/1/javax.inject-1.jar", "look/javax.inject-1.jar", "91c77044a50c481636c32d916fd89c9118a72195390452c81065080f957de7ff", 2_497),
    ("org/jspecify/jspecify/1.0.1/jspecify-1.0.1.jar", "look/jspecify-1.0.1.jar", "070d75f261fe4c5b8202508366715f7f2d4660f88c8ef7e6d3575e48c9683b66", 3_064),
    ("junit/junit/4.13.2/junit-4.13.2.jar", "look/junit-4.13.2.jar", "8e495b634469d64fb8acfa3495a065cbacc8a0fff55ce1e31007be4c16dc57d3", 384_581),
    ("org/robolectric/junit/4.18.1/junit-4.18.1.jar", "look/junit-4.18.1.jar", "6a0914eee6f23c7eed95890c325a74ca79743f7abfa72f5b2051255158bbee0d", 20_206),
    ("com/google/guava/listenablefuture/9999.0-empty-to-avoid-conflict-with-guava/listenablefuture-9999.0-empty-to-avoid-conflict-with-guava.jar", "look/listenablefuture-9999.0-empty-to-avoid-conflict-with-guava.jar", "b372a037d4230aa57fbeffdef30fd6123f9c0c2db85d0aced00c91b974f33f99", 2_199),
    ("org/robolectric/nativeruntime/4.18.1/nativeruntime-4.18.1.jar", "look/nativeruntime-4.18.1.jar", "fc65221504669f0f3de0c646da026d0108b49689045763bfb71a26d9daa5ba6c", 61_153),
    ("org/robolectric/nativeruntime-dist-compat/1.0.20/nativeruntime-dist-compat-1.0.20.jar", "look/nativeruntime-dist-compat-1.0.20.jar", "f25c88ce3a02c5f88cf2fb474c2e9c220ec5fa7ba3ac3deeef3d6d26d7861385", 164_809_912),
    ("org/robolectric/pluginapi/4.18.1/pluginapi-4.18.1.jar", "look/pluginapi-4.18.1.jar", "10b0c220c058458b52387d30f2790a66c597ad3e47e7bfbcff32993d5f3fa81c", 10_776),
    ("org/robolectric/plugins-maven-dependency-resolver/4.18.1/plugins-maven-dependency-resolver-4.18.1.jar", "look/plugins-maven-dependency-resolver-4.18.1.jar", "eab00f15e1a9215136590199ca103f867ff13c818b636da175c898b3772633af", 17_259),
    ("org/robolectric/resources/4.18.1/resources-4.18.1.jar", "look/resources-4.18.1.jar", "7e89f0eb99c24ca0ecdd22e8930f71e7f133205f7fab8a33908fcaadd02997aa", 412_838),
    ("org/robolectric/robolectric/4.18.1/robolectric-4.18.1.jar", "look/robolectric-4.18.1.jar", "218fcb25bc9629262c157ea44af196d33b963ef15966d28fc87513bcdd7fb8b4", 175_404),
    ("org/robolectric/sandbox/4.18.1/sandbox-4.18.1.jar", "look/sandbox-4.18.1.jar", "5e883c877e04c48b155b2147ce1602e695c87be30b8e25d8687b9a3806f48bb5", 130_415),
    ("org/robolectric/shadowapi/4.18.1/shadowapi-4.18.1.jar", "look/shadowapi-4.18.1.jar", "80bb9d40a46676943718c59a2d66e6244b334259a051941c4e94c7ad98f6cab6", 17_252),
    ("org/robolectric/shadows-framework/4.18.1/shadows-framework-4.18.1.jar", "look/shadows-framework-4.18.1.jar", "61ff68ef6a7d067538839cb0fb47fda18f3d7755312462ab33107bbc5c82ec33", 5_046_013),
    ("org/yaml/snakeyaml/2.7/snakeyaml-2.7.jar", "look/snakeyaml-2.7.jar", "2e194eba45a67dee19a4e272f4a04b18de8054e9f598b094382f6dae0b0e4b5e", 332_460),
    ("com/almworks/sqlite4java/sqlite4java/1.0.392/sqlite4java-1.0.392.jar", "look/sqlite4java-1.0.392.jar", "243a64470fda0e86a6fddeb0af4c7aa9426ce84e68cbfe18d75ee5da4b7e0b92", 132_506),
    ("com/google/testparameterinjector/test-parameter-injector/1.25/test-parameter-injector-1.25.jar", "look/test-parameter-injector-1.25.jar", "e1b347a1d40f16470e8b23107971f23ad797fe16b1b8eb4e2cf53792e96e2a51", 140_000),
    ("org/robolectric/utils/4.18.1/utils-4.18.1.jar", "look/utils-4.18.1.jar", "88b0c34a5d1cd53fab538fd9c94208cf2361c960625a142726dfede05fea636b", 53_298),
    ("org/robolectric/utils-reflector/4.18.1/utils-reflector-4.18.1.jar", "look/utils-reflector-4.18.1.jar", "f80de68e0f8538b6204576af42eeea9e6806426dcf313558d7df16d4cabc4f41", 23_566),
    ("org/robolectric/android-all-instrumented/16-robolectric-13921718-2-i7/android-all-instrumented-16-robolectric-13921718-2-i7.jar", "android-all/android-all-instrumented-16-robolectric-13921718-2-i7.jar", "1dbb8f78966631f0483b7e625f279c3b33931de573660645fb2c41d130732a9b", 219_890_011),
    ("org/json/json/20261213/json-20261213.jar", "json.jar", "a7c05b8479650a14f0cd84efc117682b942d911306960c078f4c4d2cfec31a5c", 91_160),
];

/// Our own part, which comes with DiscoveryOS and is written into the kit.
macro_rules! ours {
    ($($f:literal),* $(,)?) => { &[$(($f, include_str!(concat!("../../../data/android-kit/", $f)))),*] };
}
const OURS: &[(&str, &str)] = ours![
    "HOWTO.md",
    "GOOGLE-TERMS.txt",
    "bin/android",
    "bin/ready",
    "bin/sign",
    "tool/Docs.java",
    "tool/Kit.java",
    "tool/LookMain.java",
    "tool/TryMain.java",
    "tool/Setup.java",
    "tool/Sign.java",
    "tool/Tests.java",
    "starter/AndroidManifest.xml",
    "starter/app.properties",
    "starter/res/drawable/card.xml",
    "starter/res/drawable/icon.xml",
    "starter/res/drawable/icon_front.xml",
    "starter/res/values/ids.xml",
    "starter/res/values/styles.xml",
    "starter/src/forge/app/EditActivity.java",
    "starter/src/forge/app/MainActivity.java",
    "starter/src/forge/app/Note.java",
    "starter/src/forge/app/Store.java",
    "starter/src/forge/app/Ui.java",
    "starter/test/NoteTest.java",
];

/// All of it, for Get in Forge's settings.
pub fn addon() -> Addon {
    let mut parts: Vec<Part> = ARCHIVES.into_iter().map(|(url, sha256, bytes, unpack)| Part { url: url.into(), sha256, bytes, unpack }).collect();
    parts.extend(FILES.iter().map(|(u, to, sha256, bytes)| Part { url: (*u).into(), sha256, bytes: *bytes, unpack: Unpack::Keep(to) }));
    parts.extend(CENTRALS.iter().map(|(u, to, sha256, bytes)| Part { url: format!("{CENTRAL}/{u}"), sha256, bytes: *bytes, unpack: Unpack::Keep(to) }));
    Addon { key: KEY, name: "Android kit", parts, takes: TAKES, finish: Some(make_ready), terms: Some(TERMS) }
}

// ---------------------------------------------------------------- the kit in use

/// The kit, once it is whole.
#[derive(Debug, Clone, PartialEq)]
pub struct Kit {
    /// Its real folder, with links followed: a sealed box needs only this one, read-only.
    pub root: PathBuf,
}

/// The kit on this computer, or None unless it is whole and was made ready.
/// After an update of DiscoveryOS that changed our own part, that part is
/// made anew first (under a minute, without internet), so this is not for a
/// window's own thread; `localai_addons::ready` only looks.
pub fn ready(home: &Path) -> Option<Kit> {
    let root = addons::dir(home, KEY).canonicalize().ok()?;
    if !addons::ready(home, KEY) {
        return None;
    }
    make_ready(&root, &AtomicBool::new(false)).ok()?;
    Some(Kit { root })
}

/// Is every part this version needs there, and was it made ready?
pub fn whole(d: &Path) -> bool {
    addons::left_in(d, &addon()) == 0 && ["jdk/bin/java", "platform/android.jar", "tool/classes/Kit.class", "tool/look/LookMain.class", "tool/look/TryMain.class", "tool/sign/Sign.class", "system/lib/modules"].iter().all(|p| d.join(p).exists())
}

impl Kit {
    /// What the kit's commands need in their surroundings: nothing but a PATH.
    pub fn env(&self) -> Vec<(String, String)> {
        vec![("PATH".into(), format!("{}:/usr/bin", self.root.join("bin").display())), ("LANG".into(), "C.UTF-8".into())]
    }

    /// The app a new one begins as: copy the folder, then change its app.properties.
    pub fn starter(&self) -> PathBuf {
        self.root.join("starter")
    }

    /// How to write an app with it, short enough for every question.
    pub fn howto(&self) -> String {
        fs::read_to_string(self.root.join("HOWTO.md")).unwrap_or_default()
    }

    pub fn limits(&self) -> &'static str {
        LIMITS
    }

    /// What Android's classes really offer, about the names in `words` (a
    /// question, or what the compiler said): (class, how its parts are written).
    pub fn find_docs(&self, words: &str) -> Vec<(String, String)> {
        let short: String = words.chars().filter(|c| *c != '\0').take(4_000).collect();
        let mut c = Command::new(self.root.join("bin/android"));
        c.arg("docs").arg(short).envs(self.env()).stdin(Stdio::null()).stderr(Stdio::null());
        passages(&c.output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default())
    }
}

/// "== android.app.AlarmManager" and the lines under it, each class apart.
fn passages(said: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for l in said.lines() {
        if let Some(t) = l.strip_prefix("== ") {
            out.push((t.into(), String::new()));
            continue;
        }
        if out.is_empty() {
            out.push(("Android's classes".into(), String::new()));
        }
        if let Some((_, text)) = out.last_mut() {
            text.push_str(l);
            text.push('\n');
        }
    }
    out.retain(|(_, t)| !t.trim().is_empty());
    out
}

/// What can't be made with the kit alone, in words for the model and the person.
pub const LIMITS: &str = "The kit makes Android apps (Android 12 and newer) in Java with Android's own classes. It can't: \
use Kotlin, Compose, AndroidX or any other library, build a project that needs Gradle, \
or use Google's own services (maps, sign-in, Firebase). \
A screen can be opened and pictured here without a phone, but the camera, Bluetooth, location, sound, the inside of a web page and other apps only work on the phone, so those have to be tried there.";

// ---------------------------------------------------------------- the last step

/// Says which version of our own part the kit was made ready with.
const MADE: &str = ".made-from";

fn made_from() -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    OURS.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// Write our own part, then let bin/ready make the tools and build, open and
/// use the starter app, sealed off and without internet.
fn make_ready(d: &Path, stop: &AtomicBool) -> std::result::Result<(), String> {
    // One at a time: two builds may ask at once after an update.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    // The window and `discovery ai` are programs of their own: one threw
    // away what the other was building with.
    let _turn = crate::localai_mend::turn(&d.join(".making.lock"));
    let bad = |e: std::io::Error| format!("The kit is here but couldn't be made ready: {e}");
    if fs::read_to_string(d.join(MADE)).is_ok_and(|m| m == made_from()) {
        return Ok(());
    }
    let work = d.join(".making");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(bad)?;
    for old in ["starter", "tool/src"] {
        let _ = fs::remove_dir_all(d.join(old));
    }
    for (name, text) in OURS {
        let to = d.join(name.replace("tool/", "tool/src/"));
        to.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(&to, text)).map_err(bad)?;
        if name.starts_with("bin/") {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&to, fs::Permissions::from_mode(0o755)).map_err(bad)?;
        }
    }
    let log = work.join("said.txt");
    let said = fs::File::create(&log).map_err(bad)?;
    let mut c = Command::new("nice");
    c.args(["bwrap", "--unshare-all", "--die-with-parent", "--new-session", "--ro-bind", "/usr", "/usr", "--symlink", "usr/bin", "/bin", "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64", "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"]);
    c.arg("--bind").arg(d).arg(d).args(["--clearenv", "--setenv", "HOME", "/tmp", "--setenv", "PATH", "/usr/bin", "--setenv", "LANG", "C.UTF-8"]);
    c.arg(d.join("bin/ready")).arg(d).arg(&work).stdin(Stdio::null()).stdout(said.try_clone().map_err(bad)?).stderr(said);
    let mut child = c.spawn().map_err(|e| format!("The kit is here but its sealed box couldn't start: {e}"))?;
    let until = Instant::now() + Duration::from_secs(900);
    let ok = loop {
        let stopped = stop.load(Ordering::Relaxed);
        if stopped || Instant::now() > until {
            let _ = child.kill();
            let _ = child.wait();
            return Err(if stopped { "Stopped." } else { "The kit is here, but making it ready took too long. Try again when the computer is less busy." }.into());
        }
        match child.try_wait() {
            Ok(Some(s)) => break s.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(200)),
            Err(e) => return Err(bad(e)),
        }
    };
    if !ok {
        let all = fs::read_to_string(&log).unwrap_or_default();
        let last = all.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
        return Err(format!("The kit is here, but its starter app didn't work on this computer: {last}"));
    }
    let _ = fs::remove_dir_all(&work);
    // A power cut can't leave it said to be made, and empty.
    crate::util::settle_all();
    fs::write(d.join(MADE), made_from()).map_err(bad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_in_it_is_pinned_and_sized() {
        let a = addon();
        assert!(a.parts.iter().all(|p| p.sha256.len() == 64 && p.url.starts_with("https://")));
        assert!(a.bytes() > 700_000_000 && a.bytes() < 800_000_000, "{}", a.bytes());
        // Every file has a name of its own: what is halfway is kept under it.
        let mut names: Vec<&str> = a.parts.iter().filter_map(|p| p.url.rsplit('/').next()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), a.parts.len());
        assert!(ready(Path::new("/nowhere")).is_none());
        // Google's terms are shown whole before anything is fetched.
        let t = a.terms.unwrap();
        assert!(t.contains("Android Software Development Kit License Agreement") && t.len() > 15_000);
    }

    #[test]
    fn our_own_part_is_all_of_the_folder() {
        fn walk(d: &Path, to: &mut Vec<PathBuf>) {
            for e in fs::read_dir(d).unwrap().flatten() {
                if e.path().is_dir() { walk(&e.path(), to) } else { to.push(e.path()) }
            }
        }
        let top = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/android-kit");
        let mut there = Vec::new();
        walk(&top, &mut there);
        for f in &there {
            let n = f.strip_prefix(&top).unwrap().display().to_string();
            assert!(OURS.iter().any(|o| o.0 == n), "{n} isn't in OURS, so the kit would lack it");
        }
        assert_eq!(there.len(), OURS.len());
    }

    #[test]
    fn what_docs_says_is_split_by_class() {
        assert_eq!(passages("== a.B\nvoid c()\n== a.D\nint e\n"), [("a.B".to_string(), "void c()\n".to_string()), ("a.D".to_string(), "int e\n".to_string())]);
        assert_eq!(passages("android.x.Y\n")[0].0, "Android's classes");
        assert!(passages("").is_empty());
    }

    /// With a real kit's downloads: DISCOVERY_TRY_ANDROID_KIT=its folder.
    #[test]
    #[ignore]
    fn a_real_kit_is_made_ready_and_answers() {
        let Some(d) = std::env::var_os("DISCOVERY_TRY_ANDROID_KIT").map(PathBuf::from) else { return };
        make_ready(&d, &AtomicBool::new(false)).unwrap();
        assert!(whole(&d));
        let kit = Kit { root: d };
        for w in ["AlarmManager setExact", "cannot find symbol\n symbol: method createNotificationChanel\n location: class NotificationManager", "Notification.Builder"] {
            let r = kit.find_docs(w);
            println!("== {w}\n{r:?}");
            assert!(!r.is_empty(), "{w}");
        }
    }
}
