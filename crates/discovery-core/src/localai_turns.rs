//! When somebody starts to talk, and when they have finished (5.178).
//!
//! It used to go by loudness alone, against a hum learnt before they began.
//! A fan that came on, a keyboard or the next table in a café were then
//! "still talking", and it listened on for three minutes. So three things
//! are looked at, 20 ms at a time: how loud it is over the hum as it is now,
//! whether there is a voice in it (a voice beats evenly, a fan, a tap and a
//! key don't), and whether it is about as loud as the one who is talking.

use std::collections::VecDeque;

pub const RATE: usize = 16_000;
/// One step: 20 ms of sound.
pub const FRAME: usize = 320;
/// The longest anyone talks without a pause, in seconds (30 until 5.159: a
/// long thought was cut off there and the rest of it was lost).
const LONGEST: usize = 180;

#[derive(Debug, Clone, PartialEq)]
pub enum Turn {
    /// Somebody began to talk.
    Started,
    /// They finished: all of it, with a little from before.
    Done(Vec<i16>),
    /// What began was too short to be words.
    Nothing,
}

/// Loudness without the frame's steady offset: some microphones sit well
/// away from zero, and that offset is not sound anyone made.
pub fn ac_rms(frame: &[i16]) -> f32 {
    if frame.is_empty() {
        return 0.0;
    }
    let mean = frame.iter().map(|s| *s as f32).sum::<f32>() / frame.len() as f32;
    (frame.iter().map(|s| (*s as f32 - mean).powi(2)).sum::<f32>() / frame.len() as f32).sqrt()
}

/// Hears whether there is a voice in the sound, a frame at a time.
#[derive(Debug, Clone, Default)]
struct Ear {
    /// The last 50 ms, at a quarter of the rate, without hiss and rumble.
    near: VecDeque<f32>,
    /// What the filters keep from one sample to the next.
    low: [f32; 3],
    rumble: [f32; 2],
    /// One bit for each of the last frames: was there a voice in it?
    past: u32,
}

impl Ear {
    const KEEP: usize = 200;
    /// 70 to 400 beats a second, in samples.
    const BEATS: std::ops::RangeInclusive<usize> = 10..=57;

    fn hear(&mut self, frame: &[i16]) -> bool {
        for c in frame.chunks_exact(4) {
            for s in c {
                // Down to what lies under about 900 Hz.
                let mut x = *s as f32;
                for l in &mut self.low {
                    *l += 0.35 * (x - *l);
                    x = *l;
                }
            }
            // And over about 90 Hz: the rumble of a room beats too.
            let mut x = self.low[2];
            for r in &mut self.rumble {
                *r += 0.13 * (x - *r);
                x -= *r;
            }
            self.near.push_back(x);
            if self.near.len() > Self::KEEP {
                self.near.pop_front();
            }
        }
        let yes = self.near.len() == Self::KEEP && self.beat() > BEAT;
        self.past = self.past << 1 | yes as u32;
        yes
    }

    /// How alike the sound is to itself one beat later, 0 to 1.
    fn beat(&mut self) -> f32 {
        let x: &[f32] = self.near.make_contiguous();
        Self::BEATS
            .map(|lag| {
                let (mut ab, mut aa, mut bb) = (0.0f32, 1.0f32, 1.0f32);
                for (p, q) in x[lag..].iter().zip(x) {
                    ab += p * q;
                    aa += p * p;
                    bb += q * q;
                }
                ab / (aa * bb).sqrt()
            })
            .fold(0.0, f32::max)
    }

    /// In how many of the last `n` frames there was one.
    fn lately(&self, n: u32) -> u32 {
        (self.past & ((1 << n) - 1)).count_ones()
    }
}

/// How long a voice is heard in this stretch of sound, in milliseconds.
pub fn voiced_ms(sound: &[i16]) -> usize {
    let mut ear = Ear::default();
    sound.chunks_exact(FRAME).filter(|f| ear.hear(f) && ac_rms(f) > 60.0).count() * 20
}

/// So much alike is a voice.
const BEAT: f32 = 0.65;

/// The quietest it has been for a second and a half, also while somebody
/// talks: they stop for breath, a fan does not.
#[derive(Debug, Clone, Default)]
struct Hum {
    smooth: f32,
    lows: VecDeque<f32>,
    low: Option<f32>,
    n: u32,
}

impl Hum {
    fn take(&mut self, level: f32) -> f32 {
        self.smooth = if self.smooth == 0.0 { level } else { self.smooth * 0.75 + level * 0.25 };
        self.low = Some(self.low.map_or(self.smooth, |l| l.min(self.smooth)));
        self.n += 1;
        if self.n % 12 == 0 {
            self.lows.extend(self.low.take());
            if self.lows.len() > 6 {
                self.lows.pop_front();
            }
        }
        self.now()
    }

    fn now(&self) -> f32 {
        // Not enough heard yet to tell.
        if self.lows.len() < 6 { 0.0 } else { self.lows.iter().copied().chain(self.low).fold(f32::MAX, f32::min) }
    }
}

/// Tells speech from quiet, 20 ms at a time.
#[derive(Debug, Clone)]
pub struct Turns {
    /// The room's own hum, as a loudness (RMS of 16-bit samples).
    floor: f32,
    hum: Hum,
    ear: Ear,
    talking: bool,
    loud_frames: u32,
    quiet_frames: u32,
    /// Frames of this turn that sounded like speech.
    voiced: u32,
    /// Those with a voice in them.
    beats: u32,
    /// How loud the one who is talking is.
    speech: f32,
    /// How loud each frame of `said` was.
    levels: Vec<f32>,
    /// How loud the person who talks with it has been.
    them: f32,
    /// How loud the room has been lately: a café falls quiet for a moment.
    room: f32,
    /// What has been said so far, with a little from before it started.
    said: Vec<i16>,
    before: VecDeque<i16>,
    /// Quiet this long ends a turn.
    pub end_after_ms: u32,
    /// The microphone comes through echo cancelling.
    pub echo_cancelled: bool,
    /// How loud its own voice comes back while it speaks.
    echo: f32,
    /// How loud that can be taken to be this time it speaks.
    echo_most: f32,
    spoken_before: bool,
    /// Frames since it last spoke (its voice lingers in the room a moment).
    since_spoke: u32,
    /// Frames it has been speaking, this time.
    spoke_for: u32,
}

impl Turns {
    pub fn new(end_after_ms: u32, echo_cancelled: bool) -> Turns {
        Turns { floor: 300.0, hum: Hum::default(), ear: Ear::default(), talking: false, loud_frames: 0, quiet_frames: 0, voiced: 0, beats: 0, speech: 0.0, levels: Vec::new(), them: 0.0, room: 0.0, said: Vec::new(), before: VecDeque::new(), end_after_ms, echo_cancelled, echo: 0.0, echo_most: 0.0, spoken_before: false, since_spoke: 1000, spoke_for: 0 }
    }

    /// Take one frame. `speaking`: it is speaking now, so only clearly
    /// louder, longer speech counts. Gives Started once, then the turn when it ends.
    pub fn take(&mut self, frame: &[i16], speaking: bool) -> Option<Turn> {
        let level = ac_rms(frame);
        let hum = self.hum.take(level);
        self.ear.hear(frame);
        // Not while they talk: then it's their own voice between the words.
        self.room = (self.room * 0.999).max(if self.talking { 0.0 } else { hum });
        self.since_spoke = if speaking { 0 } else { self.since_spoke.saturating_add(1) };
        // Its voice still rings in the room for most of a second after it stops.
        let over_speech = self.since_spoke * 20 < 800;
        self.spoke_for = if over_speech { self.spoke_for.saturating_add(speaking as u32) } else { 0 };
        if speaking && self.spoke_for <= 1 {
            // What comes back of its voice can have grown since the last time
            // (the speakers were turned up), but not by any amount: that is a
            // person who talks just as it begins, and taking them for its own
            // voice made it deaf to them for seconds (5.180).
            self.echo_most = match (self.spoken_before, self.echo_cancelled) {
                (true, _) => self.echo * 2.0 + 300.0,
                // More than that is left now and then: then it holds still for
                // itself once, and knows from there on.
                (false, true) => 360.0,
                (false, false) => f32::MAX,
            };
            self.spoken_before = true;
        }
        let (bar, min_ms) = if !over_speech {
            ((self.floor * 3.0).max(150.0), 120)
        } else if self.echo_cancelled {
            // What is left of its voice after echo cancelling is faint.
            ((self.floor * 5.0).max(self.echo * 2.5).max(900.0), 240)
        } else {
            ((self.floor * 6.0).max(self.echo * 3.0).max(3000.0), 400)
        };
        let loud = level > bar;
        if speaking && !self.talking && (self.spoke_for * 20 <= 600 || !loud) {
            // How loud its own voice comes back: learnt from the start of
            // what it says, then only from what isn't someone talking over it.
            // Quickly only as it begins: the first half of a word of someone
            // talking over it is not loud yet.
            let rise = if self.spoke_for * 20 <= 600 { 0.3 } else { 0.02 };
            self.echo = if level > self.echo { (self.echo + (level - self.echo) * rise).min(self.echo_most.max(self.echo)) } else { self.echo * 0.99 + level * 0.01 };
        }
        if !self.talking {
            // The hum follows the room slowly upward and quickly downward,
            // but not from its own voice.
            if !over_speech {
                self.floor = if level < self.floor { self.floor * 0.9 + level * 0.1 } else { self.floor * 0.995 + level * 0.005 };
                // Something that came on and stays is hum as well, at once.
                self.floor = self.floor.max(hum).clamp(30.0, 4000.0);
            }
            self.before.extend(frame.iter().copied());
            // Echo cancelling takes the first second of a voice for noise and
            // turns it down: too faint to begin a turn, and words all the
            // same (5.178: they were lost). Not its own voice, though.
            let keep = match self.since_spoke * 20 < 2500 {
                false => RATE * 3 / 2,
                // Hardly anything is left of its voice: a "stop" before the
                // word that was noticed is theirs.
                true if self.echo_cancelled && self.echo < 400.0 => RATE * 12 / 10,
                true => RATE * 4 / 10,
            };
            while self.before.len() > keep {
                self.before.pop_front();
            }
            // Words have dips in them: over its own voice, where it takes the
            // longest to be sure, one of those doesn't begin the count anew.
            // What is surely a voice, and far louder than what is left of its
            // own, counts twice: a short "stop" was over too soon (5.181).
            let sure = over_speech && self.echo_cancelled && level > bar * 2.0 && self.ear.lately(3) >= 2;
            self.loud_frames = if loud { self.loud_frames + 1 + sure as u32 } else if over_speech { self.loud_frames.saturating_sub(1) } else { 0 };
            // Over a fan a voice doesn't stand out by its loudness.
            let soft = !over_speech && level > (self.floor * 1.3).max(90.0) && self.ear.lately(10) >= 7;
            if self.loud_frames * 20 >= min_ms || soft {
                self.talking = true;
                self.quiet_frames = 0;
                self.voiced = self.loud_frames.max(if soft { 7 } else { 0 });
                self.speech = level;
                self.beats = 0;
                self.said = self.before.drain(..).collect();
                self.levels = self.said.chunks_exact(FRAME).map(ac_rms).collect();
                return Some(Turn::Started);
            }
            return None;
        }
        self.said.extend_from_slice(frame);
        self.levels.push(level);
        let floor = self.floor.max(hum);
        let voice = self.ear.lately(4) >= 2;
        let over = level > (floor * 1.3).max(90.0).max((self.speech * FAINT).min(floor * LOW));
        self.loud_frames = if over && level > floor * 2.0 { self.loud_frames + 1 } else { 0 };
        // A key or a cup put down is over at once, and has no voice in it.
        let still = over && (voice || self.loud_frames >= 5);
        self.beats += voice as u32;
        if still {
            self.voiced += 1;
            // Down only by what is surely theirs, or the next table would
            // slowly become the one who is talking.
            self.speech += (level - self.speech) * if level > self.speech { 0.1 } else if level > self.speech * 0.5 { 0.01 } else { 0.0 };
        }
        // Now and then the next table is as loud as they are: a little of it
        // doesn't hold the turn open, a word of their own does.
        self.quiet_frames = if still { self.quiet_frames.saturating_sub(WORD) } else { self.quiet_frames + 1 };
        let long = self.said.len() > RATE * LONGEST;
        if self.quiet_frames * 20 >= self.end_after_ms || long {
            return self.end();
        }
        None
    }

    /// The turn is over: what was said, when it was words.
    pub fn end(&mut self) -> Option<Turn> {
        if !std::mem::take(&mut self.talking) {
            return None;
        }
        self.loud_frames = 0;
        // A fan or a tap that came on and stays: no voice, and no breath.
        if self.beats < 4 && self.hum.now() > self.speech * 0.6 {
            self.said.clear();
            return Some(Turn::Nothing);
        }
        let mut said = std::mem::take(&mut self.said);
        self.room = self.room.max(self.hum.now());
        let (loud, from, to) = nearest(&std::mem::take(&mut self.levels), self.room);
        // In a café the next table is heard too, and became a question of
        // its own (5.181): much fainter than the one it talks with.
        if loud < self.them * LOW_VOICE && self.room > self.them * NOISY {
            // Unless they stay away: then they are heard after a few tries.
            self.them *= 0.95;
            return Some(Turn::Nothing);
        }
        if self.voiced * 20 >= 300 {
            self.them = if loud > self.them { loud } else { self.them * 0.8 + loud * 0.2 };
        }
        said.truncate(to * FRAME);
        said.drain(..from * FRAME);
        // Too short to be words (a cough, a click).
        Some(if self.voiced * 20 < 300 { Turn::Nothing } else { Turn::Done(said) })
    }

    pub fn talking(&self) -> bool {
        self.talking
    }
}

/// Who talks this much fainter than the one it talks with is somebody else,
/// where it is so loud that the room can be heard beside them.
const LOW_VOICE: f32 = 0.22;
const NOISY: f32 = 0.015;

/// How loud the nearest voice in a turn is, and the frames from its first
/// word to its last: those of others, before and after it, are left out.
fn nearest(levels: &[f32], floor: f32) -> (f32, usize, usize) {
    let n = levels.len();
    // Loudness over a fifth of a second: words, not clicks.
    let words: Vec<f32> = (0..n).map(|i| { let w = &levels[i.saturating_sub(5)..(i + 5).min(n)]; (w.iter().map(|l| l * l).sum::<f32>() / w.len() as f32).sqrt() }).collect();
    let mut sorted = words.clone();
    sorted.sort_by(f32::total_cmp);
    let Some(loud) = sorted.get(n * 9 / 10).copied() else { return (0.0, 0, n) };
    if floor < loud * NOISY {
        return (loud, 0, n);
    }
    let near = |w: &f32| *w > loud * LOW_VOICE;
    let first = words.iter().position(near).unwrap_or(0);
    let last = words.iter().rposition(near).unwrap_or(n);
    // Half a second is left before it, for a word can begin faintly, and more
    // after it: last words fade.
    (loud, if first > 40 { first - 25 } else { 0 }, if last + 100 < n { last + 60 } else { n })
}

/// How much quiet one frame of talking takes back.
const WORD: u32 = 4;
/// Fainter than this part of the one talking is somebody else, further off.
const LOW: f32 = 3.0;
const FAINT: f32 = 0.3;

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(level: i16, ms: usize) -> Vec<i16> {
        (0..RATE * ms / 1000).map(|i| if i % 2 == 0 { level } else { -level }).collect()
    }

    fn feed(t: &mut Turns, s: &[i16], over: bool) -> Vec<Turn> {
        s.chunks(FRAME).filter_map(|f| t.take(f, over)).collect()
    }

    #[test]
    fn a_quiet_microphone_is_still_heard() {
        // A desk or webcam microphone: a still room near 40, speech near 400.
        let mut t = Turns::new(700, false);
        let mut got = feed(&mut t, &tone(40, 1500), false);
        got.extend(feed(&mut t, &tone(400, 900), false));
        got.extend(feed(&mut t, &tone(40, 1000), false));
        assert_eq!(got.first(), Some(&Turn::Started));
        assert!(matches!(got.last(), Some(Turn::Done(_))), "{got:?}");
    }

    #[test]
    fn someone_talking_as_its_voice_begins_is_heard() {
        for (earlier, left) in [(0, 20), (2, 20), (2, 300)] {
            let mut t = Turns::new(700, true);
            feed(&mut t, &tone(20, 1000), false);
            for _ in 0..earlier {
                assert!(feed(&mut t, &tone(left, 3000), true).is_empty(), "its own voice, {left} left of it");
                feed(&mut t, &tone(20, 1500), false);
            }
            let got = feed(&mut t, &tone(2800, 700), true);
            assert_eq!(got.first(), Some(&Turn::Started), "{earlier} {left}");
        }
    }

    #[test]
    fn the_next_table_is_not_taken_for_them() {
        let mut t = Turns::new(700, true);
        // The room murmurs, and so it isn't quiet between words.
        let talk = |level: i16, n: usize| -> Vec<i16> { (0..n).flat_map(|_| [tone(level, 300), tone(150, 120)].concat()).collect() };
        feed(&mut t, &tone(150, 2500), false);
        let got = feed(&mut t, &[talk(3000, 6), tone(150, 1500)].concat(), false);
        assert!(matches!(got.last(), Some(Turn::Done(_))), "{got:?}");
        let got = feed(&mut t, &[talk(500, 6), tone(150, 1500)].concat(), false);
        assert!(!got.iter().any(|g| matches!(g, Turn::Done(_))), "the next table");
        // First they, then you: only your words are left.
        let got = feed(&mut t, &[talk(500, 6), talk(3000, 6), tone(150, 1500)].concat(), false);
        let Some(Turn::Done(said)) = got.last() else { panic!("{} turns", got.len()) };
        assert!(said.len() < RATE * 42 / 10, "{}", said.len());
        // In a quiet room, somebody who sits back is still heard.
        let mut t = Turns::new(700, true);
        feed(&mut t, &tone(20, 1000), false);
        feed(&mut t, &[talk(3000, 6), tone(20, 1500)].concat(), false);
        let quiet: Vec<i16> = (0..6).flat_map(|_| [tone(500, 300), tone(20, 120)].concat()).collect();
        let got = feed(&mut t, &[quiet, tone(20, 1500)].concat(), false);
        assert!(matches!(got.last(), Some(Turn::Done(_))), "sat back");
    }

    #[test]
    fn words_with_dips_are_heard_over_its_voice() {
        let mut t = Turns::new(700, true);
        feed(&mut t, &tone(20, 1000), false);
        assert!(feed(&mut t, &tone(5, 2800), true).is_empty());
        // "Stop. What about", as it came through echo cancelling.
        let words: Vec<i16> = [(130, 40), (800, 40), (2600, 180), (10, 60), (3500, 160), (2300, 120), (225, 40), (1600, 200)].iter().flat_map(|(l, ms)| tone(*l, *ms)).collect();
        assert_eq!(feed(&mut t, &words, true).first(), Some(&Turn::Started));
        // What is left of its own voice, in the same rhythm, is not.
        let mut t = Turns::new(700, true);
        feed(&mut t, &tone(20, 1000), false);
        let own: Vec<i16> = words.iter().map(|x| x / 5).collect();
        for _ in 0..5 {
            assert!(feed(&mut t, &own, true).is_empty());
        }
    }

    #[test]
    fn a_stop_as_its_voice_begins_is_heard_whole() {
        // A third of a second in, as it came through echo cancelling: "stop",
        // a breath, and the question.
        let mut t = Turns::new(700, true);
        feed(&mut t, &tone(20, 1000), false);
        let own: Vec<i16> = [(0, 380), (470, 60), (10, 60)].iter().flat_map(|(l, ms)| tone(*l, *ms)).collect();
        assert!(feed(&mut t, &own, true).is_empty());
        let said: Vec<i16> = [(2600, 180), (1100, 40), (30, 380), (2600, 80), (3100, 60), (1900, 120), (150, 60), (1700, 120)].iter().flat_map(|(l, ms)| tone(*l, *ms)).collect();
        let got = feed(&mut t, &said, true);
        assert_eq!(got.first(), Some(&Turn::Started));
        let rest = feed(&mut t, &tone(10, 1200), false);
        let Some(Turn::Done(words)) = rest.last() else { panic!("{rest:?}") };
        assert!(words.iter().filter(|x| x.abs() == 2600).count() >= RATE * 26 / 100, "the stop too");
    }

    #[test]
    fn a_microphone_with_an_offset_is_still_heard() {
        // The microphone button heard nothing: a raw microphone sitting at
        // +1500 made the hum look loud, so speech never stood out from it.
        let off = |v: Vec<i16>| v.into_iter().map(|x| x.saturating_add(1500)).collect::<Vec<_>>();
        let mut t = Turns::new(1500, false);
        let mut got = feed(&mut t, &off(tone(40, 1500)), false);
        assert!(got.is_empty(), "the offset is not speech: {got:?}");
        got.extend(feed(&mut t, &off(tone(600, 1200)), false));
        got.extend(feed(&mut t, &off(tone(40, 2000)), false));
        assert_eq!(got.first(), Some(&Turn::Started));
        assert!(matches!(got.last(), Some(Turn::Done(_))), "{got:?}");
    }

    #[test]
    fn a_turn_starts_with_speech_and_ends_with_quiet() {
        let mut t = Turns::new(700, false);
        assert!(feed(&mut t, &tone(100, 1000), false).is_empty(), "the room's hum is not speech");
        let h = feed(&mut t, &tone(5000, 1200), false);
        assert_eq!(h, vec![Turn::Started]);
        let h = feed(&mut t, &tone(100, 900), false);
        assert!(matches!(h.as_slice(), [Turn::Done(_)]), "{h:?}");
        if let [Turn::Done(p)] = h.as_slice() {
            assert!(p.len() > RATE * 12 / 10, "the speech was kept, with a little from before");
        }
    }

    /// Something like a voice: a beat of 120 a second with its overtones.
    fn vowel(level: f32, ms: usize) -> Vec<i16> {
        (0..RATE * ms / 1000).map(|i| (1..8).map(|k| (i as f32 * k as f32 * 120.0 * std::f32::consts::TAU / RATE as f32).sin() * level / k as f32).sum::<f32>() as i16).collect()
    }

    /// The rush of a fan: as loud, and nothing even about it.
    fn rush(level: f32, ms: usize) -> Vec<i16> {
        let (mut x, mut y) = (7u32, 0.0f32);
        (0..RATE * ms / 1000)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                y = y * 0.5 + ((x >> 16) as f32 / 32768.0 - 1.0) * level * 1.5;
                y as i16
            })
            .collect()
    }

    #[test]
    fn a_fan_that_comes_on_does_not_keep_the_turn_open() {
        let mut t = Turns::new(1500, false);
        feed(&mut t, &rush(40.0, 1500), false);
        assert_eq!(feed(&mut t, &vowel(3000.0, 1200), false), vec![Turn::Started]);
        let h = feed(&mut t, &rush(900.0, 5000), false);
        assert!(matches!(h.as_slice(), [Turn::Done(_)]), "{}", h.len());
        // And it is nobody talking by itself.
        let mut t = Turns::new(700, false);
        feed(&mut t, &rush(40.0, 1500), false);
        assert!(!feed(&mut t, &rush(1500.0, 6000), false).iter().any(|h| matches!(h, Turn::Done(_))));
    }

    #[test]
    fn a_voice_over_a_fan_is_heard() {
        let mut t = Turns::new(700, false);
        feed(&mut t, &rush(900.0, 6000), false);
        let both: Vec<i16> = rush(900.0, 1500).iter().zip(vowel(1400.0, 1500)).map(|(a, b)| a + b).collect();
        assert_eq!(feed(&mut t, &both, false), vec![Turn::Started]);
        assert!(matches!(feed(&mut t, &rush(900.0, 2000), false).as_slice(), [Turn::Done(_)]));
    }

    #[test]
    fn typing_does_not_keep_the_turn_open() {
        let mut t = Turns::new(700, false);
        feed(&mut t, &tone(40, 1000), false);
        feed(&mut t, &vowel(3000.0, 1000), false);
        let keys: Vec<i16> = (0..8).flat_map(|_| [rush(3000.0, 40), tone(40, 110)].concat()).collect();
        assert!(matches!(feed(&mut t, &keys, false).as_slice(), [Turn::Done(_)]));
    }

    #[test]
    fn the_faint_first_words_are_kept() {
        let mut t = Turns::new(700, false);
        feed(&mut t, &tone(40, 1000), false);
        feed(&mut t, &vowel(45.0, 900), false);
        feed(&mut t, &vowel(3000.0, 600), false);
        let h = feed(&mut t, &tone(40, 1000), false);
        assert!(matches!(h.as_slice(), [Turn::Done(s)] if s.len() > RATE * 21 / 10), "{}", h.len());
    }

    #[test]
    fn only_a_voice_counts_as_one() {
        assert!(voiced_ms(&vowel(2000.0, 1000)) > 900);
        assert!(voiced_ms(&rush(2000.0, 1000)) < 60);
    }

    #[test]
    fn a_cough_is_not_a_question() {
        let mut t = Turns::new(700, false);
        feed(&mut t, &tone(100, 500), false);
        let h = feed(&mut t, &tone(5000, 160), false);
        let h2 = feed(&mut t, &tone(100, 900), false);
        assert_eq!(h, vec![Turn::Started]);
        assert_eq!(h2, vec![Turn::Nothing]);
    }

    #[test]
    fn its_own_voice_does_not_interrupt_it_but_talking_over_it_does() {
        let mut t = Turns::new(700, false);
        feed(&mut t, &tone(100, 500), true);
        // Its own voice coming back from the speakers: moderate, steady.
        assert!(feed(&mut t, &tone(1500, 800), true).is_empty());
        let mut t = Turns::new(700, false);
        feed(&mut t, &tone(100, 1500), true);
        assert_eq!(feed(&mut t, &tone(9000, 500), true), vec![Turn::Started]);
    }

    #[test]
    fn loud_laptop_speakers_do_not_interrupt_it() {
        // Speakers right beside the microphone: its own voice comes back loud.
        let mut t = Turns::new(700, false);
        feed(&mut t, &tone(100, 500), false);
        assert!(feed(&mut t, &tone(4000, 3000), true).is_empty());
        // Someone clearly louder than that does.
        assert_eq!(feed(&mut t, &tone(16000, 600), true), vec![Turn::Started]);
    }

    #[test]
    fn the_pause_between_sentences_and_the_rooms_ring_do_not_count() {
        let mut t = Turns::new(700, false);
        feed(&mut t, &tone(100, 500), false);
        feed(&mut t, &tone(2000, 1000), true);
        // It stopped a moment ago, its voice still ringing in the room.
        assert!(feed(&mut t, &tone(1200, 400), false).is_empty());
        // Well after, normal speech counts again.
        feed(&mut t, &tone(100, 1000), false);
        assert_eq!(feed(&mut t, &tone(1200, 400), false), vec![Turn::Started]);
    }

    #[test]
    fn with_echo_cancelling_normal_speech_interrupts() {
        let mut t = Turns::new(700, true);
        feed(&mut t, &tone(100, 500), false);
        // What is left of its voice after cancelling.
        assert!(feed(&mut t, &tone(300, 1000), true).is_empty());
        assert_eq!(feed(&mut t, &tone(2500, 400), true), vec![Turn::Started]);
    }
}
