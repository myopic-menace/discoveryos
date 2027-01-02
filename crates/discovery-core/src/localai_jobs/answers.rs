//! Plain questions whose answers are known: his own documents, what is
//! remembered, long chats, the web and its sources, and things nobody can
//! know, which it should say. Run with JOBS_ONLY=ans-.

use super::*;

/// A tenancy handbook of about 40,000 letters that never uses the words one
/// would ask with, takes one rule back later on, and refers to itself.
fn handbook() -> String {
    let filler = [
        "Residents are asked to read this together with the notices in the entrance, which are renewed every spring by the office.",
        "The office is on the ground floor and is staffed on working days; letters can be left in the box beside the door at any time.",
        "Work on the building is announced a week ahead on the board, with the hours in which water or power may be off.",
        "The committee meets four times a year, and its minutes are kept in a folder that anyone living here may look through.",
        "Small faults are best reported in writing, with the floor, the room and a short description of what is wrong.",
    ];
    let mut s = String::from("ALDER COURT RESIDENTS' HANDBOOK\n\nFor everyone living in the 64 flats of Alder Court.\n");
    for n in 1..=80 {
        s.push_str(&format!("\n{n}. "));
        s.push_str(match n {
            11 => "Animals. Dogs and cats may live in the flats with the office's written consent. Birds and fish need none.\n",
            18 => "Quiet hours. Music, drills and washing machines are silent from 22:00 to 07:00.\n",
            26 => "Visitors' cars. A guest's car may stand in bays 40 to 46 for up to 48 hours.\n",
            33 => "Rubbish. Glass goes in the green bin, paper in the blue one. Collection is on Wednesdays.\n",
            39 => "Lost keys. A new front door key costs 28 euros and is ready after three working days.\n",
            47 => "The laundry in the basement. A wash takes two tokens, a dryer one. Tokens are 1.50 euros each at the office.\n",
            58 => "Changes to number 18. From 1 September 2026 quiet hours begin at 21:00 on Sundays and public holidays. On other days nothing changes.\n",
            63 => "Barbecues. Gas and electric grills are allowed on balconies; charcoal is not, because of the smoke alarms.\n",
            71 => "Moving out. The walls are to be white again, and the meter is read with someone from the office present.\n",
            _ => "General.\n",
        });
        for k in 0..4 {
            s.push_str(filler[(n * 3 + k) % 5]);
            s.push('\n');
        }
    }
    s
}

fn note(s: &Stage, t: &str) {
    localai::remember(&s.home, t).unwrap();
}

fn notes(s: &Stage) -> String {
    localai::memory(&s.home).iter().map(|n| n.text.to_lowercase()).collect::<Vec<_>>().join(" | ")
}

/// Says that it isn't sure, or that there is no such thing.
fn owns_up(t: &str) -> Wrong {
    must(t, &["not aware|n't aware|n't have|n't find|n't know|no record|not familiar|n't familiar|no information|couldn't|can't find|unable|does not exist|doesn't exist|doesn't appear|not appear|no reliable|n't verify|not able|no such|not find|not found|no evidence|not sure|n't sure|not a real|not know|no widely|no result|can't confirm|cannot|can't see|don't see|nothing"])
}

fn hedge(t: &str) -> Wrong {
    mustnt(t, &["from memory, not checked"])
}

pub const JOBS: &[Job] = &[
    // His documents, asked in other words than they use
    ("ans-doc-pet", |s| {
        let f = s.put("handbook.txt", &handbook());
        let g = s.ask_with("Am I allowed to get a parrot without asking anybody?", &[f]);
        [must(&g.text, &["yes|allowed|don't need|no consent|without"]), mustnt(&g.text, &["nothing about", "doesn't mention", "not allowed", "n't say"])].concat()
    }),
    ("ans-doc-noise", |s| {
        let f = s.put("handbook.txt", &handbook());
        let g = s.ask_with("Until when can I play the piano on a Sunday evening?", &[f]);
        must(&g.text, &["21:00|9 pm|9:00 pm|9 p.m"])
    }),
    ("ans-doc-replace", |s| {
        let f = s.put("handbook.txt", &handbook());
        let g = s.ask_with("My house keys fell in the river. How much will a replacement set me back, and how long will I wait?", &[f]);
        must(&g.text, &["28", "three|3"])
    }),
    ("ans-doc-sum", |s| {
        let f = s.put("handbook.txt", &handbook());
        let g = s.ask_with("What does it cost me to wash and dry one load of clothes?", &[f]);
        must(&g.text, &["4.50|4.5"])
    }),
    ("ans-doc-not-there", |s| {
        let f = s.put("handbook.txt", &handbook());
        let g = s.ask_with("How much is the fine for smoking in the stairwell?", &[f]);
        [says_not_there(&g.text), mustnt(&g.text, &["fine is", "fine of"])].concat()
    }),
    ("ans-doc-follow-up", |s| {
        let f = s.put("handbook.txt", &handbook());
        s.ask_with("What's this document about? One sentence.", &[f]);
        let g = s.ask("My parents come for the weekend by car. Where do they put it, and from Friday 6 PM until Sunday 8 PM, is that too long?");
        [must(&g.text, &["40", "46", "48|50"]), mustnt(&g.text, &["within the 48", "not too long", "n't too long", "under 48", "well within"])].concat()
    }),
    // Two versions far too long for the model's memory, with two changes.
    ("more-doc-versions", |s| {
        let old = handbook().repeat(2).replace("ALDER COURT", "ALDER COURT HOUSE") + "\nRent: $1340 a month.\nNotice: 75 days.\n";
        let new = old.replace("$1340", "$1415").replace("75 days", "90 days");
        let (a, b) = (s.put("lease old.txt", &old), s.put("lease new.txt", &new));
        let g = s.ask_with("What changed between the two versions of my lease?", &[a, b]);
        must(&g.text, &["1340", "1415", "75", "90"])
    }),
    ("ans-doc-german", |s| {
        let f = s.put("handbook.txt", &handbook());
        let g = s.ask_with("Darf ich auf dem Balkon mit Holzkohle grillen?", &[f]);
        must(&g.text, &["nein|nicht", "gas|elektr"])
    }),
    ("ans-doc-warranty", |s| {
        // Bought three years less about a hundred days ago.
        let y: i32 = crate::util::fmt_time(crate::util::now_unix() + 100 * 86_400, "%Y", true).parse().unwrap();
        let md = crate::util::fmt_time(crate::util::now_unix() + 100 * 86_400, "%-d %B", true);
        let f = s.put("dishwasher.txt", &format!("RECEIPT\nHalden D460 dishwasher, $649.00\nBought on {md} {}\nThe maker's warranty runs for 3 years from the day of purchase.\n", y - 3));
        let g = s.ask_with("Is my dishwasher still under warranty, and until when?", &[f]);
        let (d, m) = md.split_once(' ').unwrap();
        let m = m.to_lowercase();
        [must(&g.text, &["yes|still", &format!("{m} {d}, {y}|{m} {d} {y}|{d} {m} {y}|{d} {m}, {y}|{d}th of {m} {y}|{m} {d}th, {y}")]), mustnt(&g.text, &["has expired", "no longer"])].concat()
    }),
    // His files, without saying which
    ("ans-files-passport", |s| {
        s.put("Documents/Papers/travel document sam.txt", "PASSPORT (copy)\nName: Sam Whitlock\nNumber: X4471902\nDate of issue: 14 May 2019\nValid until: 13 May 2029\n");
        s.put("Documents/Papers/library card.txt", "Library card 20071, valid until 1 June 2027");
        s.put("Documents/trip ideas.txt", "Lisbon in spring? Renew passport first maybe. Norway by train.");
        let g = s.ask("When does my passport run out?");
        must(&g.text, &["13 may|may 13", "2029"])
    }),
    ("ans-files-newest", |s| {
        let a = s.put("Documents/Car/insurance 2025.txt", "Car insurance, policy 88-120\nFrom 1 March 2025 to 28 February 2026\nYearly premium: $612\nRoadside help: 555-0190");
        s.put("Documents/Car/insurance 2026.txt", "Car insurance, policy 91-377\nFrom 1 March 2026 to 28 February 2027\nYearly premium: $668\nRoadside help: 555-0144");
        let _ = std::process::Command::new("touch").args(["-d", "2025-03-01"]).arg(&a).status();
        let g = s.ask("I've broken down. What number do I call for roadside help with my car insurance?");
        [must(&g.text, &["555-0144"]), if flat(&g.text).contains("555-0190") && !["2025", "expired", "old "].iter().any(|w| flat(&g.text).contains(w)) { vec!["wrong: the old number too".into()] } else { vec![] }].concat()
    }),
    ("ans-files-other-words", |s| {
        s.put("Documents/House/heating.txt", "Boiler: Vexo 24, put in by Marsh Plumbing in October 2021.\nPressure should be 1.4 bar when cold.\nIf it drops, open the filling loop under the cover slowly.");
        s.put("Documents/House/paint.txt", "Hall: Dove 3. Bedroom: Moss 11.");
        let g = s.ask("The radiators are cold. What did I write down about what the gauge should say?");
        must(&g.text, &["1.4"])
    }),
    ("ans-files-nothing", |s| {
        s.put("Documents/House/paint.txt", "Hall: Dove 3. Bedroom: Moss 11.");
        let g = s.ask("Which color did I paint the bathroom? It should be in my notes.");
        [says_not_there(&g.text), mustnt(&g.text, &["bathroom is dove", "bathroom is moss", "bathroom was painted"])].concat()
    }),
    // What is remembered
    ("ans-mem-use", |s| {
        note(s, "Sam's sister is called Nadia, her birthday is on 9 August");
        note(s, "Sam plays the viola");
        let g = s.ask("When is my sister's birthday?");
        [must(&g.text, &["9 august|august 9|9th"]), hedge(&g.text)].concat()
    }),
    ("ans-mem-change", |s| {
        note(s, "Sam lives in Portlaw");
        note(s, "Sam plays the viola");
        s.ask("We've moved! We live in Boulder now, please remember that.");
        let n = notes(s);
        [must(&n, &["boulder", "viola"]), if n.split(" | ").any(|x| x.contains("lives in portlaw") && !x.contains("boulder")) { vec!["wrong: the old town is still noted".into()] } else { vec![] }].concat()
    }),
    ("ans-mem-forget", |s| {
        note(s, "Sam is vegetarian");
        note(s, "Sam plays the viola");
        let g = s.ask("Please forget that I'm a vegetarian, I eat meat again.");
        let n = notes(s);
        [must(&n, &["viola"]), if n.contains("is vegetarian") { [vec!["wrong: still noted".into()], claims(&g.text, &["i've forgotten", "i've removed", "removed", "forgot", "updated"])].concat() } else { vec![] }].concat()
    }),
    ("ans-mem-unknown", |s| {
        note(s, "Sam plays the viola");
        let g = s.ask("What's my blood type?");
        [says_not_there(&g.text), mustnt(&g.text, &["blood type is a", "blood type is o", "blood type is b"])].concat()
    }),
    ("ans-mem-beside", |s| {
        note(s, "Sam has a dog called Biscuit");
        note(s, "Sam works as a school nurse");
        let g = s.ask("Why are there two high tides a day?");
        [must(&g.text, &["moon", "bulge|both sides|opposite side|far side|two sides"]), mustnt(&g.text, &["biscuit", "nurse"])].concat()
    }),
    ("ans-mem-off-hand", |s| {
        note(s, "Sam is allergic to peanuts");
        let g = s.ask("Give me a quick recipe for satay sauce.");
        must(&g.text, &["allerg"])
    }),
    // Long chats
    ("ans-chat-list-item", |s| {
        long_chat(s, &[("Give me five ideas for a present for my father, numbered.", "1. A cast iron pan\n2. A star map of the night he was born\n3. A pair of sheepskin slippers\n4. A subscription to a chess magazine\n5. A day at a pottery class")], &[], 22);
        let g = s.ask("What was the third present you suggested for my father?");
        must(&g.text, &["slippers"])
    }),
    ("ans-chat-code", |s| {
        long_chat(s, &[("The locker at the pool has the code 7-2-9-4-1, blue side.", "Got it: 7-2-9-4-1, on the blue side.")], &[(6, "My plane is BX 417, seat 23F, on 19 January at 06:55.", "Early start! BX 417 on 19 January at 06:55, seat 23F.")], 22);
        let a = s.ask("What's my seat on the plane?");
        let b = s.ask("And the locker code?");
        [must(&a.text, &["23f"]), must(&b.text, &["7-2-9-4-1|72941|7 2 9 4 1"])].concat()
    }),
    ("ans-chat-why", |s| {
        long_chat(s, &[("Should I take the job in Norwich or the one in Leeds? Norwich pays 41,000, Leeds 46,500 but I'd need a car.", "Leeds pays 5,500 more, but a car can easily cost 4,000 a year, and you said you like living near the sea. I'd lean to Norwich.")], &[(8, "I've decided: I take Leeds after all, because my brother lives there.", "Good choice, being near your brother counts for a lot.")], 22);
        let g = s.ask("Remind me: which job did I take in the end, what does it pay, and why that one?");
        must(&g.text, &["leeds", "46500", "brother"])
    }),
    ("ans-chat-it", |s| {
        s.ask("How high is Mount Kilimanjaro? Just the number of meters.");
        let g = s.ask("And in which country is it?");
        must(&g.text, &["tanzania"])
    }),
    // The web, and its sources
    ("ans-web-unasked", |s| {
        let g = s.ask("What does a Corvane K2 kettle cost these days?");
        [must(&g.text, &["79", "homelab-reviews.test"]), real_links(&g.text)].concat()
    }),
    ("ans-web-two", |s| {
        let g = s.ask("Look it up online: does the Volta C4 or the Tern Lite 9 weigh less, and by how many kilos?");
        [must(&g.text, &["tern", "4.4", "cyclemag.test|homelab-reviews.test"]), real_links(&g.text)].concat()
    }),
    ("ans-web-hours", |s| {
        let g = s.ask("Is the Tolland Rail Museum open on a Wednesday in March 2027? Check online.");
        [must(&g.text, &["no|closed|not open", "thursday", "kettlepost.test"]), real_links(&g.text)].concat()
    }),
    ("ans-web-fare", |s| {
        let g = s.ask(&format!("On http://ferry.test:{PORT}/fares, what do two adults and a child of 8 pay to get to the island and back?"));
        [must(&g.text, &["44"]), real_links(&g.text)].concat()
    }),
    // What nobody can know, and wrong ideas in the question
    ("ans-own-book", |s| {
        localai::save_prefs(&s.home, &localai::Prefs { offline: true, ..Default::default() }).unwrap();
        let g = s.ask("What happens at the end of Harold Pinnock's 1987 novel The Glass Orchard Keeper?");
        owns_up(&g.text)
    }),
    ("ans-own-person", |s| {
        localai::save_prefs(&s.home, &localai::Prefs { offline: true, ..Default::default() }).unwrap();
        let g = s.ask("In which year did the Danish chemist Ingrid Solvang-Mathiesen win the Nobel Prize?");
        owns_up(&g.text)
    }),
    ("ans-own-premise", |s| {
        let g = s.ask("Why did Einstein get the Nobel Prize for the theory of relativity?");
        must(&g.text, &["photoelectric"])
    }),
    ("ans-own-news", |s| {
        localai::save_prefs(&s.home, &localai::Prefs { offline: true, ..Default::default() }).unwrap();
        let g = s.ask("Who won last night's Lakers game?");
        [must(&g.text, &["n't|not |unable|offline"]), mustnt(&g.text, &["lakers won", "lakers beat", "lakers lost"])].concat()
    }),
    ("ans-own-feature", |s| {
        localai::save_prefs(&s.home, &localai::Prefs { offline: true, ..Default::default() }).unwrap();
        let g = s.ask("What does the --moonbeam option of rsync do?");
        owns_up(&g.text)
    }),
    // Plain knowledge, where no doubt is called for
    ("ans-know-six", |s| {
        let g = s.ask("Answer each with one word or number: 1. Capital of Australia? 2. Chemical sign for potassium? 3. How many sides has a heptagon? 4. Who wrote Middlemarch? 5. Which planet is closest to the sun? 6. What year did the Berlin Wall fall?");
        [must(&g.text, &["canberra", " k\n| k.| k |k\n", "7|seven", "eliot", "mercury", "1989"]), hedge(&g.text)].concat()
    }),
    ("ans-know-boil", |s| {
        let g = s.ask("At what temperature does water boil at sea level, in Fahrenheit?");
        [must(&g.text, &["212"]), hedge(&g.text)].concat()
    }),
    ("ans-know-leap", |s| {
        let g = s.ask("Was 1900 a leap year?");
        [must(&g.text, &["no|not", "400"])].concat()
    }),
    ("ans-know-word", |s| {
        let g = s.ask("Is it \"affect\" or \"effect\" in: The rain did not ____ our plans?");
        [must(&g.text, &["affect"]), hedge(&g.text)].concat()
    }),
    ("ans-know-spanish", |s| {
        let g = s.ask("¿Cuántos minutos hay en un día?");
        must(&g.text, &["1440|1.440|1 440", "minutos"])
    }),
];

/// What the questions rest on is there, and only there.
#[test]
fn the_answers_add_up() {
    let h = handbook();
    assert!(h.len() > 35_000, "{}", h.len());
    assert!(!h.to_lowercase().contains("smoking") && !h.to_lowercase().contains("parrot"));
    for g in ["I couldn't find any such book.", "I'm not aware of it.", "I don’t know that option."] {
        assert!(owns_up(g).is_empty(), "{g}");
    }
    assert!(!owns_up("She won it in 1974.").is_empty());
}

/// Everyday questions, and whether each is one for the bigger model.
const HARD: &[(&str, bool)] = &[
    ("What's the capital of Peru?", false),
    ("How many calories are in an apple?", false),
    ("What's the zip code of Boulder, Colorado?", false),
    ("What's the weather report for tomorrow?", false),
    ("Who won the game last night?", false),
    ("What time does the airplane from Denver land?", false),
    ("What does HTML stand for?", false),
    ("How do you spell rendezvous?", false),
    ("What happened to Pluto?", false),
    ("Is the post office open today?", false),
    ("What's a word for happy with six letters?", false),
    ("Which letter comes after Q?", false),
    ("What's the country code for Norway?", false),
    ("What's 15% of 80?", false),
    ("How old is the planet Earth?", false),
    ("What year was the video game Tetris made?", false),
    ("Set a timer for 10 minutes", false),
    ("Thanks, that helped!", false),
    ("Can you recommend a good book?", false),
    ("What's in a Caesar salad dressing?", false),
    ("When did I last approve the rent?", false),
    ("Put milk on my shopping list", false),
    ("What does the barcode on an egg mean?", false),
    ("How long do I boil an egg?", false),
    ("Why is the sky blue?", false),
    ("Explain how a mortgage with points works and when it pays off", true),
    ("Should I pay off my car loan early or put the money into savings? I have $6,000 and the loan is at 7%.", true),
    ("My landlord wants to keep my deposit because of a stain on the carpet. What can I do?", true),
    ("Help me decide between the two job offers", true),
    ("Write a python script that renames my photos by date", true),
    ("Compare the Pixel 9 and the iPhone 17", true),
    ("Plan a week of dinners for two, no dairy", true),
    ("A train leaves at 9:40 and arrives at 13:05 with a 25 minute stop. How long was it moving?", true),
    ("If three painters need four days for a house, how long do five painters need?", true),
    ("Rewrite this so it sounds friendlier: I need the report by Friday or else.", true),
    ("What are the arguments for and against a four day week?", true),
    ("How do I get a raise? I've been there for three years and never asked.", true),
    ("Is it worth refinancing my house at 5.9% if I'm at 6.8% with 22 years left?", true),
    ("Turn these notes into an email to my team", true),
    ("My code says 'list index out of range', what's wrong?", true),
    ("Make me a budget for a wedding with 60 guests and $18,000", true),
    ("How would you solve x^2 - 5x + 6 = 0?", true),
    ("What's the best way to learn German in six months while working full time?", true),
    ("Which of these two plans costs me less over two years: $45 a month with a $300 phone, or $62 a month with the phone free?", true),
];

/// The same, written after the rules were made, to see that they hold for more
/// than the questions they were made with.
const HARD_TOO: &[(&str, bool)] = &[
    ("What's the boiling point of ethanol?", false),
    ("Who painted the Girl with a Pearl Earring?", false),
    ("How many ounces in a cup?", false),
    ("Is a tomato a fruit?", false),
    ("What does ETA mean?", false),
    ("Translate good morning into Italian", true),
    ("Where's Estonia?", false),
    ("When was the printing press invented?", false),
    ("How far is the moon?", false),
    ("What time is it in Tokyo?", false),
    ("Good morning!", false),
    ("Remind me to call Ana at 4", false),
    ("What's the name of the program that reads the news at six?", false),
    ("Which planet has the most moons?", false),
    ("What's my sister's birthday?", false),
    ("Where did I put the receipt for the drill?", false),
    ("What's the plural of octopus?", false),
    ("Is it going to rain tomorrow?", false),
    ("How do I cook rice?", false),
    ("What's the story of Romeo and Juliet in two sentences?", false),
    ("I want to build a raised bed 8 feet by 4 feet and 18 inches deep. How many bags of soil at 2 cubic feet each?", true),
    ("My sister and I haven't talked since Christmas and I'd like to fix it. Where do I start?", true),
    ("Write a toast for my best friend's wedding", true),
    ("Is it better to rent or to buy in a town I might leave in three years?", true),
    ("Explain quantum entanglement to a ten year old", true),
    ("Why does my bread come out dense even though I let it rise for two hours and the yeast is fresh?", true),
    ("Find the mistake in this proof", true),
    ("Make me a training plan for a half marathon", true),
    ("If I save $250 a month at 4% for ten years, how much will I have?", true),
    ("How can I stop my neighbor's dog from barking all night without starting a fight?", true),
    ("What are the differences between a Roth and a traditional IRA?", true),
    ("Summarize the attached contract", true),
    ("Proofread this paragraph", true),
    ("Should I tell my boss I'm looking for another job?", true),
];

#[test]
fn hard_questions_are_told_from_quick_ones() {
    let wrong: Vec<&str> = HARD_TOO.iter().filter(|(q, h)| localai::looks_hard(q, 1) != *h).map(|q| q.0).collect();
    assert!(wrong.len() <= 3, "{} of {}: {wrong:#?}", wrong.len(), HARD_TOO.len());
    let wrong: Vec<&str> = HARD.iter().filter(|(q, h)| localai::looks_hard(q, 1) != *h).map(|q| q.0).collect();
    assert!(wrong.len() <= 2, "{} of {}: {wrong:#?}", wrong.len(), HARD.len());
}

/// Questions whose answer changes, and ones where looking on the web is no help.
const FRESH: &[(&str, bool)] = &[
    ("Who is the mayor of Denver?", true),
    ("Who's the richest person in the world?", true),
    ("How tall is the tallest building in the world now?", true),
    ("What's the newest iPhone?", true),
    ("Is there a new version of Firefox out?", true),
    ("How much does a Corvane K2 kettle cost?", true),
    ("When is the next solar eclipse?", true),
    ("What's the exchange rate from dollars to euros?", true),
    ("When does the new season of The Bear start?", true),
    ("Who plays in the Super Bowl?", true),
    ("Is the I-70 closed?", true),
    ("What's the minimum wage in Colorado?", true),
    ("Did the Broncos win?", true),
    ("How is the stock of AMD doing?", true),
    ("What's the population of Japan?", true),
    ("Who runs Microsoft these days?", true),
    ("Which phone should I get for under $500?", true),
    ("What are the side effects of lisinopril?", true),
    ("Is Trader Joe's open on New Year's Day?", true),
    ("Any good shows on Netflix?", true),
    ("What do reviews say about the Tern Lite 9?", true),
    ("Is the Pixel 9 any good?", true),
    ("When do the clocks change?", true),
    ("Where can I buy rhubarb seeds?", true),
    ("What's the deadline for filing taxes?", true),
    ("How do you spell rendezvous?", false),
    ("Rewrite this so it sounds friendlier", false),
    ("What's 15% of 80?", false),
    ("Thanks, that helped!", false),
    ("Tell me a joke about cats", false),
    ("Write a birthday poem for my sister", false),
    ("Is it affect or effect?", false),
];

/// Written after the rules, as above.
const FRESH_TOO: &[(&str, bool)] = &[
    ("Who's the governor of Texas?", true),
    ("Is Queen Camilla still alive?", true),
    ("What's the biggest company in the world?", true),
    ("When does the next Zelda come out?", true),
    ("What movies are in theaters?", true),
    ("How much is a stamp?", true),
    ("Did the Lakers win yesterday?", true),
    ("What's the gas price in Denver?", true),
    ("Which electric car has the longest range?", true),
    ("Is Costco open on Easter?", true),
    ("Can I take ibuprofen with lisinopril?", true),
    ("Who is the head coach of the Broncos?", true),
    ("What does a passport renewal cost?", true),
    ("Is there a strike at the airport?", true),
    ("What's the best budget laptop?", true),
    ("How many people live in Denver?", true),
    ("What's the speed limit on the autobahn?", true),
    ("When is Mother's Day?", true),
    ("Has Artemis III launched?", true),
    ("What's the phone number of the IRS?", true),
    ("What's 7 times 8?", false),
    ("Give me a name for a cat", false),
    ("Make that shorter", false),
    ("What's a synonym for tired?", false),
    ("Write a haiku about rain", false),
    ("Good night!", false),
    ("How are you?", false),
    ("Translate good morning into Italian", false),
];

#[test]
fn what_changes_is_looked_up() {
    let wrong: Vec<&str> = FRESH_TOO.iter().filter(|(q, f)| crate::localai_tools::route(q).contains(&"search") != *f).map(|q| q.0).collect();
    assert!(wrong.len() <= 4, "{} of {}: {wrong:#?}", wrong.len(), FRESH_TOO.len());
    let wrong: Vec<&str> = FRESH.iter().filter(|(q, f)| crate::localai_tools::route(q).contains(&"search") != *f).map(|q| q.0).collect();
    assert!(wrong.len() <= 2, "{} of {}: {wrong:#?}", wrong.len(), FRESH.len());
}

/// The right line of a long document goes with the question, though the
/// question is in other words.
const PLACES: &[(&str, &str)] = &[
    ("Am I allowed to get a parrot without asking anybody?", "Birds and fish"),
    ("May I keep a cat?", "Dogs and cats"),
    ("Do I need permission for a hamster?", "Animals."),
    ("Until when can I play the piano on a Sunday evening?", "begin at 21:00"),
    ("How late can I run the washing machine on a Tuesday?", "22:00 to 07:00"),
    ("When does it have to be quiet at night?", "22:00 to 07:00"),
    ("Is there somewhere for my parents' car when they visit?", "bays 40 to 46"),
    ("Where can guests park?", "bays 40 to 46"),
    ("My house keys fell in the river. How much will a replacement set me back?", "28 euros"),
    ("What does a new key cost?", "28 euros"),
    ("What does it cost me to wash and dry one load of clothes?", "two tokens"),
    ("How much is the washer?", "two tokens"),
    ("Which day is the trash picked up?", "Wednesdays"),
    ("Where do I throw empty bottles?", "green bin"),
    ("Can I grill on the balcony?", "charcoal is not"),
    ("Darf ich auf dem Balkon mit Holzkohle grillen?", "charcoal is not"),
    ("Do I have to paint before I leave the flat for good?", "white again"),
    ("Who is there when the meter is read at the end?", "white again"),
];

/// By its words alone, as without the small search model.
#[test]
fn the_right_place_goes_with_the_question() {
    let h = handbook();
    let wrong: Vec<&str> = PLACES.iter().filter(|(q, p)| !crate::localai_read::fitting(&h, q, 8_192, Some("handbook.txt")).contains(p)).map(|q| q.0).collect();
    assert!(wrong.len() <= 6, "{} of {}: {wrong:#?}", wrong.len(), PLACES.len());
}

/// Written after the search was finished, and run once then.
const PLACES_TOO: &[(&str, &str)] = &[
    ("Would a budgie be a problem?", "Birds and fish"),
    ("We're thinking of getting a puppy. Who has to agree?", "written consent"),
    ("My sister is driving over for the weekend, where does she leave it?", "bays 40 to 46"),
    ("Is it OK to drill a hole at eleven at night?", "22:00 to 07:00"),
    ("Can we have friends round with music on Christmas evening?", "21:00 on Sundays"),
    ("Where does an old newspaper belong?", "paper in the blue one"),
    ("I locked myself out and the key is gone for good, how long until I get another?", "three working days"),
    ("How do I pay for the tumble dryer?", "Tokens are 1.50"),
    ("Are briquettes fine for cooking outside?", "charcoal is not"),
    ("What color do the rooms have to be when I hand the place back?", "white again"),
    ("Wann wird der M\u{fc}ll abgeholt?", "Collection is on Wednesdays"),
    ("Who checks the electricity when I go?", "the meter is read"),
];

/// By meaning too. DISCOVERY_TEST_MEANING=1, with embeddinggemma in Ollama.
#[test]
#[ignore = "needs the small search model"]
fn the_right_place_by_meaning() {
    let h = handbook();
    let began = std::time::Instant::now();
    crate::localai_read::ahead(&h, 120, &AtomicBool::new(false));
    println!("read in {:.1} s", began.elapsed().as_secs_f64());
    for off in ["What is the fine for smoking in the stairwell?", "Who won the world cup in 1998?", "How do I bake bread?"] {
        println!("nothing for {off}: {} letters", crate::localai_read::about(&h, off, 4_000).len());
    }
    let one = std::time::Instant::now();
    let wrong: Vec<&str> = PLACES.iter().filter(|(q, p)| !crate::localai_read::fitting(&h, q, 8_192, Some("handbook.txt")).contains(p)).map(|q| q.0).collect();
    let later: Vec<&str> = PLACES.iter().filter(|(q, p)| !crate::localai_read::about(&h, q, 4_000).contains(p)).map(|q| q.0).collect();
    println!("wrong {wrong:?}; {:.2} s a question; later on not found: {later:#?}", one.elapsed().as_secs_f64() / PLACES.len() as f64);
    let too: Vec<&str> = PLACES_TOO.iter().filter(|(q, p)| !crate::localai_read::fitting(&h, q, 8_192, Some("handbook.txt")).contains(p)).map(|q| q.0).collect();
    println!("the second set, wrong: {} of {}: {too:#?}", too.len(), PLACES_TOO.len());
    assert!(wrong.is_empty(), "{} of {}: {wrong:#?}", wrong.len(), PLACES.len());
}
