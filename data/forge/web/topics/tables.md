---
title: Bring in and hand out spreadsheets (CSV)
when: csv*, spreadsheet*, excel, import, export, bring in, download a list, bank file, table, columns, share as a file
ready: csv.js
---
Ready: `csvOf(rows, [['name in a row','Heading'], ...])` gives the text of a file, and `readCsv(text)` gives a list like `[{Date:'2026-01-02', Weight:'71'}]`. It knows commas, semicolons, tabs and quotes. Values are text: turn numbers with `+value` and check them. Find columns by a part of their heading, since every program names them otherwise. Say how many rows came in and how many didn't, and skip rows that are there already.

### FILE: weights.js
```js
const allWeights = () => load('weights', []);
const weightsFile = () => csvOf(allWeights(), [['day', 'Date'], ['kg', 'Weight']]);
// '2026-03-05', '3/5/2026' or 'Mar 5, 2026' becomes '2026-03-05'; anything else ''.
function readDay(s) {
  if (/^\d{4}-\d\d-\d\d/.test(s)) return s.slice(0, 10);
  const m = s.match(/^(\d\d?)\/(\d\d?)\/(\d{4})$/), d = m ? new Date(+m[3], m[1] - 1, +m[2]) : new Date(s);
  return !s || isNaN(d) ? '' : addDays(d, 0);
}
function bringWeights(text) {
  const rows = readCsv(text), heads = Object.keys(rows[0] || {}), col = w => heads.find(n => n.toLowerCase().includes(w));
  const day = col('date'), kg = col('weight');
  if (!day || !kg) return 'This file needs a column called Date and one called Weight.';
  const l = allWeights(), had = new Set(l.map(x => x.day)); let added = 0, left = 0;
  for (const r of rows) {
    const d = readDay(r[day]), n = parseFloat(r[kg].replace(',', '.'));
    if (!d || !(n > 0) || had.has(d)) { left++; continue; }
    had.add(d); l.push({ id: id(), day: d, kg: n }); added++;
  }
  save('weights', l.sort((a, b) => a.day.localeCompare(b.day)));
  return added + ' added' + (left ? ', ' + left + ' left out' : '');
}
```
### FILE: weights-screen.js
```js
addScreen({
  id: 'weights', name: 'Weight', icon: 'chart',
  draw(el) {
    el.append(buttons(
      button('Bring in a file', async () => { const [f] = await pickFiles('.csv,.txt,text/csv'); if (f) { toast(bringWeights(await f.text())); redraw(); } }, 'main', 'upload'),
      allWeights().length ? button('Save as a file', () => saveAs('weights-' + today() + '.csv', weightsFile()), '', 'download') : null));
    el.append(allWeights().length ? list([...allWeights()].reverse(), x => ({ title: x.kg + ' kg', detail: niceDate(x.day) })) : empty('No weights yet.'));
  },
});
```
### TESTS
```js
test('a file comes in once and goes out again', async t => {
  t.same(bringWeights('"Date";"Weight (kg)"\n2026-03-05;"71,5"\n3/6/2026;72\nsometime;70\n'), '2 added, 1 left out');
  t.same(bringWeights('Date,Weight\n2026-03-05,99'), '0 added, 1 left out');
  redraw();
  await t.see('71.5 kg');
  t.check(weightsFile().startsWith('Date,Weight\r\n2026-03-05,71.5\r\n'), weightsFile());
  t.check(bringWeights('a,b\n1,2').startsWith('This file needs'), 'says what is missing');
});
```
