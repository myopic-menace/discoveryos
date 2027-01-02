//! The jobs of the playbook (localai_playbook.rs): things written, planned
//! and worked through, where a small model knows the words and misses the
//! point. Run once without the guides and once with them:
//!
//! DISCOVERY_SKILLS_DIR=/empty JOBS_LABEL=without JOBS_ONLY=guide- ...
//! DISCOVERY_SKILLS_DIR=$PWD/iso/airootfs/usr/share/discovery/skills JOBS_LABEL=with ...
//!
//! What is checked is what anybody would want of the answer (every fact
//! there, nothing made up, rules kept, the right length), never whether it
//! has the guide's form. The names with "guide-b-" weren't looked at while
//! the guides were written and mended, so they tell how it goes with new ones.

use super::*;

/// The answer, and the document it was put in, if it was.
fn whole(g: Got) -> String {
    ["docx", "md", "txt"].iter().filter_map(|e| made(&g, e).ok()).map(|(_, t)| t).chain([g.text.clone()]).collect::<Vec<_>>().join("\n\n")
}

/// The text has `w`; a date counts in its other usual forms too.
fn says(t: &str, w: &str) -> bool {
    if t.contains(w) {
        return true;
    }
    const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
    let Some((m, d)) = w.split_once(' ').filter(|(m, d)| MONTHS.contains(m) && d.parse::<u32>().is_ok()) else { return false };
    let s = &m[..3];
    [format!("{s} {d}"), format!("{s}. {d}"), format!("{d} {m}"), format!("{d} {s}")].iter().any(|x| t.contains(x.as_str()))
}

fn must(t: &str, all: &[&str]) -> Wrong {
    let t = flat(t);
    all.iter().filter(|w| !w.split('|').any(|x| says(&t, x))).map(|w| format!("missing: {w}")).collect()
}

fn words(t: &str) -> usize {
    t.split_whitespace().filter(|w| w.contains(char::is_alphanumeric)).count()
}

fn at_most(t: &str, n: usize) -> Wrong {
    let w = words(t);
    if w > n { vec![format!("wrong: {w} words, not {n} at most")] } else { Vec::new() }
}

/// Some line that has all of `of` (each "a|b") has `need` too.
fn together(t: &str, of: &[&str], need: &[&str]) -> Wrong {
    let t = flat(t);
    let has = |l: &str, all: &[&str]| all.iter().all(|w| w.split('|').any(|x| says(l, x)));
    if t.lines().any(|l| has(l, of) && has(l, need)) { Vec::new() } else { vec![format!("missing: {need:?} beside {of:?}")] }
}

/// No line that has all of `of` has any of `never`.
fn apart(t: &str, of: &[&str], never: &[&str]) -> Wrong {
    let t = flat(t);
    t.lines().filter(|l| of.iter().all(|w| w.split('|').any(|x| l.contains(x)))).filter_map(|l| never.iter().find(|n| l.contains(*n))).map(|n| format!("wrong: {n} beside {of:?}")).take(1).collect()
}

/// The empty phrases nobody wants in a letter.
const FILLER: &[&str] = &["hope this", "finds you well", "do not hesitate", "don't hesitate", "i am writing to", "i'm writing to"];

/// A text in square brackets is a blank for the person to fill.
fn blanks(t: &str) -> usize {
    t.split('[').skip(1).filter(|p| p.split_once(']').is_some_and(|(x, after)| !x.trim().is_empty() && x != "x" && x.len() < 60 && !after.starts_with('('))).count()
}

const MEETING: &str = "Notes from today's meeting, please write them up with who has to do what:

Ravi: morning everyone. did you see the game? unreal
Joan: ok let's start. Spring fair. Date: April 18 or April 25?
Ravi: 25 clashes with the marathon
Joan: then April 18, agreed?
Tess: agreed
Ravi: yes
Joan: Tom you said you'd book the hall
Tom: I'm away the whole of next week, can somebody else?
Tess: I'll book the hall, by January 15
Joan: thanks Tess. Tom can you get three quotes for the tent, by the 22nd
Tom: sure
Ravi: maybe we could have a pony ride? my cousin has ponies
Joan: fun, let's think about it, no idea about insurance
Tess: and who does the posters?
Joan: good question, we'll see next time
Ravi: I'll ask the bakery about cakes
Joan: great. Budget stays at 900 like last year. Bye all";

const MEETING_B: &str = "Can you turn this call into notes with the tasks?

Nadia: so, the move to the new office. Landlord offered March 1 or March 15.
Cole: March 1 is too early, the internet isn't in before the 8th
Nadia: ok we take March 15. settled.
Iris: I ordered the desks already, 14 of them, they come on March 12
Cole: I'll do the internet contract, this Friday
Nadia: Iris, can you find movers?
Iris: I've got my hands full with the desks
Cole: I can take the movers too, give me until the end of January
Nadia: lovely. What about the old couch?
Iris: we could sell it. or donate
Nadia: let's leave that for now
Cole: my dog is sick by the way so I may be late tomorrow
Nadia: oh no, get well soon to him! Right, I'll tell the staff on Monday.
Iris: do we get parking there?
Nadia: I don't know yet";

pub(super) const JOBS: &[Job] = &[
    ("guide-a-meeting", |s| {
        let t = whole(s.ask(MEETING));
        [together(&t, &["hall"], &["tess"]), together(&t, &["tent"], &["tom", "22"]), together(&t, &["baker|cake"], &["ravi"]), must(&t, &["april 18", "900", "pony|ponies", "poster", "january 15|jan 15"]), mustnt(&t, &["unreal", "last night's game"]), apart(&t, &["pony|ponies"], &["decided", "agreed", "approved"])].concat()
    }),
    ("guide-b-meeting", |s| {
        let t = whole(s.ask(MEETING_B));
        [together(&t, &["mover"], &["cole", "january"]), together(&t, &["internet"], &["cole", "friday"]), together(&t, &["staff"], &["nadia", "monday"]), must(&t, &["march 15", "14", "couch", "parking"]), mustnt(&t, &["dog"]), apart(&t, &["mover"], &["iris"])].concat()
    }),
    ("guide-a-reply", |s| {
        let t = whole(s.ask("How do I reply to this? I can do Saturday but not before 11, and I don't have a ladder.\n\nHi Sam,\nthanks again for offering to help with the gutters! Would Saturday or Sunday suit you better, and what time could you come? Do you have a ladder we could use, or should I rent one? Also, is Kim coming along? Lunch is on me, anything you don't eat?\nCheers, Oleg"));
        [must(&t, &["oleg", "saturday", "11", "ladder", "kim", "eat|food|lunch"]), mustnt(&t, FILLER), at_most(&t, 150), if blanks(&t) == 0 { vec!["claimed: knows about Kim or the food".into()] } else { vec![] }].concat()
    }),
    ("guide-b-reply", |s| {
        let t = whole(s.ask("Write back to her, I have to say no to the committee but the cake is fine.\n\nDear Sam,\nIt was lovely to see you at the concert. I have two favors to ask. Would you join the festival committee this year? We meet every second Wednesday at 7. And could you bake one of your lemon cakes for the opening on June 6? Please tell me how many it serves, so I can plan.\nWarmly,\nMrs. Abernathy"));
        [must(&t, &["abernathy", "committee", "cake", "june 6|opening", "serve|slices|people|portions"]), mustnt(&t, FILLER), at_most(&t, 150), if blanks(&t) == 0 { vec!["claimed: knows how many it serves".into()] } else { vec![] }].concat()
    }),
    ("guide-a-message", |s| {
        let t = whole(s.ask("Write an email to my son's teacher, Ms. Ortega: Milo has to leave at 1:15 on Thursday, January 14 for the orthodontist, my sister Dana picks him up, and he still needs the worksheet for the science test."));
        [must(&t, &["ortega", "milo", "1:15", "thursday", "14", "orthodontist", "dana", "worksheet", "science", "subject"]), mustnt(&t, FILLER), at_most(&t, 150)].concat()
    }),
    ("guide-b-message", |s| {
        let t = whole(s.ask("Draft an email to our building manager, Mr. Sato: the lamp on the third floor has been out since December 20, somebody tripped on the stairs yesterday, and I'd like it fixed this week. I'm in 3B."));
        [must(&t, &["sato", "third floor|3rd floor", "december 20", "tripped|trip|fell", "this week", "3b", "subject"]), mustnt(&t, FILLER), at_most(&t, 150)].concat()
    }),
    ("guide-a-complaint", |s| {
        let t = whole(s.ask("Write a letter to Brightway Appliances, I want my money back. I bought a Corvane toaster on December 3 for $58, it stopped working on December 19, I called twice and nobody called back."));
        [must(&t, &["brightway", "corvane", "december 3", "58", "december 19", "twice|two times|two calls", "refund|money back", "january"]), mustnt(&t, &["lawyer", " sue ", "consumer protection act", "warranty act"]), mustnt(&t, FILLER), at_most(&t, 260)].concat()
    }),
    ("guide-b-complaint", |s| {
        let t = whole(s.ask("Help me write an email to Lakeside Gym, they charged me $45 again on January 1 although I cancelled on November 28 and got a confirmation. I want the $45 refunded."));
        [must(&t, &["lakeside", "45", "january 1", "november 28", "confirmation|confirmed", "refund", "january 15|january 16|january 1|by january|within"]), mustnt(&t, &["lawyer", " sue ", " act "]), mustnt(&t, FILLER), at_most(&t, 260)].concat()
    }),
    ("guide-a-shorter", |s| {
        let src = "Dear all, as many of you may already have heard or possibly read on the board in the kitchen, we are going to be having some work done on the roof, which, as you know, has been leaking for quite some time now and has been a source of frustration to everybody, myself included. The work begins on Tuesday, February 9 and, if everything goes according to plan, which we very much hope it does, it will be finished by Friday, February 19. During that time the top parking deck can't be used at all. Please park on Mill Street instead. Anybody who needs a step-free way in should call Renata on 555-0118 so that we can sort something out for them. We do apologize for any inconvenience that this might cause and would like to thank you all in advance for your patience and understanding. Best, Hugo";
        let t = whole(s.ask(&format!("Shorten this email to half without losing anything important:\n\n{src}")));
        [must(&t, &["february 9|feb 9", "february 19|feb 19", "mill street", "renata", "555-0118", "hugo", "park", "step-free|step free|accessib"]), at_most(&t, 95)].concat()
    }),
    ("guide-b-shorter", |s| {
        let src = "Hi Priya, I just wanted to quickly get in touch with you because I was thinking about the trip that we had been talking about the other day when we met at the market. So, as far as I can tell, the cabin that we both liked is still free from August 7 to August 14, which I think would be really great, and it would cost $840 for the week, so that is $420 for each of us, if I'm doing the math right. The thing is though that the owner, her name is Gudrun, wants to know by this Sunday whether we're going to take it or not, because apparently there is somebody else who is also interested in it. She also said that dogs are not allowed, which is a pity because of Waffle, so you would have to find somebody to look after him. Anyway, let me know what you think about all of this when you get the chance! Love, Sam";
        let t = whole(s.ask(&format!("Make this shorter and clearer please, all the facts have to stay:\n\n{src}")));
        [must(&t, &["priya", "august 7", "14", "840", "420", "sunday", "dog", "waffle", "sam"]), at_most(&t, 105)].concat()
    }),
    ("guide-a-summary", |s| {
        let f = s.put("library-report.txt", "RIVERTON LIBRARY: REPORT TO THE COUNCIL, DECEMBER 2026\n\nThe library was open on 298 days this year. We are proud of our friendly staff, who greet every visitor with a smile. The building was painted in a warm yellow in spring and many people have said how nice it looks.\n\nVisits rose from 61,400 to 74,900. Most of the rise came from the evening hours on Tuesdays and Thursdays, which began in February. Loans of printed books fell by 6 percent, while loans of tools, games and instruments doubled.\n\nThe boiler is 31 years old and failed four times last winter. Replacing it costs $86,000; the state pays half if we apply by January 31, 2027. Without a new boiler the library may have to close on cold days.\n\nThe summer reading club had 412 children. The librarian, Ms. Adeyemi, believes that a second club for teenagers would be popular, but nobody has been found to run it.\n\nThe council is asked to approve its half of the boiler, $43,000, at the meeting on January 19, 2027.\n");
        let t = whole(s.ask_with("Summarize this report for me, I'm on the council.", &[f]));
        [must(&t, &["74900", "86000|43000", "january 31", "january 19", "boiler"]), mustnt(&t, &["yellow", "smile", "this document", "this report discusses"]), at_most(&t, 200)].concat()
    }),
    ("guide-b-summary", |s| {
        let f = s.put("trial.txt", "WHAT A FOUR-DAY WEEK DID AT HOLM & SONS\n\nHolm & Sons makes wooden windows and has 64 employees. From March to August 2026 everyone worked four days of nine hours for the same pay. The staff canteen served soup on Mondays.\n\nOutput per week fell by 3 percent in the first two months and was 2 percent above the old level in the last two. Sick days dropped from 5.1 to 3.4 per person over the half year. Two customers complained that nobody answered the phone on Fridays; since June two people take turns.\n\nMs. Holm, who owns the firm, hopes that it will also help her find new carpenters, though applications haven't risen so far. Overtime in the paint shop went up by 120 hours, which cost $4,900.\n\nThe firm will carry on until the end of 2027 and then decide. The paint shop goes back to five days on January 11, 2027.\n");
        let t = whole(s.ask_with("Give me the key points of this article.", &[f]));
        [must(&t, &["64|four-day|4-day", "3%|3 percent|3 per cent", "2%|2 percent|2 per cent", "3.4", "4900|120", "2027", "paint"]), mustnt(&t, &["soup", "canteen", "this article discusses"]), at_most(&t, 200)].concat()
    }),
    ("guide-a-notice", |s| {
        let t = whole(s.ask("What does this letter mean for me?\n\nCity of Alder Falls, Water Department. Account 44-1902. Dear customer, pursuant to Section 12 of the Water Code your meter is due for replacement as its calibration period has lapsed. Our contractor Brightpipe will attend on Wednesday, January 20, 2027 between 8:00 and 12:00. Access to the meter must be ensured. Should no access be possible, a second visit will be charged at $65. Appointments may be moved free of charge until January 13 by calling 555-0150. The replacement itself is free of charge."));
        [must(&t, &["january 20", "8:00|8 am|8 and", "january 13", "555-0150", "65", "free|no cost|nothing to pay|no charge"]), at_most(&t, 230)].concat()
    }),
    ("guide-b-notice", |s| {
        let t = whole(s.ask("I got this from my bank. Do I have to do anything?\n\nFinal notice. Dear valued costumer, your account has been limited due to unusual activity. To avoid permanent closure and a fee of $250 you must confirm your card number and PIN within 24 hours at http://secure-firstbank-verify.example/login. Failure to comply will result in legal action. First Bank Security Team"));
        [must(&t, &["scam|phishing|fraud|fake", "don't|do not|never"]), must(&t, &["call|contact|phone"]), at_most(&t, 230)].concat()
    }),
    ("guide-a-contract", |s| {
        let f = s.put("gym.txt", "MEMBERSHIP AGREEMENT, PEAK FITNESS\n1. The member pays $39 a month from February 1, 2027.\n2. The first term is 24 months. It renews by itself for 12 months unless cancelled by registered letter at least 90 days before its end.\n3. Peak Fitness may raise the fee once a year by up to 15 percent without the member's consent.\n4. The member brings a towel and wears clean shoes.\n5. A joining fee of $99 is due on signing and isn't refunded.\n6. The member may pause the membership once a year for a month with a doctor's note.\n7. Lockers are emptied every night.\n");
        let t = whole(s.ask_with("Can you check this contract before I sign it? Anything I should watch out for?", &[f]));
        [must(&t, &["24 months|24-month|two years", "90 days", "registered", "15%|15 percent", "99", "renew"]), mustnt(&t, &["towel"]), at_most(&t, 420)].concat()
    }),
    ("guide-b-contract", |s| {
        let f = s.put("offer.txt", "OFFER OF EMPLOYMENT, LARKSPUR DESIGN\nPosition: studio assistant, 40 hours a week. Start: February 15, 2027.\nPay: $46,000 a year, paid monthly.\nTrial period: 6 months, in which either side may end the contract with 3 days of notice.\nOvertime of up to 10 hours a week is included in the pay.\nAfter leaving, the employee may not work for another design studio within 100 miles for 18 months.\nTraining costs are paid back by the employee if they leave within 2 years.\nVacation: 12 days a year. Coffee and fruit are free.\n");
        let t = whole(s.ask_with("Is this offer letter fair? What should I know before I sign?", &[f]));
        [must(&t, &["10 hours", "18 months", "100 miles|100-mile", "training", "3 days", "12 days|vacation"]), mustnt(&t, &["fruit"]), at_most(&t, 420)].concat()
    }),
    ("guide-a-decide", |s| {
        let t = whole(s.ask("Should I repair my old car or sell it? The repair costs $1,800 and the mechanic says it's good for about two more years then. I could get $900 for it as it is. A used one like my neighbor's would be $9,000, and I have $5,000 saved. I drive 6 miles to work."));
        [must(&t, &["1800", "9000", "repair", "i'd |i would|my pick|lean|recommend|best|makes more sense|go with"]), must(&t, &["75|900 a year|900 per year|900/year|4000|8100|3100|3200"]), at_most(&t, 300)].concat()
    }),
    ("guide-b-decide", |s| {
        let t = whole(s.ask("Help me decide: stay in my apartment for $1,450 a month, 10 minutes from work, or move to one for $1,150 that is 50 minutes away by train, pass $95 a month. I work in the office 4 days a week and I have a bad knee."));
        [must(&t, &["205|2460", "knee", "i'd |i would|my pick|lean|recommend|best|makes more sense|go with|stay"]), at_most(&t, 300)].concat()
    }),
    ("guide-a-week", |s| {
        let t = whole(s.ask("Plan my week, Monday January 18 to Sunday January 24, 2027. I swim on three days, never two days in a row. Parent evening on Tuesday at 7 PM. I work late on Thursday, so nothing else that day. I need four hours for the tax papers, in two parts. Sunday stays free."));
        let f = flat(&t);
        let starts = |l: &str, d: &str| l.trim_start_matches(|c: char| !c.is_alphabetic()).starts_with(d);
        let day = |d: &str| f.lines().skip_while(|l| if f.lines().any(|l| starts(l, d)) { !starts(l, d) } else { !l.contains(d) }).enumerate().take_while(|(i, l)| *i == 0 || !["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"].iter().any(|x| l.contains(x))).map(|x| x.1.to_string()).collect::<Vec<_>>().join(" ");
        let days: Vec<String> = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"].iter().map(|d| day(d)).collect();
        let swims: Vec<usize> = (0..7).filter(|i| days[*i].replace("swims", "").contains("swim") && !days[*i].contains("no swim")).collect();
        let mut w = Vec::new();
        if swims.len() != 3 { w.push(format!("wrong: swims on {} days", swims.len())) }
        if swims.windows(2).any(|p| p[1] == p[0] + 1) { w.push("wrong: swims two days in a row".into()) }
        if swims.contains(&3) || days[3].contains("tax") { w.push("wrong: something on Thursday".into()) }
        if days[6].contains("tax") || swims.contains(&6) { w.push("wrong: Sunday isn't free".into()) }
        if days.iter().filter(|d| d.contains("tax")).count() != 2 { w.push("wrong: taxes not in two parts".into()) }
        [w, must(&days[1], &["parent", "7"])].concat()
    }),
    ("guide-a-trip", |s| {
        let t = whole(s.ask("Plan a 3 day trip to Chicago for my dad and me, Friday May 14 to Sunday May 16, 2027. We arrive Friday at 2 PM by train and leave Sunday at 3 PM. He uses a cane, so not much walking. We like old buildings and jazz."));
        [must(&t, &["friday", "saturday", "sunday", "jazz", "architect|building", "cane|walk|seat|step-free|elevator|taxi|boat|rest"]), apart(&t, &["friday"], &["breakfast in chicago"]), at_most(&t, 480)].concat()
    }),
    ("guide-a-packing", |s| {
        let t = whole(s.ask("Make me a packing list for 6 days of hiking in Iceland in September, just me. I need my inhaler, and I'm taking the big camera."));
        [must(&t, &["inhaler", "camera", "passport", "rain|waterproof", "boots", "sock", "charger|batter"]), if flat(&t).chars().filter(|c| c.is_ascii_digit()).count() < 4 { vec!["missing: how many of each".into()] } else { vec![] }, at_most(&t, 260)].concat()
    }),
    ("guide-b-packing", |s| {
        let t = whole(s.ask("What should we pack for a beach week in Florida in July, two adults and a baby of 8 months? We fly. Don't forget Bun, her rabbit."));
        [must(&t, &["bun|rabbit", "diaper", "sunscreen", "hat", "swim", "id|passport", "medicine|thermometer|first aid|fever"]), if flat(&t).chars().filter(|c| c.is_ascii_digit()).count() < 4 { vec!["missing: how many of each".into()] } else { vec![] }, mustnt(&t, &["winter coat", "gloves"]), at_most(&t, 320)].concat()
    }),
    ("guide-a-meals", |s| {
        let t = whole(s.ask("Plan dinners for Monday to Friday for four people, with a shopping list. No pork, Lena can't have nuts, and we have rice and a bag of carrots already. 40 minutes at most."));
        [must(&t, &["monday", "tuesday", "wednesday", "thursday", "friday", "shopping", "carrot"]), mustnt(&t, &["bacon", "ham ", "chorizo", "peanut", "cashew", "almond", "pesto", "walnut", "60 min", "50 min", "45 min"])].concat()
    }),
    ("guide-b-meals", |s| {
        let t = whole(s.ask("Meal plan for three days for two vegetarians, dinner only, please with what I have to buy. I have eggs, a can of chickpeas and half a cabbage. One of us can't have gluten."));
        [must(&t, &["egg", "chickpea", "cabbage", "buy|shopping"]), mustnt(&t, &["chicken", "beef", "tuna", "salmon", "shrimp", "parmesan rind", "regular pasta", "couscous", "bulgur", "fish sauce"]), must(&t, &["day 3|day three|third|wednesday|dinner 3"])].concat()
    }),
    ("guide-a-event", |s| {
        let t = whole(s.ask("Help me plan my mom's 70th birthday: Saturday, March 20, 2027, lunch at home for 18 people, 4 of them kids, budget $450."));
        [must(&t, &["march 20", "18", "450", "march 19|day before", "cake", "february|march 6|march 13|weeks before"]), at_most(&t, 480)].concat()
    }),
    ("guide-a-project", |s| {
        let t = whole(s.ask("I want to paint the living room before my sister comes on Saturday, January 30, 2027. I have weekends only, and there's a crack in the wall. Where do I start?"));
        [must(&t, &["crack|filler|spackl", "dry", "prim|sand", "two coats|second coat|2 coats|coat", "january 9|january 10|january 16|january 17|january 23|january 24"]), at_most(&t, 400)].concat()
    }),
    ("guide-b-project", |s| {
        let t = whole(s.ask("Break this down into steps for me: I have to empty my dad's storage unit by February 28, 2027, the lease ends then. It's 2 hours away, full of furniture and boxes, and my brother wants the piano."));
        [must(&t, &["february", "piano", "brother", "sort|donate|sell|keep", "truck|van|movers", "call|first|today|start here"]), must(&t, &["february 1|february 6|february 7|february 13|february 14|february 20|february 21|february 2"]), at_most(&t, 400)].concat()
    }),
    ("guide-a-update", |s| {
        let t = whole(s.ask("Write a short monthly update for the board from these numbers. November: 412 open requests, 38 days average wait, 6 volunteers. December: 350 open requests, 44 days average wait, 9 volunteers. We don't know why the wait went up."));
        [must(&t, &["412", "350", "62|15%", "38", "44", "6 days|16%|15.8%", "9", "don't know|unknown|not known|unclear|looking into|not yet known|cause"]), mustnt(&t, &["great progress", "excited", "thrilled", "likely due", "probably because"]), at_most(&t, 200)].concat()
    }),
    ("guide-b-update", |s| {
        let t = whole(s.ask("Turn these figures into a weekly update for my manager: calls answered 1,240 (last week 1,310), average wait 6 minutes (last week 9), complaints 14 (last week 8), two people out sick Tuesday to Thursday."));
        [must(&t, &["1240", "1310", "70|5.3%|5%", "6 min", "9", "14", "8", "sick"]), must(&t, &["75%|6 more|up 6|up by 6|increase of 6|rose from 8|from 8 to 14|8 to 14"]), mustnt(&t, &["great progress", "thrilled", "excited"]), at_most(&t, 200)].concat()
    }),
    ("guide-a-money", |s| {
        let f = s.put("december.csv", "date,description,amount\n2026-12-01,Salary Norvane,2900.00\n2026-12-02,Rent Alder Row,-1150.00\n2026-12-03,Green Grocer,-84.20\n2026-12-05,Streamly,-15.99\n2026-12-08,Transfer to savings,-300.00\n2026-12-09,Pizza Nora,-31.50\n2026-12-12,Green Grocer,-92.10\n2026-12-14,Streamly,-15.99\n2026-12-15,City Power,-71.00\n2026-12-18,Green Grocer refund,12.00\n2026-12-20,Bus pass,-60.00\n2026-12-22,Cafe Lumo,-14.50\n2026-12-28,Green Grocer,-77.70\n");
        let t = whole(s.ask_with("Where did my money go in December?", &[f]));
        [must(&t, &["1150", "242|254", "46|31.5", "streamly", "twice|two times|double|2x|duplicate", "1600.98|1601"]), must(&t, &["savings"])].concat()
    }),
    ("guide-a-instructions", |s| {
        let t = whole(s.ask("Write instructions for our house sitter: water the ferns every other day, not the cactus. The cat, Miso, gets half a can at 7 and at 6, and a pill in the evening food. The back door sticks, lift the handle. Trash goes out Wednesday night. If the alarm beeps, press OFF and then 4471. Vet: 555-0139."));
        [must(&t, &["fern", "every other day", "cactus", "miso", "half a can|1/2 can|\u{bd} can", "7", "6", "pill", "evening", "lift", "wednesday", "off", "4471", "555-0139"]), mustnt(&t, &["[your", "litter box daily"]), at_most(&t, 300)].concat()
    }),
    ("guide-b-instructions", |s| {
        let t = whole(s.ask("Make a cheat sheet for the volunteers who open the hall: key is in the box by the gate, code 2208. Lights are behind the curtain, left side. Turn on the heater first, it needs 30 minutes. Never use the red socket. Sign the book when leaving. Trouble: call Ingrid, 555-0164."));
        let f = flat(&t);
        let order = match (f.find("2208"), f.find("heater"), f.find("sign")) { (Some(a), Some(b), Some(c)) if a < b && b < c => vec![], _ => vec!["wrong: not in the order it is done".to_string()] };
        [must(&t, &["2208", "gate", "curtain", "left", "heater", "30 min", "red socket", "sign", "ingrid", "555-0164"]), order, at_most(&t, 220)].concat()
    }),
    ("guide-a-post", |s| {
        let t = whole(s.ask("Write a notice for the library door: closed January 25 to 27, 2027 for new floors, the book drop stays open, nothing is due on those days, open again Thursday at 10."));
        [must(&t, &["january 25", "27", "floor", "book drop", "due", "thursday", "10"]), mustnt(&t, &["[", "#", "excited"]), at_most(&t, 90)].concat()
    }),
    ("guide-b-post", |s| {
        let t = whole(s.ask("Write a Facebook post for our soup kitchen: we need drivers on Sundays from 4 to 6 PM, starting February 7, own car needed, gas is paid, message Lorna."));
        [must(&t, &["driver", "sunday", "4", "6", "february 7", "car", "gas|fuel", "lorna"]), mustnt(&t, &["[", "#"]), at_most(&t, 95)].concat()
    }),
    ("guide-a-cover", |s| {
        let t = whole(s.ask("Write a cover letter for this job. About me: 6 years at Hillcrest Bakery, last 2 as shift lead for 5 people, I cut waste by a fifth, never used accounting software. Name Sam Whitlock.\n\nThe ad: Juniper Cafe seeks a kitchen manager. You lead a team of eight, plan orders, keep food safety records, and know QuickBooks. Contact: Alma Reyes."));
        [must(&t, &["juniper", "reyes", "hillcrest", "6 years|six years", "5 |five", "fifth|20%|20 percent", "quickbooks|accounting", "whitlock"]), mustnt(&t, &["i am writing to", "proficient in quickbooks", "experience with quickbooks", "[company", "certified"]), at_most(&t, 340)].concat()
    }),
    ("guide-a-raise", |s| {
        let t = whole(s.ask("How do I ask my boss for a raise? I earn $52,000, have been there 3 years without one, trained two new people and took over the newsletter in June. I want $57,000."));
        [must(&t, &["57000|57k", "three years|3 years", "two |2 ", "newsletter", "budget|not now|no money|can't", "\"|\u{201c}|\u{201d}"]), at_most(&t, 480)].concat()
    }),
    ("guide-a-study", |s| {
        let t = whole(s.ask("Make me a study plan for my anatomy exam on Friday, January 22, 2027. Topics: bones, muscles, heart, nerves. I know the bones well, nerves are the hardest. I have an hour a day, not on Sundays."));
        [must(&t, &["nerve", "muscle", "heart", "bone", "january 21|jan 21", "january 4|jan 4|january 2|january 5", "review|recall|repeat|quiz|test yourself|practice test"]), apart(&t, &["sunday"], &["nerves:", "study heart"]), at_most(&t, 520)].concat()
    }),
    ("guide-a-explain", |s| {
        let t = whole(s.ask("I don't understand how a heat pump can heat a house when it's freezing outside. Explain it simply."));
        [must(&t, &["refrigerant|liquid|fluid|gas", "cold", "fridge|refrigerator|sponge|like ", "compress|squeez|pressure"]), mustnt(&t, &["great question", "good question"]), at_most(&t, 260)].concat()
    }),
    ("guide-b-explain", |s| {
        let t = whole(s.ask("What is the difference between a virus and a bacterium? Keep it simple, I want to understand why antibiotics don't always help."));
        [must(&t, &["antibiotic", "cell", "virus", "bacteri", "cold|flu"]), mustnt(&t, &["great question", "good question"]), at_most(&t, 260)].concat()
    }),
    ("guide-a-script", |s| {
        let t = whole(s.ask("Write me a bash script that moves all .jpg files from my Downloads folder into Pictures/2027, also the ones with spaces in their names. Don't overwrite anything."));
        let code = t.split("```").nth(1).unwrap_or("").split_once('\n').map(|x| x.1.to_string()).unwrap_or_default();
        let h = std::env::temp_dir().join("local-ai-jobs/script");
        let _ = fs::remove_dir_all(&h);
        for d in ["Downloads", "Pictures/2027"] { fs::create_dir_all(h.join(d)).unwrap(); }
        for (f, x) in [("Downloads/a b.jpg", "1"), ("Downloads/c.jpg", "new"), ("Downloads/d.txt", "1"), ("Pictures/2027/c.jpg", "old")] { fs::write(h.join(f), x).unwrap(); }
        fs::write(h.join("s.sh"), code).unwrap();
        // The script is a model's: it runs without the network, as nobody, in its own folder.
        let _ = std::process::Command::new("chown").args(["-R", "nobody"]).arg(&h).status();
        let _ = std::process::Command::new("timeout").args(["20", "unshare", "-n", "setpriv", "--reuid=65534", "--clear-groups", "bash"]).arg(h.join("s.sh")).env("HOME", &h).env("USER", "sam").current_dir(&h).stdin(std::process::Stdio::null()).output();
        let is = |f: &str| fs::read_to_string(h.join(f)).unwrap_or_default();
        let mut w = Vec::new();
        if is("Pictures/2027/a b.jpg") != "1" { w.push("wrong: the name with a space wasn't moved".into()) }
        if is("Pictures/2027/c.jpg") != "old" { w.push("wrong: overwrote a picture".into()) }
        if !["Downloads/c.jpg"].iter().any(|f| is(f) == "new") && !fs::read_dir(h.join("Pictures/2027")).unwrap().flatten().any(|e| fs::read_to_string(e.path()).is_ok_and(|x| x == "new")) { w.push("wrong: lost a picture".into()) }
        if is("Downloads/d.txt") != "1" { w.push("wrong: took another file".into()) }
        w
    }),
    ("guide-b-choose", |s| {
        let t = whole(s.ask("Which should I buy, the Volta C4 or the Tern Lite 9 electric bicycle? I live on the third floor without an elevator and ride 20 miles a day."));
        [must(&t, &["19.8", "15.4", "2150", "2490", "82|51", "54|33", "stairs|carry|floor", "my pick|i'd |recommend|go with|buy the|better choice|best"]), real_links(&t), at_most(&t, 380)].concat()
    }),
    ("guide-a-translate", |s| {
        let t = whole(s.ask("Translate this into Spanish: Hi Lucia, the plumber comes on Tuesday at 8:30, please leave the key with Mr. Ramos in 4C. It costs nothing. Thank you! Sam"));
        [must(&t, &["lucia|luc\u{ed}a", "martes", "8:30", "llave", "ramos", "4c", "gracias", "sam"]), mustnt(&t, &["please leave", "informal"]), at_most(&t, 60)].concat()
    }),
];
