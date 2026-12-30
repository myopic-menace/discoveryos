---
title: Making a page look special (big number, ring, tiles, tabs, parts that fold)
when: ring*, look, design, pretty, beautiful, circle, big number, hero, tiles, dashboard, fold, collapse, tabs, sections, expand, gradient, style
---
The ready look does most of it. Add at most one special thing to a page: a ring or one big number at the top, the rest as cards and lists. Colors only by name: `--accent` lavender for what can be pressed, `--mark` mint for data, `--soft` for quiet words, `--line` for borders. No shadows, no emoji, no second bright button on a page. At least 44 px for anything to press.

### FILE: style.css
```css
.hero { display: grid; place-items: center; padding: 20px 0 8px; position: relative; }
.hero svg { width: min(230px, 62vw); transform: rotate(-90deg); }
.hero circle { fill: none; stroke: var(--line); stroke-width: 9; stroke-linecap: round; }
.hero circle + circle { stroke: var(--mark); transition: stroke-dashoffset .6s; }
.hero .in { position: absolute; text-align: center; }
.hero b { display: block; font-size: 3.2rem; font-weight: 300; line-height: 1.1; font-variant-numeric: tabular-nums; }
.tile { display: grid; gap: 4px; padding: 18px; border-radius: 24px; border: 1px solid var(--line); background: var(--card); color: inherit; font: inherit; text-align: left; cursor: pointer; }
.tile .icon { color: var(--mark); }
details.fold { border-top: 1px solid var(--line); }
details.fold summary { min-height: 52px; display: flex; align-items: center; justify-content: space-between; cursor: pointer; list-style: none; }
details.fold summary::after { content: ""; width: 9px; height: 9px; border: solid var(--soft); border-width: 0 2px 2px 0; transform: rotate(45deg); transition: transform .2s; }
details.fold[open] summary::after { transform: rotate(-135deg); }
@media (prefers-reduced-motion: reduce) { * { transition: none !important; } }
```
### FILE: steps-screen.js
```js
const ring = (now, goal, words) => h('div', { class: 'hero' },
  h('div', { html: `<svg viewBox="0 0 120 120" aria-hidden="true"><circle cx="60" cy="60" r="52"/><circle cx="60" cy="60" r="52" pathLength="100" stroke-dasharray="100" stroke-dashoffset="${100 - Math.min(100, goal ? 100 * now / goal : 0)}"/></svg>` }).firstChild,
  h('div', { class: 'in' }, h('b', null, now.toLocaleString()), h('span', { class: 'soft' }, words)));
const tile = (pic, title, detail, onclick) => h('button', { type: 'button', class: 'tile', onclick }, icon(pic), h('span', null, title), h('span', { class: 'soft' }, detail));
const fold = (title, ...kids) => h('details', { class: 'fold' }, h('summary', null, title), ...kids);
let stepsTab = 'day';
addScreen({
  id: 'steps', name: 'Steps', icon: 'walk',
  draw(el) {
    const s = load('steps', {}), now = s[today()] || 0, add = n => { save('steps', { ...s, [today()]: now + n }); redraw(); };
    el.append(chips([['day', 'Today'], ['week', 'Week']], stepsTab, v => { stepsTab = v; redraw(); }));
    if (stepsTab === 'week') return void el.append(card('This week', chart({ type: 'bar', points: lastDays(7).map(d => ({ label: d.slice(8), value: s[d] || 0 })), goal: 8000 })));
    el.append(ring(now, 8000, 'of 8,000 steps'), grid(tile('walk', 'Short walk', '1,000 steps', () => add(1000)), tile('sun', 'Long walk', '5,000 steps', () => add(5000))),
      card(null, fold('How it counts', h('p', { class: 'soft' }, 'Each walk adds to today. A new day starts at midnight.'))));
  },
});
```
### TESTS
```js
test('tiles add up in the ring', async t => {
  await t.tap('Long walk'); await t.tap('Short walk'); await t.see('6,000');
  await t.gone('A new day starts'); await t.tap('How it counts'); await t.see('A new day starts');
  await t.tap('Week'); await t.see('This week');
});
```
