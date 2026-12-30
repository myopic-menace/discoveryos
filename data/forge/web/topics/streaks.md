---
title: Days, streaks and a month calendar
when: streak*, habit*, day, days, daily, habits, calendar, month, diary, mood, journal, every day, in a row, date, week, period, cycle
ready: month.js
---
A day is text like '2026-12-29' and the key of what was done: `{'2026-12-29': 3}`. Never use `toISOString()` for a day: in the evening it gives tomorrow. `monthView(month, about, onday, onmonth)` is ready: `about(day)` gives `{mark:true}` (tinted), `{strong:true}` (filled), `text` (a word under the number) or `off:true`; `thisMonth()` is the first month to show.

### FILE: walks.js
```js
/** {'2026-12-29': minutes} */
const allWalks = () => load('walks', {});
function setWalk(day, minutes) {
  const w = allWalks();
  if (minutes > 0) w[day] = minutes; else delete w[day];
  save('walks', w);
}
/** Days in a row up to today. Today not done yet doesn't break it. */
function streak(done, now = today()) {
  let n = 0, d = done(now) ? now : addDays(now, -1);
  while (done(d)) { n++; d = addDays(d, -1); }
  return n;
}
/** The longest run there ever was. */
function longestStreak(days) {
  let best = 0, n = 0, before = null;
  for (const d of [...days].sort()) { n = before && daysBetween(before, d) === 1 ? n + 1 : 1; best = Math.max(best, n); before = d; }
  return best;
}
```
### FILE: walks-screen.js
```js
let walkMonth = null;
function askWalk(day) {
  form(niceDate(day), [{ name: 'minutes', label: 'Minutes walked', type: 'number', min: 0 }], { minutes: allWalks()[day] ?? '' }, v => { setWalk(day, v.minutes); redraw(); });
}
addScreen({
  id: 'walks', name: 'Walks', icon: 'walk',
  draw(el) {
    const w = allWalks(), week = lastDays(7);
    el.append(
      button(w[today()] ? 'Today: ' + w[today()] + ' minutes' : 'Log today', () => askWalk(today()), w[today()] ? '' : 'main'),
      stats(stat(streak(d => w[d]), 'Days in a row'), stat(longestStreak(Object.keys(w)), 'Longest'), stat(week.filter(d => w[d]).length + ' of 7', 'This week')),
      card(null, monthView(walkMonth || thisMonth(), d => ({ mark: w[d] > 0, strong: w[d] >= 30, off: d > today() }), askWalk, m => { walkMonth = m; redraw(); })),
      card('Last two weeks', chart({ type: 'bar', unit: ' min', points: lastDays(14).map(d => ({ label: String(+d.slice(8)), value: w[d] || 0 })) })),
    );
  },
});
```
### TESTS
```js
test('streaks count right', async t => {
  t.same(streak(d => ['2026-02-27', '2026-02-28', '2026-03-01'].includes(d), '2026-03-02'), 3, 'today is still open');
  t.same(streak(d => d === '2026-03-01', '2026-03-03'), 0);
  t.same(longestStreak(['2026-01-31', '2026-02-01', '2026-02-05']), 2);
});
test('a day can be logged', async t => {
  await t.tap('Log today');
  await t.fill('Minutes walked', 35);
  await t.tap('Save');
  await t.see('Today: 35 minutes');
  t.same(allWalks()[today()], 35);
});
```
