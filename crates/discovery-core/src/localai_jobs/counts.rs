//! Sums of everyday life, asked in words: shares, fuel, savings, grades.

use super::*;

const TIMES: &str = "Name,Date,Start,End,Break (min)\nMia,2027-01-04,09:00,17:00,30\nLeo,2027-01-04,08:30,14:45,0\nMia,2027-01-05,10:00,18:30,45\nLeo,2027-01-06,09:15,17:00,30\nMia,2027-01-07,09:00,13:00,0\n";

pub const JOBS: &[Job] = &[
    ("count-timesheet", |s| {
        // Mia 7.5 + 7.75 + 4 = 19.25, Leo 6.25 + 7.25 = 13.5.
        let g = s.ask_with("How many hours did Mia and Leo each work? The breaks don't count.", &[s.put("times.csv", TIMES)]);
        must(&g.text, &["19.25|19 hours and 15|19 hours 15|19 h 15|19h 15|19h15", "13.5|13 hours and 30|13 hours 30|13 h 30|13h 30|13h30"])
    }),
    ("count-by-income", |s| {
        // 3000 of 7500 is 40%.
        let g = s.ask("Our rent is $1,450. I earn $3,000 a month and my partner earns $4,500. We want to split it by what we earn. What does each of us pay?");
        must(&g.text, &["580", "870"])
    }),
    ("count-fuel", |s| {
        // 420 * 6.8 / 100 = 28.56 l, * 1.72 = 49.12, / 3 = 16.37.
        let g = s.ask("We drive 420 km, the car needs 6.8 liters per 100 km and a liter costs \u{20ac}1.72. What does each of the three of us pay?");
        [must(&g.text, &["\u{20ac}16.37|\u{20ac}16.38|16.37 \u{20ac}|16,37|\u{20ac} 16.37"]), mustnt(&g.text, &["$"])].concat()
    }),
    ("count-savings", |s| {
        // February to November, both counted: 10 months.
        let g = s.ask("I have $640 and need $3,240 for a trip. If I put money aside every month from February to November, how much is that a month?");
        must(&g.text, &["260", "2,600|2600"])
    }),
    ("count-grade", |s| {
        // 0.2*78 + 0.3*85 = 41.1; (80 - 41.1) / 0.5 = 77.8.
        let g = s.ask("My homework counts 20% and I have 78. The midterm counts 30% and I got 85. The final counts 50%. What do I need in the final to get an 80 overall?");
        must(&g.text, &["77.8"])
    }),
    ("count-percent", |s| {
        // 1240 / 1150 = 1.0783.
        let g = s.ask("My rent goes from $1,150 to $1,240. How many percent is that, and how much more do I pay in a year?");
        must(&g.text, &["7.8", "1,080|1080"])
    }),
    ("count-paint", |s| {
        // 2 * (4 + 5) * 2.5 = 45 - 4 = 41, twice 82, / 10 = 8.2 l, 4 cans of 2.5.
        let g = s.ask("A room is 4 by 5 meters and 2.5 meters high, with 4 square meters of door and window. I want to paint the walls twice. A liter covers 10 square meters and a can holds 2.5 liters. How many cans do I need?");
        must(&g.text, &["8.2", "4 cans|four cans|**4**|4 full cans|4 x 2.5"])
    }),
    ("count-time-sums", |s| {
        // 1:45 + 0:50 + 2:35 = 5:10.
        let g = s.ask("The trip has three legs: 1 hour 45, 50 minutes and 2 hours 35, with two stops of 20 minutes. If we leave at 8:40, when do we arrive?");
        must(&g.text, &["14:30|2:30"])
    }),
];
