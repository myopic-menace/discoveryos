---
title: Money, sums and a month's budget
when: money*, budget*, spending*, expenses*, price, cost, total, sum, bills, dollars, savings, split, tip, tax, currency, month
---
Keep money as whole cents, so sums are exact: `toCents` when it comes in, `money(cents)` when it is shown. Never add or save prices like 0.1 + 0.2. Keep the day as text ('2026-12-29'); its month is `day.slice(0, 7)`. Splitting: give the leftover cents to the first ones, so the parts add up to the whole.

### FILE: spending.js
```js
const money = c => (c / 100).toLocaleString(undefined, { style: 'currency', currency: 'USD' });
const toCents = n => Math.round(n * 100);
const allSpent = () => load('spent', []);
const putSpent = x => save('spent', [...allSpent().filter(o => o.id !== x.id), { ...x, id: x.id || id() }]);
const dropSpent = i => save('spent', allSpent().filter(x => x.id !== i));
const spentIn = month => allSpent().filter(x => x.day.slice(0, 7) === month).sort((a, b) => b.day.localeCompare(a.day));
const sumOf = l => l.reduce((s, x) => s + x.cents, 0);
const splitCents = (cents, n) => Array.from({ length: n }, (_, i) => Math.floor(cents / n) + (i < cents % n ? 1 : 0));
// [['Food', 4200], ['Fuel', 3000]], the most first
const byKind = l => Object.entries(l.reduce((o, x) => { o[x.kind] = (o[x.kind] || 0) + x.cents; return o; }, {})).sort((a, b) => b[1] - a[1]);
```
### FILE: spending-screen.js
```js
let monthShown = today().slice(0, 7);
function moveMonth(by) { const [y, m] = monthShown.split('-').map(Number), d = new Date(y, m - 1 + by, 1); monthShown = d.getFullYear() + '-' + String(d.getMonth() + 1).padStart(2, '0'); redraw(); }
function editSpent(x) {
  form(x ? 'Change it' : 'Add spending', [
    { name: 'what', label: 'What', required: true },
    { name: 'price', label: 'Price', type: 'number', min: 0.01, step: 0.01, required: true },
    { name: 'kind', label: 'Kind', type: 'select', options: ['Food', 'Fuel', 'Home', 'Fun', 'Other'] },
    { name: 'day', label: 'Day', type: 'date', required: true },
  ], x ? { ...x, price: x.cents / 100 } : { day: today() }, ({ price, ...v }) => { putSpent({ ...v, cents: toCents(price) }); redraw(); },
  x && { remove() { dropSpent(x.id); redraw(); toast('Deleted', () => { putSpent(x); redraw(); }); } });
}
addScreen({
  id: 'spending', name: 'Spending', icon: 'money',
  actions: () => iconButton('add', 'Add spending', () => editSpent()),
  draw(el) {
    const l = spentIn(monthShown), total = sumOf(l), most = load('limit', 0);
    el.append(h('div', { class: 'buttons' }, iconButton('back', 'Month before', () => moveMonth(-1)), h('b', null, new Date(monthShown + '-15T12:00').toLocaleDateString(undefined, { month: 'long', year: 'numeric' })), iconButton('next', 'Month after', () => moveMonth(1))));
    el.append(card('Spent', h('p', { style: { fontSize: '2.2rem' } }, money(total)), most ? [progress(total, most), h('p', { class: 'soft' }, total > most ? money(total - most) + ' over your limit' : money(most - total) + ' left')] : null,
      button(most ? 'Change the limit' : 'Set a monthly limit', () => form('Monthly limit', [{ name: 'price', label: 'Limit', type: 'number', min: 0 }], { price: most ? most / 100 : '' }, v => { save('limit', toCents(v.price || 0)); redraw(); }), 'quiet')));
    if (!l.length) return void el.append(empty('Nothing spent this month.', button('Add spending', () => editSpent(), 'main'), 'money'));
    el.append(card('By kind', byKind(l).map(([k, c]) => h('div', null, k + ', ' + money(c), progress(c, total)))), list(l, x => ({ title: x.what, detail: niceDate(x.day) + ', ' + x.kind, right: money(x.cents), onclick: () => editSpent(x) })));
  },
});
```
### TESTS
```js
test('prices add up exactly', async t => {
  save('limit', 5000);
  for (const [what, cents] of [['Bread', 10], ['Milk', 20]]) putSpent({ what, cents, kind: 'Food', day: today() });
  putSpent({ what: 'Old', cents: 999, kind: 'Fun', day: addDays(today(), -40) });
  redraw();
  await t.see('$0.30'); await t.see('$49.70 left'); await t.gone('Old');
  t.same(splitCents(1000, 3), [334, 333, 333]);
});
test('added by hand and changed', async t => {
  await t.tap('Add spending'); await t.fill('What', 'Gas'); await t.fill('Price', '19.99'); await t.fill('Kind', 'Fuel'); await t.tap('Save');
  await t.see('Fuel, $19.99');
  await t.tap('Gas'); await t.fill('Price', '20'); await t.tap('Save');
  await t.see('$20.00'); t.same(allSpent().length, 1);
});
```
