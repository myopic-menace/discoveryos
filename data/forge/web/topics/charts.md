---
title: Charts over a week, a month or a year, and what changed
when: chart*, graph*, charts, trend, trends, progress over time, statistics, average, compare, weight, history, report, weekly, monthly, insights
---
Put the sums in functions without drawing, so tests can check them. Averages skip days without an entry. For more than about 30 days, put days together in weeks or months, or the chart is a blur.

### FILE: weights.js
```js
/** [{day, kg}], one a day */
const allWeights = () => load('weights', []).sort((a, b) => a.day.localeCompare(b.day));
function putWeight(day, kg) { save('weights', [...allWeights().filter(w => w.day !== day), { day, kg }]); }
const average = l => l.length ? l.reduce((sum, x) => sum + x, 0) / l.length : null;
const between = (from, to) => allWeights().filter(w => w.day >= from && w.day <= to);
/** One point a week for the last n weeks; a week without an entry is left out. */
function weekPoints(n, now = today()) {
  const out = [];
  for (let i = n - 1; i >= 0; i--) {
    const to = addDays(now, -7 * i), v = average(between(addDays(to, -6), to).map(w => w.kg));
    if (v !== null) out.push({ label: niceDate(to).replace(/^\w+, /, ''), value: v });
  }
  return out;
}
/** This week's average less last week's, or null when one is missing. */
function weekChange(now = today()) {
  const a = average(between(addDays(now, -6), now).map(w => w.kg)), b = average(between(addDays(now, -13), addDays(now, -7)).map(w => w.kg));
  return a === null || b === null ? null : a - b;
}
```
### FILE: weights-screen.js
```js
let weightSpan = 'month';
const logWeight = () => form('Log weight', [{ name: 'day', label: 'Day', type: 'date', required: true }, { name: 'kg', label: 'Weight (kg)', type: 'number', min: 20, max: 400, required: true }], { day: today(), kg: allWeights().at(-1)?.kg }, v => { putWeight(v.day, v.kg); redraw(); });
addScreen({
  id: 'weights', name: 'Weight', icon: 'chart',
  actions: () => iconButton('add', 'Log weight', logWeight),
  draw(el) {
    const all = allWeights();
    if (!all.length) return empty('Nothing logged yet.', button('Log weight', logWeight, 'main'), 'chart');
    const points = weightSpan === 'month' ? between(addDays(today(), -29), today()).map(w => ({ label: niceDate(w.day), value: w.kg })) : weekPoints(weightSpan === 'quarter' ? 13 : 52);
    const c = weekChange();
    el.append(
      stats(stat(all.at(-1).kg.toFixed(1), 'Latest, kg'), stat(c === null ? '–' : (c > 0 ? '+' : c < 0 ? '−' : '') + Math.abs(c).toFixed(1), 'Since last week')),
      chips([['month', 'Month'], ['quarter', '3 months'], ['year', 'Year']], weightSpan, v => { weightSpan = v; redraw(); }),
      card('Weight', chart({ type: 'line', points, goal: load('goal', null) ?? undefined, unit: ' kg', title: 'Weight', empty: 'Nothing in this time.' })),
    );
  },
});
```
### TESTS
```js
test('averages by week', async t => {
  putWeight('2026-03-02', 80); putWeight('2026-03-04', 82); putWeight('2026-03-10', 79);
  t.same(weekChange('2026-03-11'), -2);
  t.same(weekPoints(2, '2026-03-11').map(p => p.value), [81, 79]);
  t.same(weekChange('2025-01-01'), null);
});
test('logging shows it', async t => {
  await t.tap('Log weight');
  await t.fill('Weight (kg)', 70.5);
  await t.tap('Save');
  await t.see('70.5');
});
```
