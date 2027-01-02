//! Shared logic for DiscoveryOS: system versions, updates, settings
//! carry-over, keyboards, the app catalog and file history.

pub mod about;
pub mod ai;
pub mod android;
pub mod apparmor;
pub mod claude;
pub mod crash;
pub mod appdrive;
pub mod backup;
pub mod bootcfg;
pub mod bringback;
pub mod bootentry;
pub mod bug;
pub mod careful;
pub mod catalog;
pub mod deploy;
pub mod dictate;
pub mod display;
pub mod drivehealth;
pub mod drives;
pub mod flair;
pub mod gpu;
pub mod etcmerge;
pub mod health;
pub mod homesnap;
pub mod handy;
pub mod handylog;
pub mod hwreport;
pub mod icons;
pub mod keyboard;
pub mod keyring;
pub mod look;
pub mod mic;
pub mod mouse;
pub mod names;
pub mod news;
pub mod notice;
pub mod office;
pub mod online;
pub mod perms;
pub mod layout;
pub mod library;
pub mod localai;
pub mod localai_letters;
pub mod localai_manual;
pub mod localai_math;
pub mod localai_meaning;
pub mod localai_mend;
pub mod localai_panel;
pub mod localai_playbook;
pub mod localai_pointer;
pub mod localai_names;
pub mod localai_night;
pub mod localai_pad;
pub mod localai_windows;
pub mod localai_phone;
pub mod localai_place;
pub mod localai_read;
pub mod localai_tools;
pub mod localai_translate;
pub mod localai_workflows;
#[cfg(test)]
mod localai_tricks;
#[cfg(test)]
mod localai_jobs;
pub mod localai_addons;
pub mod localai_turns;
pub mod localai_aloud;
pub mod localai_engine;
pub mod localai_voice;
pub mod localai_sound;
pub mod localai_subtitles;
pub mod localai_sums;
pub mod localai_words;
pub mod localai_days;
pub mod localai_quick;
pub mod localai_doc;
mod localai_cells;
mod localai_word;
pub mod localai_jam;
pub mod localai_corrections;
pub mod localai_lesson;
pub mod localai_make;
pub mod localai_apk;
pub mod localai_ahead;
pub mod localai_amounts;
pub mod localai_cues;
pub mod localai_events;
pub mod localai_handy;
pub mod localai_lists;
pub mod localai_sign;
pub mod localai_swap;
pub mod localai_tables;
pub mod localai_apps;
pub mod localai_box;
pub mod localai_build;
mod localai_build_native;
pub mod localai_code;
pub mod localai_check;
pub mod localai_review;
pub mod localai_page;
pub mod localai_poster;
pub mod localai_drop;
pub mod localai_schedule;
pub mod localai_shell;
pub mod localai_slides;
pub mod localai_pictures;
pub mod localai_extras;
pub mod localai_fix;
pub mod localai_import;
pub mod localai_index;
pub mod localai_guides;
pub mod localai_kit;
pub mod localai_kit_android;
pub mod localai_mcp;
pub mod localai_online;
pub mod localai_today;
pub mod localai_research;
pub mod localai_actions;
pub mod localai_show;
pub mod localai_skills;
pub mod localai_movies;
pub mod localai_obsidian;
pub mod localai_book;
mod localai_book_flow;
pub mod localai_computer;
pub mod localai_settings;
pub mod localai_undo;
pub mod localai_direct;
pub mod localai_here;
pub mod lists;
pub mod pkg;
pub mod policy;
pub mod ntfs;
pub mod printers;
pub mod progress;
pub mod qr;
pub mod readonly;
pub mod recovery;
pub mod release;
pub mod secure;
pub mod settings;
pub mod setup;
pub mod space;
pub mod steam;
pub mod tv;
pub mod tv_services;
pub mod typing;
pub mod undo;
pub mod unlock;
pub mod util;
pub mod watch;
pub mod waydroid;
pub mod window;
pub mod zen;

/// What `discovery help` prints. The helpers read it too, so their answers
/// name real commands.
pub const HELP: &str = "\
DiscoveryOS

  discovery                 Show which system versions are on this computer
  discovery update          Get updates, with a progress screen. They start being used at the next restart
  discovery back            Go back to the version before this one
  discovery undo            Undo the last thing installed or removed with pacman
  discovery undo settings   Put system settings (/etc) back as they were at an earlier good start
  discovery history FILE    List earlier copies of a file or folder in your home
  discovery restore FILE    Bring back an earlier copy (asks which one)
  discovery apps            Show how the set-up of your apps is going
  discovery app-drive       Apps on a USB drive, to install without the internet (make, install, refresh)
  discovery backup          A copy of your files on a USB or second drive (choose, now, skip FOLDER, off)
  discovery space           Room on the drive and what can be cleared; 'discovery space free' clears it
  discovery doctor          Check that everything is in order
  discovery fix             Fixes for known problems (the doctor says when one applies)
  discovery upgrade [FILE]  Install the newest DiscoveryOS build from GitHub (signed), or the upgrade file in Downloads (--check, --online, --offline)
  discovery recovery        The recovery menu (also in the startup menu)
  discovery failed-update   An update did not start? What happened and what to do next
  discovery read-only       Whether system files and the startup partition are read-only (on, off, or unlock until restart)
  really COMMAND            Run a command Discovery stopped to ask about (dd, mkfs or rm -r aimed at the system)
  discovery apparmor        Whether AppArmor guards network services (on or off)
  discovery boxes           Dev boxes: Ubuntu, Fedora, Debian and AUR apps without touching the system

Updates:
  discovery update --latest      Use today's packages instead of waiting three days
  discovery update --date DATE   Use packages from one day, for example 2026-12-01
  discovery update --ask         Let the package manager ask its questions
  discovery update --anyway      Update although Arch's news says a step by hand may be needed
  discovery update --cancel      Throw away an update that is waiting for a restart
  discovery update --add FILE    Also unpack a newer set of DiscoveryOS files
  discovery update --add FILE --files-only   The same, leaving the packages as they are
  discovery hotspot-updates on|off   Let background updates use a phone hotspot (off at first)
  discovery weekly-updates on|off    Prepare an update by itself each week (on at first)

Versions:
  discovery back 2               Go back two versions (or give a version's name)
  discovery undo 2               Undo the change before the last one
  discovery undo --list          Show what can be undone
  discovery pin [NAME]           Keep the version running now for good, with an optional name
  discovery unpin                List pinned versions; 'discovery unpin 2' releases the second
  discovery cleanup              Remove versions that are no longer needed
  discovery added                List what was added on top of the system as installed
  discovery added --export FILE  Save that list, to set up another computer the same way
  discovery added --use FILE     Add everything on a saved list to this computer
  discovery reset                Go back to the system as installed (your files stay)
  discovery firmware update      Install firmware updates from the computer's maker

Switches:
  discovery secureboot           Turn on Secure Boot with this computer's own keys
  discovery pin-unlock on|off    Unlock the drive with a short PIN (needs Secure Boot)
  discovery fingerprint on|off   Accept a fingerprint for sign-in and administrator prompts
  discovery sign-in-once on|off  After unlocking the drive, go straight to your desktop
  discovery scheduler on|off     The LAVD scheduler that keeps the desktop responsive
  discovery power-saver on|off   Switch to Power Saver on battery, and back when plugged in
  discovery adaptive-refresh on|off  Let the screen slow down when nothing moves (off by default)
  discovery unlock-screen        Show or change the design of the startup unlock screen
  discovery icons starlight|nebula|cosmic   Choose the icons
  discovery icons add FILE       Add an icon set you downloaded (.tar.xz, .zip or a folder)
  discovery look duskfall        The desktop look
  discovery look selenite|moonstone|holo|skyglass|northlight|frostline|classic   An earlier look
  discovery zen-menu short|full  A shorter right-click menu in Zen, or the full one

Extras:
  discovery ask \"QUESTION\"       Ask Claude (or Local AI) about this computer. It never runs anything
  COMMAND | discovery ask        Explain what a command printed
  discovery ask --last           Why did the last command fail?
  discovery ask --think \"...\"     The strongest model, for a hard question
  discovery ask --local \"...\"     Ask Local AI; nothing leaves the laptop
  discovery ask more \"...\"        A follow-up to the last answer
  discovery ask setup            Add or remove your Claude key, the monthly limit, who answers
  discovery ai                   Show how the Local AI extra is set up
  discovery ai on|off            Start or stop the chat page for your account
  discovery ai folders           Show which folders the assistant may look in
  discovery ai share FOLDER      Let it look in a folder (unshare takes it back, never keeps one off limits)
  discovery ai edit on|off       Let it change files in every shared folder, or only read them
  discovery ai edit on|off FOLDER   The same for one shared folder
  discovery ai schedule          List the jobs Local AI does at set times
  discovery ai models FOLDER     Keep downloaded models in another folder
  discovery ai models move FOLDER  Move the models to another folder; new ones go there too
  discovery ai kit [rust|android|guide-web|guide-cosmic|guide-android] [get|remove]
                                 Forge's kits and guides, for building apps without internet
  discovery dictate              Start or stop dictation (the Dictation extra; also Super + H)
  discovery dictate status       What dictation is doing and did last, for when it misbehaves
  sudo discovery dictate setup   Set dictation up again: the newest Handy and its speech model
  discovery mic                  Which microphone apps hear, what's wrong with it, and a 5-second test
  discovery tv                   Watch Jellyfin on a TV without a router: this computer makes its own Wi-Fi (on, off)
  discovery tv services          Your own services on that Wi-Fi: what runs here, and what is switched on
  discovery tv allow PORT [NAME]     Let phones and tablets on that Wi-Fi open a service (discovery tv block PORT: not any more)
  discovery tv name|password TEXT    Change that Wi-Fi's name or password; 'discovery tv band older' for a TV that can't see it
  discovery keyring              Whether signing in opens the keyring apps keep passwords in
  discovery keyring reset        Start a new keyring that opens with your password (the old one is kept aside)
  discovery permissions          What App Store apps may use: internet, camera, microphone, files
  discovery permissions APP camera off   Change one (allow or deny; files deny = only files you pick)
  discovery android              Folders Android (Waydroid) can see
  discovery android share FOLDER Let Android apps open a folder (in Android's Files, under Computer)
  discovery android unshare FOLDER   Take it back. The folder itself is untouched
  discovery mouse                What the extra buttons of an MX Master 3 or 4, or a Pebble, do
  discovery mouse set MOUSE BUTTON ACTION   Change one, e.g. 'discovery mouse set mx3 back Ctrl+Insert'
  discovery mouse restart        Start Solaar over (custom buttons stopped after a dock or receiver change)
  discovery recovery --restart   Restart straight into the recovery menu
  discovery windows              Restart into Windows once (when it shares this computer)
  discovery power                Battery, power profile, screen, memory and the busiest programs
  discovery animations on|off    The moving light on progress screens in the terminal (on at first; preview shows it)
  discovery sky                  The night sky with tonight's moon, in the terminal (also: orbit, moon)
  discovery deck-steam on|off    On a Steam Deck: Steam opens full-screen (Big Picture) when you sign in
  discovery drives               Other drives inside the computer; 'discovery drives open NAME' opens one at every startup
  discovery library              Your offline library (Kiwix files): editions, and newer ones on the way
  discovery library update       Look for newer editions now (they also come by themselves, over Wi-Fi)
  discovery report               A plain summary of this computer's hardware, saved in Downloads/discovery-reports
  discovery about                The build of DiscoveryOS and what is new in it
  discovery about --all          What changed in every build
";

/// Shown in `discovery help` only when an AI is set up (claude::ai_set_up).
pub const HELP_BUG: &str = "\
  discovery bug \"WHAT WENT WRONG\"   Gather and clean the logs, have the AI write a report, save it in Downloads/discovery-reports
  discovery bug --last           Add the command you just ran (and its exit status)
  discovery bug --screenshot     Add a screenshot (taken in 3 seconds; never sent to the AI)
  discovery bug --no-ai          Save the cleaned logs only; nothing goes online
  discovery bug list             Your reports, and which build fixed them
";
