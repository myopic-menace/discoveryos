//! Local AI's add-ons (build 5.86): the voice (hearing and speaking) and
//! Make pictures. Each is a few big files from their makers' own releases,
//! fetched only when the person asks for it in Settings, checked against
//! the checksum written here, and kept in the person's own home folder
//! (~/.local/share/discovery/local-ai-addons, outside what backups copy):
//! nothing is installed on the system, and Remove takes it all away.
//!
//!   voice/     sherpa-onnx (runs the voice models), Parakeet (hearing,
//!              English) and Kokoro (speaking, eleven English voices)
//!   pictures/  stable-diffusion.cpp built for Vulkan (in a folder named
//!              for its build, so a newer one is fetched by itself) and
//!              the picture models picked in Settings › Pictures, each with
//!              the text reader and picture decoder it needs
//!   phone/     SimpleX's library, for messages from the person's phone
//!   rust/      Forge's offline Rust kit (localai_kit)
//!   android/   Forge's offline Android kit (localai_kit_android)

use crate::util;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// What to do with a downloaded file.
#[derive(Debug, Clone, PartialEq)]
pub enum Unpack {
    /// Keep it as it is, under this name (which may have a folder in it).
    Keep(&'static str),
    /// An archive (tar.bz2 or zip): unpack it into this folder ("" = the add-on's own).
    Into(&'static str),
    /// One of several archives that go into the same folder ("" = the
    /// add-on's own): `strip` folders at the front of each name are dropped,
    /// only what matches a `keep` pattern is taken (none: everything), and
    /// what matches a `skip` pattern is left out (bsdtar's --include and
    /// --exclude, which look at the names before anything is dropped).
    Merge { into: &'static str, strip: u8, keep: &'static [&'static str], skip: &'static [&'static str] },
}

#[derive(Debug, Clone)]
pub struct Part {
    pub url: String,
    pub sha256: &'static str,
    pub bytes: u64,
    pub unpack: Unpack,
}

/// What is still done to an add-on once all of it is there.
pub type Finish = fn(&Path, &AtomicBool) -> std::result::Result<(), String>;

#[derive(Debug, Clone, Default)]
pub struct Addon {
    /// Its folder name, and its name in prefs: "voice", "pictures", "phone"
    /// or one of Forge's kits.
    pub key: &'static str,
    pub name: &'static str,
    pub parts: Vec<Part>,
    /// Room it takes once it is ready, for add-ons much bigger than their
    /// download (0 = about the download).
    pub takes: u64,
    /// The last step, given the add-on's folder. It is only ready after it.
    pub finish: Option<Finish>,
    /// Its maker's terms, when they must be agreed to before it is fetched.
    pub terms: Option<&'static str>,
}

/// What Get still has to fetch: nothing when only the last step is left.
pub fn left(home: &Path, a: &Addon) -> u64 {
    left_in(&dir(home, a.key), a)
}

pub(crate) fn left_in(d: &Path, a: &Addon) -> u64 {
    let here = |p: &Part| match p.unpack {
        Unpack::Keep(n) => fs::metadata(d.join(n)).is_ok_and(|m| m.len() == p.bytes),
        _ => stamp(d, p).is_some_and(|s| s.exists()),
    };
    a.parts.iter().filter(|p| !here(p)).map(|p| p.bytes).sum()
}

/// The keys of Forge's kits and guides.
pub const KITS: [&str; 5] = ["rust", "android", "guide-web", "guide-cosmic", "guide-android"];

/// One of Forge's kits by its key: what an app is built with, without
/// internet, or a guide with examples for the model (localai_guides).
pub fn kit(key: &str) -> Option<Addon> {
    match key {
        "rust" => Some(crate::localai_kit::addon()),
        "android" => Some(crate::localai_kit_android::addon()),
        _ => crate::localai_guides::addon(key),
    }
}

impl Addon {
    pub fn bytes(&self) -> u64 {
        self.parts.iter().map(|p| p.bytes).sum()
    }
}

/// sherpa-onnx 1.13.8, the last before 2.0: 2.0 dropped espeak-ng for
/// Kokoro (its --kokoro-data-dir is ignored and English needs a lexicon or
/// an outside phonemizer), so every sentence failed with "No lexicon
/// available" (5.90).
const SHERPA_VERSION: &str = "v1.13.8";
const SHERPA: &str = "sherpa-onnx-v1.13.8-linux-x64-shared";
/// stable-diffusion.cpp master-1248 (5.104): the first build here that
/// runs FLUX.3 Image Klein and Qwen-Image 2.1. It unpacks into a folder
/// named for the build, so computers with the older one fetch it (46 MB)
/// and the older folder goes.
const SD: &str = "https://github.com/leejet/stable-diffusion.cpp/releases/download/master-1248-c48ce01/sd-master-c48ce01-bin-Linux-Ubuntu-24.04-x86_64-vulkan.zip";
const SD_SHA256: &str = "1941732181fdeef66f864571ccbb2959dccc5eb9099307fba202a01e906bc79f";
const SD_BYTES: u64 = 45_990_592;
const SD_DIR: &str = "sd-c48ce01";
/// SimpleX's own library, the one its Python package uses, for messages
/// from the person's phone (localai_phone). AGPL-3.0, from SimpleX Chat.
const SIMPLEX: &str = "https://github.com/simplex-chat/simplex-chat-libs/releases/download/core-7.2.0.1/simplex-chat-libs-linux-x86_64.zip";
const SIMPLEX_SHA256: &str = "6257e985a230bbe3919f6b1156cd6baeb7974ebf505ee8859aa6d3f900c5fa62";
const SIMPLEX_BYTES: u64 = 50_263_683;
const SIMPLEX_DIR: &str = "core-7.2.0.1";
const HF: &str = "https://huggingface.co";

/// The speech model's files one by one, from an address that names their
/// version (5.149): its archive on GitHub was replaced on 24 December 2026,
/// and from then on nobody could get the voice.
fn ear(file: &str, keep: &'static str, sha256: &'static str, bytes: u64) -> Part {
    const AT: &str = "csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8/resolve/1ab9323565ddb038682214b292f588070a538ce2";
    Part { url: format!("{HF}/{AT}/{file}"), sha256, bytes, unpack: Unpack::Keep(keep) }
}

/// Hearing and speaking, about 0.8 GB.
pub fn voice() -> Addon {
    let gh = "https://github.com/k2-fsa/sherpa-onnx/releases/download";
    Addon {
        key: "voice",
        name: "Voice",
        parts: vec![
            Part { url: format!("{gh}/{SHERPA_VERSION}/{SHERPA}.tar.bz2"), sha256: "c0bdb7907d3a74bba1d55d22bf4d9fa75586cf1530614ebe88a27b9118e015c4", bytes: 28_156_791, unpack: Unpack::Into("") },
            ear("encoder.int8.onnx", "sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8/encoder.int8.onnx", "a32b12d17bbbc309d0686fbbcc2987b5e9b8333a7da83fa6b089f0a2acd651ab", 652_184_296),
            ear("decoder.int8.onnx", "sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8/decoder.int8.onnx", "b6bb64963457237b900e496ee9994b59294526439fbcc1fecf705b31a15c6b4e", 7_257_753),
            ear("joiner.int8.onnx", "sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8/joiner.int8.onnx", "7946164367946e7f9f29a122407c3252b680dbae9a51343eb2488d057c3c43d2", 1_739_080),
            ear("tokens.txt", "sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8/tokens.txt", "ec182b70dd42113aff6c5372c75cac58c952443eb22322f57bbd7f53977d497d", 9_384),
            Part { url: format!("{gh}/tts-models/kokoro-int8-en-v0_19.tar.bz2"), sha256: "c9f0dd393615805b0bab050c340834d5e684e732aec91c0e860cd30e982c08bd", bytes: 103_248_205, unpack: Unpack::Into("") },
        ],
        ..Default::default()
    }
}

/// Messages from the person's phone, through SimpleX: about 50 MB, 260 MB unpacked.
pub fn phone() -> Addon {
    Addon { key: "phone", name: "SimpleX", parts: vec![Part { url: SIMPLEX.into(), sha256: SIMPLEX_SHA256, bytes: SIMPLEX_BYTES, unpack: Unpack::Into(SIMPLEX_DIR) }], ..Default::default() }
}

/// The library itself: this build's, or the one from before until the new one is fetched.
pub fn phone_library(home: &Path) -> PathBuf {
    let d = dir(home, "phone");
    let in_dir = |d: &Path| d.join("libs/libsimplex.so");
    let ours = in_dir(&d.join(SIMPLEX_DIR));
    if ours.exists() {
        return ours;
    }
    let older = fs::read_dir(&d).into_iter().flatten().flatten().map(|e| in_dir(&e.path())).find(|p| p.exists());
    older.unwrap_or(ours)
}

/// What a picture model's file is for, which decides how stable-diffusion.cpp is told about it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Role {
    /// The drawing model on its own (--diffusion-model).
    Diffusion,
    /// A language model that reads the prompt (--llm).
    Llm,
    /// The part of that language model that looks at a picture it is
    /// given, for changing pictures (--llm_vision).
    LlmVision,
    /// The picture decoder (--vae).
    Vae,
    /// CLIP-L and T5-XXL prompt readers (FLUX.1).
    ClipL,
    T5,
    /// One file with everything in it (Stable Diffusion and SDXL, -m).
    Whole,
}

/// A picture model to pick in Settings › Pictures (5.91). Files with the
/// same name are shared (FLUX.2 klein and both Z-Images read prompts with
/// the same Qwen3 4B), so a second model costs only its own files.
#[derive(Debug, Clone)]
pub struct PictureModel {
    pub key: String,
    pub name: String,
    pub about: String,
    /// A word or two for its tag: "Edits pictures", "Photo-real".
    pub tag: String,
    /// Steps per picture (more is slower) and how closely it follows the prompt.
    pub steps: u32,
    pub cfg: f32,
    /// Sampler and schedule, when not stable-diffusion.cpp's usual.
    pub sampler: &'static str,
    pub scheduler: &'static str,
    /// Can it change a picture it is given ("make the sky darker")?
    pub edits: bool,
    /// Made for pictures of about 4 megapixels, so Settings › Pictures
    /// offers Full size for it (5.105).
    pub full_size: bool,
    /// Added by pasting a link: steps and the rest are guesses.
    pub own: bool,
    pub files: Vec<(Role, Part)>,
}

impl PictureModel {
    /// Everything it needs, shared files included.
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|(_, p)| p.bytes).sum()
    }
    /// What getting it would download on this computer now.
    pub fn bytes_more(&self, home: &Path) -> u64 {
        self.files.iter().filter(|(_, p)| !part_here(home, p)).map(|(_, p)| p.bytes).sum()
    }
}

/// A picture model added by pasting a Hugging Face link (Settings › Pictures).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OwnPicture {
    /// "own-" and the file's name.
    pub key: String,
    pub name: String,
    pub url: String,
    pub sha256: String,
    pub bytes: u64,
    /// The name it is kept under.
    pub file: String,
}

fn keep_name(p: &Part) -> &str {
    match p.unpack {
        Unpack::Keep(n) => n,
        Unpack::Into(n) => n,
        Unpack::Merge { into, .. } => into,
    }
}

fn part_here(home: &Path, p: &Part) -> bool {
    match p.unpack {
        Unpack::Keep(n) => fs::metadata(dir(home, "pictures").join(n)).map(|x| x.len() == p.bytes).unwrap_or(false),
        Unpack::Into(_) | Unpack::Merge { .. } => true,
    }
}

/// A file on Hugging Face, by an address that names its version (5.149):
/// "main" is whatever the maker put there last, and a file that was replaced
/// is thrown away here as damaged. tests/pinned-online.py asks each week
/// whether they are all still there.
fn hf(repo_file: &'static str, sha256: &'static str, bytes: u64) -> Part {
    let name = repo_file.rsplit('/').next().unwrap_or(repo_file);
    Part { url: format!("{HF}/{repo_file}"), sha256, bytes, unpack: Unpack::Keep(name) }
}

/// The same text each time, kept once: names of models the person added
/// live as long as the program (Part keeps 'static names).
fn intern(s: &str) -> &'static str {
    static SEEN: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = seen.iter().find(|x| **x == s) {
        return x;
    }
    let x: &'static str = Box::leak(s.to_string().into_boxed_str());
    seen.push(x);
    x
}

fn qwen3_4b() -> Part {
    hf("unsloth/Qwen3-4B-GGUF/resolve/22c9fc8a8c7700b76a1789366280a6a5a1ad1120/Qwen3-4B-Q4_K_M.gguf", "f6f851777709861056efcdad3af01da38b31223a3ba26e61a4f8bf3a2195813a", 2_497_281_312)
}

/// The FLUX.2 picture decoder, which FLUX.2 klein and FLUX.3 Image Klein share.
fn flux2_vae() -> Part {
    hf("Comfy-Org/flux2-klein-4B/resolve/5b3abca5c0dc1ecd4eaf3340868d09063fc1c965/split_files/vae/flux2-vae.safetensors", "868fe7b343cc8f3a19dbcfcafbc3d5f888802be3f89bd81b65b3621a066ce8f3", 336_211_292)
}

/// The FLUX.1 picture decoder, which the Z-Images and FLUX.1 schnell share.
fn flux1_vae() -> Part {
    hf("Comfy-Org/z_image_turbo/resolve/6fc90a3b1b653e935a0d175e260736de25b84df5/split_files/vae/ae.safetensors", "afc8e28272cd15db3919bacdb6918ce9c1ed22e96cb12c4d5ed0fba823529e38", 335_304_388)
}

fn model(key: &str, name: &str, tag: &str, about: &str, steps: u32, cfg: f32, edits: bool, files: Vec<(Role, Part)>) -> PictureModel {
    PictureModel { key: key.into(), name: name.into(), about: about.into(), tag: tag.into(), steps, cfg, sampler: "", scheduler: "", edits, full_size: false, own: false, files }
}

/// The picture models offered, best first for most people.
pub fn picture_models() -> Vec<PictureModel> {
    let mut sdxl = model(
        "dreamshaper",
        "DreamShaper XL Lightning",
        "Every style",
        "Paintings, drawings, anime and fantasy art as well as photos, fast. Safe-for-work version. Open RAIL++ licence, by Lykon.",
        6,
        2.0,
        false,
        vec![
            (Role::Whole, hf("Lykon/dreamshaper-xl-lightning/resolve/561086c22aba3925b1e8803a73857f061635c7c3/DreamShaperXL_Lightning-SFW.safetensors", "832e7bb2302c3cd67c818ca4fe9dcbedf696d3070dab5463127263ec4db9899f", 6_939_220_250)),
            (Role::Vae, hf("madebyollin/sdxl-vae-fp16-fix/resolve/207b116dae70ace3637169f1ddd2434b91b3a8cd/sdxl.vae.safetensors", "235745af8d86bf4a4c1b5b4f529868b37019a10f7c0b2e79ad0abca3a22bc6e1", 334_641_162)),
        ],
    );
    sdxl.sampler = "dpm++2m";
    sdxl.scheduler = "karras";
    // 5.104: two that take longer for better pictures, for bigger graphics cards.
    let mut flux3 = model(
        "flux3-klein",
        "FLUX.3 Image Klein",
        "Better pictures",
        "FLUX.2 klein's newer, bigger sibling (October 2026): much better pictures, hands and words in the picture, and it changes pictures too. About three times klein 4B's wait. Best with a graphics card of 12 GB or more. FLUX Kommunity licence (free for personal use), from Black Forest Labs.",
        16,
        1.0,
        true,
        vec![
            (Role::Llm, hf("Qwen/Qwen3-VL-4B-Instruct-GGUF/resolve/1cd86afb9a95c410a6038ab3b40d8b578c892266/Qwen3VL-4B-Instruct-Q4_K_M.gguf", "66358cb18bb6b3b1b6675aa412c7a88ef01d228f481184d13668e5201c730a0a", 2_497_281_664)),
            (Role::Diffusion, hf("leejet/flux-3-image-klein-GGUF/resolve/57dfa91df2284f4985a4107c399d05d12e0f9b63/flux3-image-klein-Q8_0.gguf", "8b71ffd749bcacbd50cc0acca4f2d31a044c94412743e1e780db99bf13f89752", 6_151_716_032)),
            (Role::Vae, flux2_vae()),
        ],
    );
    flux3.sampler = "euler";
    let mut qwen21 = model(
        "qwen-image-21",
        "Qwen-Image 2.1",
        "Most accurate",
        "The most careful here: follows long, detailed prompts closely and writes words in the picture cleanly, and it changes pictures too. Slow: 40 steps, a few minutes a picture. Wants a graphics card of 16 GB and 32 GB of memory, since parts wait in memory while others draw. Qwen Research licence (personal, non-commercial use), from Alibaba's Qwen team.",
        40,
        6.0,
        true,
        vec![
            (Role::Llm, hf("Qwen/Qwen3-VL-8B-Instruct-GGUF/resolve/f982a07559d4a2f6c8744d840bf6fccab30eea96/Qwen3VL-8B-Instruct-Q4_K_M.gguf", "67d1659bfe71b89d50b45a4ad1a9e5b997e5bb16ce5da66a6a6167abd569e9e2", 5_027_784_800)),
            (Role::LlmVision, hf("Qwen/Qwen3-VL-8B-Instruct-GGUF/resolve/f982a07559d4a2f6c8744d840bf6fccab30eea96/mmproj-Qwen3VL-8B-Instruct-F16.gguf", "ca524100ebf825c9a870db1c580d03879e0da0ab2541697e2458e64891cf9d38", 1_159_029_824)),
            (Role::Diffusion, hf("leejet/Qwen-Image-2.1-GGUF/resolve/0bca76da6edd8a18211e9717454615c1bbaaf6ed/qwen_image_2.1-Q8_0.gguf", "f8b244b00937f0e444a40dbf7866460871b89b30142594973b6012d1b471dc0a", 7_687_155_744)),
            (Role::Vae, hf("Comfy-Org/Qwen-Image-2.1/resolve/aacf31a6d48e707f352ecba714cee0680da3479b/vae/qwen_image_2.1_vae_bf16.safetensors", "bb21f7473051e1ac368515dd3f2e15cd44d7a11748ee8823e1ddca3e4876b7c9", 675_509_688)),
        ],
    );
    qwen21.sampler = "euler";
    qwen21.full_size = true;
    vec![
        model(
            "klein",
            "FLUX.2 klein 4B",
            "Edits pictures",
            "The quickest, follows detailed prompts, and changes a picture it is given (\u{201c}make the sky darker\u{201d}). Apache 2.0, from Black Forest Labs.",
            4,
            1.0,
            true,
            vec![
                (Role::Llm, qwen3_4b()),
                (Role::Diffusion, hf("leejet/FLUX.2-klein-4B-GGUF/resolve/3b1f5a9dc3abb32238b053aeb3d823c30afdacbd/flux-2-klein-4b-Q4_0.gguf", "d1023499ef3f2f82ff7c50e6778495195c1b6cc34835741778868428111f9ff4", 2_460_378_560)),
                (Role::Vae, flux2_vae()),
            ],
        ),
        flux3,
        qwen21,
        model(
            "zimage",
            "Z-Image Turbo",
            "Photo-real",
            "The most lifelike: photos, faces and words written in the picture, in 8 quick steps. Draws new pictures only. Apache 2.0, from Alibaba's Tongyi lab.",
            8,
            1.0,
            false,
            vec![
                (Role::Llm, qwen3_4b()),
                (Role::Diffusion, hf("leejet/Z-Image-Turbo-GGUF/resolve/c61c0e422dc8b541b7548cf33a4ef8302b0f8085/z_image_turbo-Q4_K.gguf", "14b375ab4f226bc5378f68f37e899ef3c2242b8541e61e2bc1aff40976086fbd", 3_864_250_304)),
                (Role::Vae, flux1_vae()),
            ],
        ),
        model(
            "zimage-base",
            "Z-Image",
            "Most detail",
            "Turbo's slower, fuller sibling: more variety and finer detail, about four times the wait. Apache 2.0, from Alibaba's Tongyi lab.",
            28,
            5.0,
            false,
            vec![
                (Role::Llm, qwen3_4b()),
                (Role::Diffusion, hf("unsloth/Z-Image-GGUF/resolve/8acd92073b207fc779b9c77e87934cbe92d4aa10/z-image-Q4_K_M.gguf", "a62b929f76553b21f68894e9ed34d24b7fb67fb59b5689fa06981865986cce40", 5_066_995_776)),
                (Role::Vae, flux1_vae()),
            ],
        ),
        model(
            "schnell",
            "FLUX.1 schnell",
            "Classic FLUX",
            "The well-known FLUX look, in 4 steps. Big: best on a graphics card with 12 GB or more. Apache 2.0, from Black Forest Labs.",
            4,
            1.0,
            false,
            vec![
                (Role::Diffusion, hf("leejet/FLUX.1-schnell-gguf/resolve/6aed6e76e52ba97c0050cbb5b595bfb779a19545/flux1-schnell-q4_0.gguf", "4f30741d2bfc786c92934ce925fcb0a43df3441e76504b797c3d5d5f0878fa6f", 6_884_606_880)),
                (Role::ClipL, hf("comfyanonymous/flux_text_encoders/resolve/6af2a98e3f615bdfa612fbd85da93d1ed5f69ef5/clip_l.safetensors", "660c6f5b1abae9dc498ac2d21e1347d2abdb0cf6c0c0c8576cd796491d9a6cdd", 246_144_152)),
                (Role::T5, hf("comfyanonymous/flux_text_encoders/resolve/6af2a98e3f615bdfa612fbd85da93d1ed5f69ef5/t5xxl_fp8_e4m3fn.safetensors", "7d330da4816157540d6bb7838bf63a0f02f573fc48ca4d8de34bb0cbfd514f09", 4_893_934_904)),
                (Role::Vae, flux1_vae()),
            ],
        ),
        sdxl,
    ]
}

/// The offered models and the ones the person added.
pub fn all_picture_models(home: &Path) -> Vec<PictureModel> {
    let mut all = picture_models();
    for o in crate::localai::load_prefs(home).own_pictures {
        all.push(own_model(&o));
    }
    all
}

fn own_model(o: &OwnPicture) -> PictureModel {
    let part = Part { url: o.url.clone(), sha256: intern(&o.sha256), bytes: o.bytes, unpack: Unpack::Keep(intern(&o.file)) };
    PictureModel {
        key: o.key.clone(),
        name: o.name.clone(),
        about: "Added from Hugging Face. Stable Diffusion and SDXL checkpoints in one file work best.".into(),
        tag: "Added by you".into(),
        steps: 24,
        cfg: 6.0,
        sampler: "",
        scheduler: "",
        edits: false,
        full_size: false,
        own: true,
        files: vec![(Role::Whole, part)],
    }
}

/// The picture model picked in Settings (FLUX.2 klein until another is picked).
pub fn picture_model(home: &Path) -> PictureModel {
    let want = crate::localai::load_prefs(home).picture_model;
    let all = all_picture_models(home);
    all.iter().find(|m| m.key == want).cloned().unwrap_or_else(|| all[0].clone())
}

/// Are all of this picture model's files on this computer?
pub fn picture_model_here(home: &Path, m: &PictureModel) -> bool {
    m.files.iter().all(|(_, p)| part_here(home, p))
}

/// Making pictures with one model: the picture maker and the model's files.
pub fn pictures_for(m: &PictureModel) -> Addon {
    let mut parts = vec![Part { url: SD.to_string(), sha256: SD_SHA256, bytes: SD_BYTES, unpack: Unpack::Into(SD_DIR) }];
    parts.extend(m.files.iter().map(|(_, p)| p.clone()));
    Addon { key: "pictures", name: "Make pictures", parts, ..Default::default() }
}

/// Take one picture model's files away, keeping any another model on this
/// computer still uses. The rest of the add-on goes when no model is left.
pub fn remove_picture_model(home: &Path, key: &str) {
    let all = all_picture_models(home);
    let Some(m) = all.iter().find(|m| m.key == key) else { return };
    let keep: Vec<&str> = all.iter().filter(|o| o.key != key && picture_model_here(home, o)).flat_map(|o| o.files.iter().map(|(_, p)| keep_name(p))).collect();
    for (_, p) in &m.files {
        if !keep.contains(&keep_name(p)) {
            let _ = fs::remove_file(dir(home, "pictures").join(keep_name(p)));
            // And what came of it, if it was paused.
            let _ = fs::remove_file(root(home).join(".parts").join(piece(p)));
        }
    }
    let mut prefs = crate::localai::load_prefs(home);
    if m.own {
        prefs.own_pictures.retain(|o| o.key != key);
    }
    if prefs.picture_model == key {
        prefs.picture_model = all.iter().find(|o| o.key != key && picture_model_here(home, o)).map(|o| o.key.clone()).unwrap_or_default();
    }
    let _ = crate::localai::save_prefs(home, &prefs);
    if !all.iter().any(|o| o.key != key && picture_model_here(home, o)) {
        remove(home, "pictures");
    }
}

/// A file someone pasted: "https://huggingface.co/org/repo/blob/main/x.safetensors",
/// "org/repo/x.safetensors" or just "org/repo" (its one big file is used).
/// Hugging Face's own listing gives the size and checksum.
pub fn look_up_picture(input: &str) -> std::result::Result<OwnPicture, String> {
    let t = input.trim().trim_end_matches('/');
    let t = t.strip_prefix("https://huggingface.co/").or_else(|| t.strip_prefix("huggingface.co/")).or_else(|| t.strip_prefix("hf.co/")).unwrap_or(t);
    let parts: Vec<&str> = t.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() < 2 || !parts.iter().all(|p| p.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))) {
        return Err("Paste a Hugging Face link to a model, like huggingface.co/Lykon/dreamshaper-8.".into());
    }
    let repo = format!("{}/{}", parts[0], parts[1]);
    // org/repo/blob/main/path or org/repo/resolve/main/path or org/repo/path
    let rest: Vec<&str> = if parts.len() > 3 && (parts[2] == "blob" || parts[2] == "resolve" || parts[2] == "tree") { parts[4..].to_vec() } else { parts[2..].to_vec() };
    let path = rest.join("/");
    let folder = if path.ends_with(".safetensors") || path.ends_with(".gguf") || path.ends_with(".ckpt") { path.rsplit_once('/').map(|x| x.0.to_string()).unwrap_or_default() } else { path.clone() };
    let listing = hf_get(&format!("{HF}/api/models/{repo}/tree/main/{folder}"))?;
    let files = listing.as_array().cloned().unwrap_or_default();
    let usable = |f: &serde_json::Value| {
        let p = f["path"].as_str().unwrap_or("");
        f["type"] == "file" && (p.ends_with(".safetensors") || p.ends_with(".gguf")) && f["lfs"]["oid"].is_string() && !p.contains("inpaint") && !p.contains("refiner") && !p.contains("vae")
    };
    let pick = if path.ends_with(".safetensors") || path.ends_with(".gguf") {
        files.iter().find(|f| f["path"].as_str() == Some(path.as_str())).cloned()
    } else {
        // The one big file at the top: prefer half-size (fp16) copies.
        let mut c: Vec<&serde_json::Value> = files.iter().filter(|f| usable(f) && f["size"].as_u64().unwrap_or(0) > 500_000_000).collect();
        c.sort_by_key(|f| (!f["path"].as_str().unwrap_or("").contains("fp16"), f["size"].as_u64().unwrap_or(0)));
        c.first().map(|f| (*f).clone())
    };
    let Some(f) = pick else {
        return Err(if path.ends_with(".ckpt") { "Older .ckpt files can run code when loaded, so they aren't used. Pick a .safetensors or .gguf file.".into() } else { "That model doesn't come as one file Local AI can use. Pick one with a single .safetensors or .gguf file of 1 GB or more.".into() });
    };
    let file_path = f["path"].as_str().unwrap_or("").to_string();
    let sha = f["lfs"]["oid"].as_str().unwrap_or("").to_string();
    let bytes = f["lfs"]["size"].as_u64().or_else(|| f["size"].as_u64()).unwrap_or(0);
    if sha.len() != 64 || !sha.is_ascii() || bytes == 0 {
        return Err("Hugging Face didn't say how big that file is, so it can't be checked.".into());
    }
    let name = file_path.rsplit('/').next().unwrap_or(&file_path).to_string();
    // Many models call their file "model.safetensors", so its checksum's
    // start keeps two of them apart.
    let own = sha[..8].to_string();
    let stem = name.rsplit_once('.').map(|x| x.0).unwrap_or(&name).to_string();
    Ok(OwnPicture { key: format!("own-{}-{own}", crate::localai_tools::slug(&format!("{repo}-{stem}"))), name: stem.replace(['_', '-'], " "), url: format!("{HF}/{repo}/resolve/main/{file_path}"), sha256: sha, bytes, file: format!("own-{own}-{name}") })
}

/// Search Hugging Face for picture models: (name, downloads).
pub fn search_pictures(q: &str) -> std::result::Result<Vec<(String, u64)>, String> {
    let q: String = q.chars().filter(|c| c.is_ascii_alphanumeric() || " ._-".contains(*c)).collect();
    if q.trim().is_empty() {
        return Ok(Vec::new());
    }
    let v = hf_get(&format!("{HF}/api/models?search={}&pipeline_tag=text-to-image&sort=downloads&limit=12", q.trim().replace(' ', "+")))?;
    Ok(v.as_array().cloned().unwrap_or_default().iter().filter_map(|m| Some((m["id"].as_str()?.to_string(), m["downloads"].as_u64().unwrap_or(0)))).collect())
}

fn hf_get(url: &str) -> std::result::Result<serde_json::Value, String> {
    let o = Command::new("curl").args(["-fsSL", "--max-time", "20", url]).output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err("Hugging Face couldn't be reached, or there's no model there.".into());
    }
    serde_json::from_slice(&o.stdout).map_err(|_| "Hugging Face sent something unexpected.".to_string())
}

/// Making pictures with FLUX.2 klein, about 5.3 GB.
pub fn pictures() -> Addon {
    pictures_for(&picture_models()[0])
}

pub fn root(home: &Path) -> PathBuf {
    home.join(".local/share/discovery/local-ai-addons")
}

pub fn dir(home: &Path, key: &str) -> PathBuf {
    root(home).join(key)
}

fn marker_in(d: &Path) -> PathBuf {
    d.join(".ready")
}

fn marker(home: &Path, key: &str) -> PathBuf {
    marker_in(&dir(home, key))
}

/// Downloaded, checked and unpacked, with the programs this build uses.
pub fn ready(home: &Path, key: &str) -> bool {
    marker(home, key).exists()
        && match key {
            "voice" => voice_files(home).tts.exists(),
            "pictures" => picture_model_here(home, &picture_model(home)) && picture_engine(home).exists(),
            "phone" => phone_library(home).exists(),
            "rust" => crate::localai_kit::whole(&dir(home, key)),
            "android" => crate::localai_kit_android::whole(&dir(home, key)),
            _ if crate::localai_guides::KEYS.contains(&key) => crate::localai_guides::whole(&dir(home, key), key),
            _ => true,
        }
}

/// A kit whose own programs are newer in this build, with nothing to fetch
/// for it: made ready again by itself, in some seconds.
pub fn mend_kits(home: &Path) {
    for key in KITS {
        if !needs_update(home, key) { continue }
        if let Some(a) = kit(key).filter(|a| left(home, a) == 0) {
            let _ = install(home, &a, &AtomicBool::new(false), &mut |_, _| {});
        }
    }
}

/// Got before, but a newer build needs a different piece of it (the voice
/// engine in 5.90): Get again fetches only what changed.
pub fn needs_update(home: &Path, key: &str) -> bool {
    marker(home, key).exists() && !ready(home, key)
}

/// The picture maker this build uses.
pub fn picture_engine(home: &Path) -> PathBuf {
    dir(home, "pictures").join(SD_DIR).join("sd-cli")
}

/// What Get would fetch of the picture maker itself: nothing when this
/// build's is here, else the new build (an older one is replaced).
pub fn picture_engine_more(home: &Path) -> u64 {
    if picture_engine(home).exists() { 0 } else { SD_BYTES }
}

/// The model in use is here but the picture maker is an older build's
/// (5.104 needed a newer one): Get again fetches only the picture maker.
pub fn picture_engine_outdated(home: &Path) -> bool {
    marker(home, "pictures").exists() && picture_model_here(home, &picture_model(home)) && !picture_engine(home).exists()
}

/// The folder an archive unpacks to: its name without .tar.bz2.
fn archive_stem(p: &Part) -> String {
    let n = part_name(p);
    n.strip_suffix(".tar.bz2").unwrap_or(&n).to_string()
}

/// Paths inside the voice add-on.
pub struct VoiceFiles {
    pub tts: PathBuf,
    pub stt: PathBuf,
    pub kokoro: PathBuf,
    pub parakeet: PathBuf,
}

pub fn voice_files(home: &Path) -> VoiceFiles {
    let d = dir(home, "voice");
    VoiceFiles {
        tts: d.join(SHERPA).join("bin/sherpa-onnx-offline-tts"),
        stt: d.join(SHERPA).join("bin/sherpa-onnx-offline"),
        kokoro: d.join("kokoro-int8-en-v0_19"),
        parakeet: d.join("sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8"),
    }
}

/// Paths inside the pictures add-on, and how the picked model is run.
pub struct PictureFiles {
    pub cli: PathBuf,
    /// (flag, file) pairs for stable-diffusion.cpp: --diffusion-model, --llm, --vae, -m and so on.
    pub args: Vec<(&'static str, PathBuf)>,
    pub steps: u32,
    pub cfg: f32,
    pub sampler: &'static str,
    pub scheduler: &'static str,
    pub edits: bool,
    /// Draw at full size (the model can and Settings asks for it).
    pub full_size: bool,
}

pub fn picture_files(home: &Path) -> PictureFiles {
    let d = dir(home, "pictures");
    let m = picture_model(home);
    let flag = |r: Role| match r {
        Role::Diffusion => "--diffusion-model",
        Role::Llm => "--llm",
        Role::LlmVision => "--llm_vision",
        Role::Vae => "--vae",
        Role::ClipL => "--clip_l",
        Role::T5 => "--t5xxl",
        Role::Whole => "-m",
    };
    let args = m.files.iter().map(|(r, p)| (flag(*r), d.join(keep_name(p)))).collect();
    PictureFiles { cli: picture_engine(home), args, steps: m.steps, cfg: m.cfg, sampler: m.sampler, scheduler: m.scheduler, edits: m.edits, full_size: m.full_size && crate::localai::load_prefs(home).picture_full_size }
}

/// Can this computer make pictures well enough to offer it? A graphics
/// chip Vulkan can use (any card under /sys/class/drm with a driver) and
/// 16 GB of memory, since the drawing model and the chat model take turns.
pub fn pictures_fit() -> bool {
    let ram = fs::read_to_string("/proc/meminfo").ok().and_then(|m| m.lines().find(|l| l.starts_with("MemTotal:")).and_then(|l| l.split_whitespace().nth(1)).and_then(|k| k.parse::<u64>().ok())).unwrap_or(0) * 1024;
    let gpu = fs::read_dir("/sys/class/drm").map(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("card") && e.path().join("device/driver").exists())).unwrap_or(false);
    gpu && ram >= 15 << 30
}

pub(crate) fn sha256(p: &Path) -> Option<String> {
    let o = Command::new("sha256sum").arg("--").arg(p).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).split_whitespace().next().unwrap_or("").to_ascii_lowercase())
}

fn part_name(p: &Part) -> String {
    p.url.rsplit('/').next().unwrap_or("part").to_string()
}

/// What it is called while it comes. Many picture models call their file
/// "model.safetensors": one that was paused must not be gone on with as another.
fn piece(p: &Part) -> String {
    match p.unpack {
        Unpack::Keep(n) if n.starts_with("own-") => n.to_string(),
        _ => part_name(p),
    }
}

/// The same file from another official place. Maven Central turns people away
/// for some minutes after many files; Google keeps a copy of all of it.
fn mirror(url: &str) -> Option<String> {
    url.strip_prefix("https://repo1.maven.org/maven2/").map(|p| format!("https://maven-central.storage-download.googleapis.com/maven2/{p}"))
}

/// One at a time for each add-on: the window getting a kit ready again by
/// itself, somebody pressing Get and `discovery ai kit` are threads and
/// programs of their own, and two downloads into one file spoil it. None
/// where no lock can be had (it goes on without). Err: stopped while waiting.
fn my_turn(home: &Path, key: &str, stop: &AtomicBool) -> std::result::Result<Option<fs::File>, String> {
    use std::os::unix::io::AsRawFd;
    let Ok(f) = fs::OpenOptions::new().create(true).truncate(false).write(true).open(root(home).join(format!(".getting-{key}"))) else { return Ok(None) };
    loop {
        // SAFETY: flock on a descriptor this function owns; closing it lets go.
        if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Ok(Some(f));
        }
        let e = std::io::Error::last_os_error().raw_os_error();
        if !matches!(e, Some(libc::EWOULDBLOCK | libc::EINTR)) {
            return Ok(None);
        }
        if stop.load(Ordering::Relaxed) {
            return Err("Stopped.".into());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Fetch, check and unpack an add-on. `progress(done, total)` in bytes.
/// A download that was cut short carries on from where it stopped next time.
pub fn install(home: &Path, a: &Addon, stop: &AtomicBool, progress: &mut dyn FnMut(u64, u64)) -> std::result::Result<(), String> {
    // Kept on another drive that isn't connected: a new folder in its place
    // would mean getting all of them again.
    if let Ok(to) = fs::read_link(root(home)).map_err(|_| ()).and_then(|t| if t.exists() { Err(()) } else { Ok(t) }) {
        return Err(format!("Voices and picture makers are kept in {}, and that drive isn't connected. Connect it, then try again.", to.display()));
    }
    let d = dir(home, a.key);
    let parts_dir = root(home).join(".parts");
    fs::create_dir_all(&d).and_then(|_| fs::create_dir_all(&parts_dir)).map_err(|e| format!("Couldn't make the add-on's folder: {e}"))?;
    let _turn = my_turn(home, a.key, stop)?;
    let total = a.bytes();
    // Got before: archives already unpacked stay as they are.
    let had = marker(home, a.key).exists();
    let unpacked = |p: &Part, sub: &str| had && if sub.is_empty() { d.join(archive_stem(p)).is_dir() } else { d.join(sub).is_dir() && (sub != SD_DIR || picture_engine(home).exists()) };
    let merged = |p: &Part| stamp(&d, p).is_some_and(|s| s.exists());
    forget_older(&d, a);
    // What is not unpacked yet takes its share of the room it all needs.
    let share = |p: &Part| if a.takes > 0 { (a.takes as f64 * p.bytes as f64 / total.max(1) as f64) as u64 } else { p.bytes * 3 };
    // Room for what is left to fetch, the unpacked copies and some to spare.
    // What is here already needs none: a 46 MB piece was turned away for
    // want of room for all the gigabytes that were there.
    let need = a.parts.iter().map(|p| {
        let left = p.bytes - fs::metadata(parts_dir.join(piece(p))).map(|m| m.len().min(p.bytes)).unwrap_or(0);
        match &p.unpack {
            Unpack::Keep(n) if fs::metadata(d.join(n)).is_ok_and(|m| m.len() == p.bytes) => 0,
            Unpack::Keep(_) => left,
            Unpack::Into(sub) if unpacked(p, sub) => 0,
            Unpack::Into(_) => left + p.bytes * 2,
            Unpack::Merge { .. } if merged(p) => 0,
            Unpack::Merge { .. } => left + share(p),
        }
    }).sum::<u64>() + (2 << 30);
    // Measured where the add-ons really are: the folder may be a link to
    // another drive (a models drive, 5.107), not the home folder's.
    if let Ok(free) = util::free_bytes(&d) {
        if free < need {
            return Err(format!("There isn't room for it: it needs about {} free on the drive that keeps Local AI's add-ons.", util::human_size(need)));
        }
    }
    let mut before = 0u64;
    for p in &a.parts {
        let file = parts_dir.join(piece(p));
        let done_already = match &p.unpack {
            Unpack::Keep(n) => {
                let kept = d.join(n);
                // From the archive it used to come in: not fetched again.
                (had && a.key == "voice" && kept.is_file()) || fs::metadata(&kept).map(|m| m.len() == p.bytes).unwrap_or(false) && sha256(&kept).as_deref() == Some(p.sha256)
            }
            Unpack::Into(sub) => unpacked(p, sub),
            Unpack::Merge { .. } => merged(p),
        };
        if !done_already {
            // All of it may be here already, when it was unpacking that broke
            // off. Asking for "the rest" of a whole file is an error to some.
            let whole = fs::metadata(&file).is_ok_and(|m| m.len() == p.bytes);
            let mut get = |url: &str| util::download_carrying_on(&file, 5, true, || fetch(url, &file, stop, &mut |n| progress(before + n.min(p.bytes), total)).map_err(util::Error)).map_err(|e| e.0);
            let mut code = if whole { 0 } else { get(&p.url)? };
            if let Some(other) = mirror(&p.url).filter(|_| code != 0 && code != 23 && !stop.load(Ordering::Relaxed)) {
                code = get(&other)?;
            }
            if stop.load(Ordering::Relaxed) {
                return Err("Stopped.".into());
            }
            if code == 23 {
                return Err(DRIVE_FULL.into());
            }
            if code != 0 {
                return Err("The download didn't finish. Check the internet connection and try again; it carries on from where it stopped.".into());
            }
            if sha256(&file).as_deref() != Some(p.sha256) {
                let _ = fs::remove_file(&file);
                return Err(format!("{} didn't arrive whole, so it was thrown away. Try again. If this happens twice, its maker has replaced the file: look for a DiscoveryOS upgrade.", part_name(p)));
            }
            match &p.unpack {
                Unpack::Keep(n) => {
                    let to = d.join(n);
                    // With an older version here the add-on counts as ready
                    // already: what takes a place is on the drive first.
                    let _ = fs::File::open(&file).and_then(|f| f.sync_all());
                    to.parent().map_or(Ok(()), fs::create_dir_all).and_then(|_| fs::rename(&file, &to)).map_err(|e| format!("Couldn't keep {n}: {e}"))?
                }
                Unpack::Into(sub) => {
                    // Unpacked aside and moved over whole, so stopping halfway
                    // never leaves a piece that passes for all of it.
                    let aside = d.join(".unpacking");
                    let _ = fs::remove_dir_all(&aside);
                    let _ = fs::create_dir_all(&aside);
                    let ok = unpack(&file, &aside) && settled(&aside) && if sub.is_empty() { move_all(&aside, &d) } else { take_place(&aside, &d.join(sub)) };
                    let _ = fs::remove_dir_all(&aside);
                    if !ok {
                        return Err(format!("{} couldn't be unpacked.", part_name(p)));
                    }
                    let _ = fs::remove_file(&file);
                }
                Unpack::Merge { into, strip, keep, skip } => {
                    // Straight into place: the stamp says this one is whole,
                    // and comes only once its files are really on the drive.
                    let to = d.join(into);
                    let ok = fs::create_dir_all(&to).is_ok() && unpack_with(&file, &to, *strip, keep, skip);
                    settled(&to);
                    let kept = ok && stamp(&d, p).is_some_and(|s| s.parent().is_some_and(|x| fs::create_dir_all(x).is_ok()) && fs::write(&s, b"").is_ok());
                    if !kept {
                        return Err(format!("{} couldn't be unpacked. Is the drive full?", part_name(p)));
                    }
                    let _ = fs::remove_file(&file);
                }
            }
        }
        before += p.bytes;
        progress(before, total);
    }
    // Programs in archives keep their marks, but be sure.
    for exe in [voice_files(home).tts, voice_files(home).stt, picture_files(home).cli] {
        if exe.exists() {
            let _ = Command::new("chmod").arg("+x").arg(&exe).status();
        }
    }
    let _ = fs::remove_dir(&parts_dir);
    // An older picture maker left from before goes.
    if a.key == "pictures" {
        if let Ok(rd) = fs::read_dir(&d) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if (n == "sd" || n.starts_with("sd-")) && n != SD_DIR && e.path().is_dir() {
                    let _ = fs::remove_dir_all(e.path());
                }
            }
        }
    }
    if a.key == "phone" {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().starts_with("core-") && e.file_name() != SIMPLEX_DIR {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }
    // An older engine left from before goes.
    if a.key == "voice" {
        if let Ok(rd) = fs::read_dir(&d) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if n.starts_with("sherpa-onnx-v") && n != SHERPA {
                    let _ = fs::remove_dir_all(e.path());
                }
            }
        }
    }
    if let Some(finish) = a.finish {
        // Its real place, in case the add-ons are a link to another drive.
        finish(&d.canonicalize().unwrap_or_else(|_| d.clone()), stop)?;
    }
    // On the drive first, then said to be: a power cut in between left
    // programs and models that were there by name and empty.
    util::settle_all();
    fs::write(marker(home, a.key), b"").map_err(|e| e.to_string())?;
    util::sync_dir(&d);
    Ok(())
}

/// Everything written there is really on the drive. True always, for an older
/// `sync` or a drive that can't is no reason to refuse an add-on.
fn settled(d: &Path) -> bool {
    let _ = Command::new("sync").arg("-f").arg(d).status();
    true
}

/// The mark that one of several archives for a folder is unpacked.
fn stamp(d: &Path, p: &Part) -> Option<PathBuf> {
    match p.unpack {
        Unpack::Merge { into, .. } => Some(d.join(".got").join(format!("{}@{}", into.replace('/', "-"), part_name(p)))),
        _ => None,
    }
}

/// A folder with an archive of an older version in it is made anew: the two
/// versions' files would lie mixed.
fn forget_older(d: &Path, a: &Addon) {
    let now: Vec<PathBuf> = a.parts.iter().filter_map(|p| stamp(d, p)).collect();
    for e in fs::read_dir(d.join(".got")).into_iter().flatten().flatten() {
        if now.contains(&e.path()) {
            continue;
        }
        let _ = fs::remove_file(marker_in(d));
        let name = e.file_name().to_string_lossy().into_owned();
        let into = name.split('@').next().unwrap_or("").to_string();
        let same: Vec<&Part> = a.parts.iter().filter(|p| matches!(p.unpack, Unpack::Merge { into: i, .. } if i.replace('/', "-") == into)).collect();
        for p in &same {
            if let Some(s) = stamp(d, p) {
                let _ = fs::remove_file(s);
            }
        }
        if let Some(Unpack::Merge { into, .. }) = same.first().map(|p| p.unpack.clone()).filter(|_| !into.is_empty()) {
            let _ = fs::remove_dir_all(d.join(into));
        }
        let _ = fs::remove_file(e.path());
    }
}

/// Move a file or folder to a place, over what was there.
fn take_place(from: &Path, to: &Path) -> bool {
    if to.is_dir() {
        let _ = fs::remove_dir_all(to);
    }
    fs::rename(from, to).is_ok()
}

fn move_all(from: &Path, to: &Path) -> bool {
    fs::read_dir(from).is_ok_and(|rd| rd.flatten().all(|e| take_place(&e.path(), &to.join(e.file_name()))))
}

/// Unpack a tar or zip archive: bsdtar (with pacman, so always on Arch)
/// reads both; GNU tar and unzip otherwise.
fn unpack(file: &Path, into: &Path) -> bool {
    let run = |c: &mut Command| c.stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
    if util::have("bsdtar") {
        return run(Command::new("bsdtar").arg("-xf").arg(file).arg("-C").arg(into));
    }
    if file.to_string_lossy().ends_with(".zip") {
        return run(Command::new("unzip").arg("-oq").arg(file).arg("-d").arg(into));
    }
    run(Command::new("tar").arg("-xf").arg(file).arg("-C").arg(into))
}

/// The same with folders dropped from the front of each name, taking only
/// what matches `keep` and leaving out what matches `skip`.
fn unpack_with(file: &Path, into: &Path, strip: u8, keep: &[&str], skip: &[&str]) -> bool {
    let bsd = util::have("bsdtar");
    let mut c = Command::new(if bsd { "bsdtar" } else { "tar" });
    // --exclude goes before the names it is about, for GNU tar.
    c.args(skip.iter().map(|s| format!("--exclude={s}")));
    if bsd {
        c.args(keep.iter().map(|k| format!("--include={k}")));
    }
    c.arg(format!("--strip-components={strip}")).arg("-xf").arg(file).arg("-C").arg(into);
    if !bsd && !keep.is_empty() {
        c.arg("--wildcards").args(keep);
    }
    c.stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

/// curl's 23: nothing more can be written there.
pub(crate) const DRIVE_FULL: &str = "The drive is full, so the download stopped. Make room, then try again: it carries on from where it stopped.";

/// One curl run, carrying on from what `to` already holds.
pub(crate) fn fetch(url: &str, to: &Path, stop: &AtomicBool, progress: &mut dyn FnMut(u64)) -> std::result::Result<i32, String> {
    let mut c = Command::new("curl");
    // Left running when Local AI is gone, it would write into the same file
    // as the one that carries on.
    util::die_with_us(&mut c);
    let mut child = c
        .args(["-fsSL", "-C", "-", "--connect-timeout", "20", "--speed-limit", "1024", "--speed-time", "60", "-o"])
        .arg(to)
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl couldn't start: {e}"))?;
    loop {
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(0);
        }
        progress(fs::metadata(to).map(|m| m.len()).unwrap_or(0));
        match child.try_wait() {
            Ok(Some(s)) => {
                let mut said = String::new();
                if let Some(mut e) = child.stderr.take() {
                    use std::io::Read;
                    let _ = e.read_to_string(&mut said);
                }
                return Ok(util::curl_code(s.code().unwrap_or(1), &said));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(300)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Take an add-on away again.
pub fn remove(home: &Path, key: &str) {
    let d = dir(home, key);
    // Gone from sight at once, then from the drive: a kit is tens of
    // thousands of files, and a voice taken away halfway still passed for
    // one that is here. Whatever a switched-off computer left goes too.
    let gone = root(home).join(format!(".removing-{key}"));
    let _ = fs::remove_dir_all(&gone);
    if fs::rename(&d, &gone).is_err() {
        let _ = fs::remove_file(marker(home, key));
        let _ = fs::remove_dir_all(&d);
    }
    let whole = match key {
        "voice" => Some(voice()),
        "phone" => Some(phone()),
        _ => kit(key),
    };
    for p in whole.iter().flat_map(|a| &a.parts) {
        let _ = fs::remove_file(root(home).join(".parts").join(piece(p)));
    }
    let _ = fs::remove_dir_all(gone);
}

/// How much of a paused download waits to be gone on with.
pub fn waiting(home: &Path, a: &Addon) -> u64 {
    a.parts.iter().filter_map(|p| fs::metadata(root(home).join(".parts").join(piece(p))).ok()).map(|m| m.len()).sum()
}

/// Is any of a kit here: unpacked, or a download that was stopped?
pub fn begun(home: &Path, a: &Addon) -> bool {
    left(home, a) < a.bytes() || a.parts.iter().any(|p| root(home).join(".parts").join(piece(p)).exists())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("discovery-addon-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn an_addon_arrives_checked_and_unpacked() {
        let src = tmp("src");
        fs::write(src.join("model.bin"), b"weights").unwrap();
        fs::create_dir_all(src.join("pack/bin")).unwrap();
        fs::write(src.join("pack/bin/tool"), b"#!/bin/sh\n").unwrap();
        assert!(Command::new("tar").arg("-cjf").arg(src.join("pack.tar.bz2")).arg("-C").arg(&src).arg("pack").status().unwrap().success());
        let part = |f: &str, unpack| Part { url: format!("file://{}", src.join(f).display()), sha256: Box::leak(sha256(&src.join(f)).unwrap().into_boxed_str()), bytes: fs::metadata(src.join(f)).unwrap().len(), unpack };
        let a = Addon { key: "test", name: "Test", parts: vec![part("model.bin", Unpack::Keep("model.bin")), part("pack.tar.bz2", Unpack::Into(""))] , ..Default::default() };
        let home = tmp("home");
        let mut last = (0, 0);
        install(&home, &a, &AtomicBool::new(false), &mut |d, t| last = (d, t)).unwrap();
        assert!(ready(&home, "test"));
        assert_eq!(fs::read(dir(&home, "test").join("model.bin")).unwrap(), b"weights");
        assert!(dir(&home, "test").join("pack/bin/tool").exists());
        assert_eq!(last.0, last.1);
        remove(&home, "test");
        assert!(!ready(&home, "test"));
    }

    /// The window getting a kit ready and `discovery ai kit` in a terminal:
    /// both wrote into one file.
    #[test]
    fn two_never_get_the_same_addon_at_once() {
        let (src, home) = (tmp("twosrc"), tmp("two"));
        fs::write(src.join("model.bin"), b"weights").unwrap();
        static BUSY: AtomicBool = AtomicBool::new(false);
        static BOTH: AtomicBool = AtomicBool::new(false);
        fn slow(_: &Path, _: &AtomicBool) -> std::result::Result<(), String> {
            if BUSY.swap(true, Ordering::SeqCst) {
                BOTH.store(true, Ordering::SeqCst);
            }
            std::thread::sleep(Duration::from_millis(300));
            BUSY.store(false, Ordering::SeqCst);
            Ok(())
        }
        let part = Part { url: format!("file://{}", src.join("model.bin").display()), sha256: Box::leak(sha256(&src.join("model.bin")).unwrap().into_boxed_str()), bytes: 7, unpack: Unpack::Keep("model.bin") };
        let a = Addon { key: "test", name: "Test", parts: vec![part], finish: Some(slow), ..Default::default() };
        let get = || install(&home, &a, &AtomicBool::new(false), &mut |_, _| {});
        std::thread::scope(|s| {
            let all: Vec<_> = (0..3).map(|_| s.spawn(get)).collect();
            assert!(all.into_iter().all(|t| t.join().unwrap().is_ok()));
        });
        assert!(!BOTH.load(Ordering::SeqCst) && ready(&home, "test"));
        // Waiting for one's turn can be stopped.
        let held = my_turn(&home, "test", &AtomicBool::new(false)).unwrap();
        assert_eq!(install(&home, &a, &AtomicBool::new(true), &mut |_, _| {}).unwrap_err(), "Stopped.");
        drop(held);
        for d in [home, src] {
            let _ = fs::remove_dir_all(d);
        }
    }

    /// The computer went off while the voice was taken away: its engine was
    /// still there, its voices weren't, and it passed for ready.
    #[test]
    fn a_voice_half_taken_away_is_not_ready() {
        // Drives give their folders out in different orders.
        for engine_first in [true, false] {
            let home = tmp("halfgone");
            let d = dir(&home, "voice");
            let f = voice_files(&home);
            let mut all = vec![f.kokoro.join("x"), f.parakeet.join("y")];
            all.insert(if engine_first { 0 } else { 2 }, f.tts.clone());
            fs::create_dir_all(&d).unwrap();
            fs::write(marker(&home, "voice"), b"").unwrap();
            for p in all {
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                fs::write(p, b"x").unwrap();
            }
            for n in 0..2000 {
                fs::write(f.tts.with_file_name(format!("f{n}")), b"").unwrap();
                fs::write(f.parakeet.join(format!("f{n}")), b"").unwrap();
            }
            fs::create_dir_all(root(&home).join(".parts")).unwrap();
            let paused = root(&home).join(".parts").join(piece(&voice().parts[1]));
            fs::write(&paused, b"half").unwrap();
            // Another program looks while it goes: never ready with a piece missing.
            let over = AtomicBool::new(false);
            std::thread::scope(|s| {
                let look = s.spawn(|| {
                    while !over.load(Ordering::Relaxed) {
                        let here = f.kokoro.join("x").exists() && f.parakeet.join("y").exists();
                        if !here && ready(&home, "voice") {
                            return false;
                        }
                    }
                    true
                });
                remove(&home, "voice");
                over.store(true, Ordering::Relaxed);
                assert!(look.join().unwrap(), "ready without its voices");
            });
            assert!(!d.exists() && !paused.exists());
            let _ = fs::remove_dir_all(home);
        }
    }

    #[test]
    fn several_archives_make_one_folder_and_a_newer_one_replaces_it() {
        let src = tmp("merge");
        let tarball = |name: &str, files: &[&str]| {
            let top = src.join(name);
            for f in files {
                fs::create_dir_all(top.join("part").join(f).parent().unwrap()).unwrap();
                fs::write(top.join("part").join(f), name).unwrap();
            }
            let t = src.join(format!("{name}.tar.gz"));
            assert!(Command::new("tar").arg("-czf").arg(&t).arg("-C").arg(&src).arg(name).status().unwrap().success());
            Part { url: format!("file://{}", t.display()), sha256: Box::leak(sha256(&t).unwrap().into_boxed_str()), bytes: fs::metadata(&t).unwrap().len(), unpack: Unpack::Merge { into: "tools", strip: 2, keep: &[], skip: &["*/doc/big", "*/doc/big/*"] } }
        };
        fn passes(d: &Path, _: &AtomicBool) -> std::result::Result<(), String> {
            fs::write(d.join("passed"), b"").map_err(|e| e.to_string())
        }
        fn fails(_: &Path, _: &AtomicBool) -> std::result::Result<(), String> {
            Err("The app didn't build.".into())
        }
        let mut a = Addon { key: "test", name: "Test", parts: vec![tarball("one-1", &["bin/one", "doc/big/page"]), tarball("two-1", &["bin/two"])], finish: Some(fails), ..Default::default() };
        let home = tmp("mergehome");
        let d = dir(&home, "test");
        let get = |a: &Addon| install(&home, a, &AtomicBool::new(false), &mut |_, _| {});
        assert_eq!(left(&home, &a), a.bytes());
        // Everything arrived but the last step failed: not ready, and nothing is fetched again.
        assert_eq!(get(&a).unwrap_err(), "The app didn't build.");
        assert!(!ready(&home, "test") && left(&home, &a) == 0);
        assert!(d.join("tools/bin/one").exists() && d.join("tools/bin/two").exists() && !d.join("tools/doc/big/page").exists());
        a.finish = Some(passes);
        for p in &a.parts {
            fs::rename(p.url.strip_prefix("file://").unwrap(), src.join("gone")).unwrap();
        }
        get(&a).unwrap();
        assert!(ready(&home, "test") && d.join("passed").exists());
        // A newer version of one: the folder is made anew, without the old one's files.
        a.parts = vec![tarball("one-2", &["bin/uno"]), tarball("two-1", &["bin/two"])];
        get(&a).unwrap();
        assert!(d.join("tools/bin/uno").exists() && d.join("tools/bin/two").exists() && !d.join("tools/bin/one").exists());
        let _ = fs::remove_dir_all(&home);
        let _ = fs::remove_dir_all(&src);
    }

    #[test]
    fn a_new_voice_engine_comes_without_fetching_the_voices_again() {
        // A voice got with 5.86: the old engine, the models, the marker.
        let home = tmp("upgrade");
        let d = dir(&home, "voice");
        fs::create_dir_all(d.join("sherpa-onnx-v2.0.3-linux-x64-shared/bin")).unwrap();
        fs::create_dir_all(d.join("kokoro-int8-en-v0_19")).unwrap();
        fs::create_dir_all(d.join("ears")).unwrap();
        fs::write(d.join("ears/tokens.txt"), b"older").unwrap();
        fs::write(marker(&home, "voice"), b"").unwrap();
        assert!(!ready(&home, "voice") && needs_update(&home, "voice"));
        // The new engine as an archive; the models' address leads nowhere, so fetching them would fail.
        let src = tmp("upsrc");
        fs::create_dir_all(src.join(format!("{SHERPA}/bin"))).unwrap();
        fs::write(src.join(format!("{SHERPA}/bin/sherpa-onnx-offline-tts")), b"#!/bin/sh\n").unwrap();
        fs::write(src.join(format!("{SHERPA}/bin/sherpa-onnx-offline")), b"#!/bin/sh\n").unwrap();
        let tarball = src.join(format!("{SHERPA}.tar.bz2"));
        assert!(Command::new("tar").arg("-cjf").arg(&tarball).arg("-C").arg(&src).arg(SHERPA).status().unwrap().success());
        let a = Addon {
            key: "voice",
            name: "Voice",
            parts: vec![
                Part { url: format!("file://{}", tarball.display()), sha256: Box::leak(sha256(&tarball).unwrap().into_boxed_str()), bytes: fs::metadata(&tarball).unwrap().len(), unpack: Unpack::Into("") },
                Part { url: "file:///nowhere/tokens.txt".into(), sha256: "00", bytes: 10, unpack: Unpack::Keep("ears/tokens.txt") },
                Part { url: format!("file://{}/kokoro-int8-en-v0_19.tar.bz2", src.join("missing").display()), sha256: "00", bytes: 1 << 50, unpack: Unpack::Into("") }, // here already, so it needs no room
            ],
            ..Default::default()
        };
        install(&home, &a, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
        assert!(ready(&home, "voice"));
        assert!(!d.join("sherpa-onnx-v2.0.3-linux-x64-shared").exists(), "the old engine is gone");
        assert!(d.join("kokoro-int8-en-v0_19").exists());
        let _ = fs::remove_dir_all(&home);
        let _ = fs::remove_dir_all(&src);
    }

    #[test]
    fn a_damaged_download_is_thrown_away() {
        let src = tmp("bad");
        fs::write(src.join("model.bin"), b"weights").unwrap();
        let a = Addon { key: "pictures", name: "Pictures", parts: vec![Part { url: format!("file://{}", src.join("model.bin").display()), sha256: "00", bytes: 7, unpack: Unpack::Keep("model.bin") }] , ..Default::default() };
        let home = tmp("badhome");
        let e = install(&home, &a, &AtomicBool::new(false), &mut |_, _| {}).unwrap_err();
        assert!(e.contains("didn't arrive whole"), "{e}");
        assert!(!ready(&home, "pictures"));
    }

    #[test]
    fn the_real_addons_are_sized_and_pinned() {
        for a in [voice(), pictures()] {
            assert!(a.parts.iter().all(|p| p.sha256.len() == 64 && p.url.starts_with("https://")));
        }
        assert!(voice().bytes() < 850_000_000);
        // Each file lands where hearing looks for it.
        let h = Path::new("/h");
        let ears: Vec<PathBuf> = voice().parts.iter().filter_map(|p| if let Unpack::Keep(n) = p.unpack { Some(dir(h, "voice").join(n)) } else { None }).collect();
        for f in ["encoder.int8.onnx", "decoder.int8.onnx", "joiner.int8.onnx", "tokens.txt"] {
            assert!(ears.contains(&voice_files(h).parakeet.join(f)), "{f}");
        }
        assert!(pictures().bytes() > 5_000_000_000 && pictures().bytes() < 6_000_000_000);
    }

    #[test]
    fn picture_models_share_files_and_each_is_whole() {
        let ms = picture_models();
        assert!(ms.len() >= 5);
        let keys: HashSet<&str> = ms.iter().map(|m| m.key.as_str()).collect();
        assert_eq!(keys.len(), ms.len(), "keys are unique");
        for m in &ms {
            assert!(m.files.iter().all(|(_, p)| p.sha256.len() == 64 && p.url.starts_with("https://")), "{}", m.name);
            let whole = m.files.iter().any(|(r, _)| *r == Role::Whole);
            let split = m.files.iter().any(|(r, _)| *r == Role::Diffusion);
            assert!(whole != split, "{} has one drawing model", m.name);
            // The same file name always means the same file.
            for o in &ms {
                for (_, a) in &m.files {
                    for (_, b) in &o.files {
                        if keep_name(a) == keep_name(b) {
                            assert_eq!((a.sha256, a.bytes), (b.sha256, b.bytes));
                        }
                    }
                }
            }
        }
        assert!(ms[0].edits && ms.iter().filter(|m| m.edits).count() == 3);
        let by = |k: &str| ms.iter().find(|m| m.key == k).unwrap().clone();
        // FLUX.3 Image Klein borrows klein's picture decoder; Qwen-Image 2.1 sees pictures to change them.
        assert!(by("flux3-klein").files.iter().any(|(r, p)| *r == Role::Vae && keep_name(p) == "flux2-vae.safetensors"));
        assert!(by("qwen-image-21").files.iter().any(|(r, _)| *r == Role::LlmVision));
        let home = tmp("pics");
        assert_eq!(picture_model(&home).key, "klein");
        // With klein here, Z-Image Turbo needs only its own two files.
        let d = dir(&home, "pictures");
        fs::create_dir_all(&d).unwrap();
        for (_, p) in &ms[0].files {
            let f = fs::File::create(d.join(keep_name(p))).unwrap();
            f.set_len(p.bytes).unwrap();
        }
        let (zt, f3) = (by("zimage"), by("flux3-klein"));
        assert!(picture_model_here(&home, &ms[0]) && !picture_model_here(&home, &zt));
        assert_eq!(zt.bytes_more(&home), 3_864_250_304 + 335_304_388);
        assert_eq!(f3.bytes_more(&home), 2_497_281_664 + 6_151_716_032);
        let f = picture_files(&home);
        assert!(f.args.iter().any(|(fl, p)| *fl == "--llm" && p.ends_with("Qwen3-4B-Q4_K_M.gguf")));
        // Removing klein takes its files but leaves nothing another model needs.
        remove_picture_model(&home, "klein");
        assert!(!d.join("flux-2-klein-4b-Q4_0.gguf").exists());
    }

    #[test]
    fn an_older_picture_maker_is_replaced_without_fetching_the_model_again() {
        // Pictures got with 5.103: the old picture maker in sd/, klein, the marker.
        let home = tmp("sdup");
        let d = dir(&home, "pictures");
        fs::create_dir_all(d.join("sd")).unwrap();
        fs::write(d.join("sd/sd-cli"), b"#!/bin/sh\n").unwrap();
        let klein = picture_models().remove(0);
        for (_, p) in &klein.files {
            fs::File::create(d.join(keep_name(p))).unwrap().set_len(p.bytes).unwrap();
        }
        fs::write(marker(&home, "pictures"), b"").unwrap();
        assert!(!ready(&home, "pictures") && picture_engine_outdated(&home));
        assert_eq!(picture_engine_more(&home), SD_BYTES);
        // The new picture maker as a zip.
        let src = tmp("sdupsrc");
        fs::write(src.join("sd-cli"), b"#!/bin/sh\n").unwrap();
        let zip = src.join("sd.zip");
        if Command::new("zip").arg("-jq").arg(&zip).arg(src.join("sd-cli")).status().map(|s| s.success()).unwrap_or(false) {
            // Only the picture maker: checking the model's (empty stand-in) files would take long.
            let mut a = pictures_for(&klein);
            a.parts = vec![Part { url: format!("file://{}", zip.display()), sha256: Box::leak(sha256(&zip).unwrap().into_boxed_str()), bytes: fs::metadata(&zip).unwrap().len(), unpack: Unpack::Into(SD_DIR) }];
            install(&home, &a, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
            assert!(ready(&home, "pictures") && !picture_engine_outdated(&home));
            assert!(!d.join("sd").exists(), "the old picture maker is gone");
            assert_eq!(picture_files(&home).cli, d.join(SD_DIR).join("sd-cli"));
        }
        let _ = fs::remove_dir_all(&home);
        let _ = fs::remove_dir_all(&src);
    }

    /// Two models whose files have one name: the first was paused, and its
    /// piece was gone on with as the second.
    #[test]
    fn a_paused_model_is_not_taken_for_another_of_that_file_name() {
        let (home, src) = (tmp("same"), tmp("samesrc"));
        let mut made = Vec::new();
        for (n, t) in [("one", vec![b'1'; 9000]), ("two", vec![b'2'; 5000])] {
            fs::create_dir_all(src.join(n)).unwrap();
            let f = src.join(n).join("model.safetensors");
            fs::write(&f, &t).unwrap();
            let sha = sha256(&f).unwrap();
            made.push(OwnPicture { key: n.into(), name: n.into(), url: format!("file://{}", f.display()), file: format!("own-{}-model.safetensors", &sha[..8]), sha256: sha, bytes: t.len() as u64 });
        }
        let mut prefs = crate::localai::load_prefs(&home);
        prefs.own_pictures = made.clone();
        crate::localai::save_prefs(&home, &prefs).unwrap();
        let of = |i: usize| { let m = own_model(&made[i]); Addon { key: "pictures", name: "x", parts: m.files.into_iter().map(|f| f.1).collect(), ..Default::default() } };
        let (one, two) = (of(0), of(1));
        let parts = root(&home).join(".parts");
        fs::create_dir_all(&parts).unwrap();
        fs::write(parts.join(piece(&one.parts[0])), vec![b'1'; 7000]).unwrap();
        assert_eq!((waiting(&home, &one), waiting(&home, &two)), (7000, 0));
        install(&home, &two, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
        assert_eq!(waiting(&home, &one), 7000);
        // Not wanted any more: what had come of it goes along.
        remove_picture_model(&home, "one");
        assert_eq!(waiting(&home, &one), 0);
        assert!(dir(&home, "pictures").join(&made[1].file).is_file());
        for d in [&home, &src] {
            let _ = fs::remove_dir_all(d);
        }
    }


    /// Killed in the middle of a download: one left running would write into
    /// the file while the next try carries on with it.
    #[test]
    fn a_download_ends_with_who_asked_for_it() {
        use std::io::{Read, Write};
        if let Ok(url) = std::env::var("DISCOVERY_TEST_FETCH") {
            let to = std::env::temp_dir().join(format!("discovery-fetch-{}", std::process::id()));
            let _ = fetch(&url, &to, &AtomicBool::new(false), &mut |_| {});
            return;
        }
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/x", l.local_addr().unwrap());
        let mut us = Command::new(std::env::current_exe().unwrap()).args(["--exact", "localai_addons::tests::a_download_ends_with_who_asked_for_it"]).env("DISCOVERY_TEST_FETCH", url).env("no_proxy", "127.0.0.1").stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let (mut c, _) = l.accept().unwrap();
        c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut b = [0u8; 4096];
        assert!(c.read(&mut b).unwrap() > 0);
        c.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\n\r\nsome").unwrap();
        std::thread::sleep(Duration::from_millis(300));
        us.kill().unwrap();
        us.wait().unwrap();
        let end = c.read(&mut b);
        let _ = fs::remove_file(std::env::temp_dir().join(format!("discovery-fetch-{}", us.id())));
        assert!(matches!(&end, Ok(0)) || end.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::ConnectionReset), "still fetching: {end:?}");
    }
}
