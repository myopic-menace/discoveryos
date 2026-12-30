---
title: Days, streaks and a month calendar
when: streak*, habit*, day, days, daily, habits, calendar, month, diary, mood, journal, every day, in a row, date, week, period, cycle
ready: month.js
---
A day is text like '2026-12-29' and the key of what was done: `{'2026-12-29': true}`. Never use `toISOString()` for a day: in the evening it gives tomorrow. `monthView(month, about, onday, onmonth)` is ready: `about(day)` gives `{mark:true}` (tinted), `{strong:true}` (filled), `text` (a word under the number) or `off:true`; `thisMonth()` is the first month to show. A press that changes something ends with `redraw()`, or the page keeps showing the old state.

### FILE: reading.js
```js
/** {'2026-12-29': true} for each day of reading */
const allRead = () => load('read', {});
function toggleRead(day) {
  const r = allRead();
  if (r[day]) delete r[day]; else r[day] = true;
  save('read', r);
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
### FILE: reading-screen.js
```js
let readMonth = null;
addScreen({
  id: 'reading', name: 'Reading', icon: 'book',
  draw(el) {
    const r = allRead(), week = lastDays(7), press = day => { toggleRead(day); redraw(); };
    el.append(
      button(r[today()] ? 'I read today' : 'Mark today', () => press(today()), r[today()] ? '' : 'main'),
      stats(stat(streak(d => r[d]), 'Days in a row'), stat(longestStreak(Object.keys(r)), 'Longest'), stat(week.filter(d => r[d]).length + ' of 7', 'This week')),
      card(null, monthView(readMonth || thisMonth(), d => ({ strong: r[d], off: d > today() }), press, m => { readMonth = m; redraw(); })),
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
test('today is marked and taken back', async t => {
  await t.tap('Mark today');
  t.same(allRead(), { [today()]: true });
  await t.tap('I read today');
  await t.see('Mark today');
  t.same(allRead(), {});
});
```
For amounts (minutes, a mood) keep the number instead of `true`, and let the press open a form: `form(niceDate(day), [{ name: 'minutes', label: 'Minutes', type: 'number', min: 0 }], { minutes: r[day] ?? '' }, v => { setMinutes(day, v.minutes); redraw(); })`. Then `chart({ type: 'bar', unit: ' min', points: lastDays(14).map(d => ({ label: String(+d.slice(8)), value: r[d] || 0 })) })` in a card shows two weeks; a yes or no needs no chart.
