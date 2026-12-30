---
title: Learning cards and a quiz that repeats what was hard
when: quiz*, flashcards*, vocabulary*, learn, study, cards, language, memorize, questions, answers, practice, score, spaced
---
Each card has a box from 0 to 5 and the day it is due. Known: next box, due later. Not known: back to box 0, and again in this round. Keep the round in a variable, not in what is saved. Number keys and the space bar make it quick; take the listener away with `leaving`.

### FILE: cards.js
```js
const allCards = () => load('cards', []);
const WAITS = [0, 1, 3, 7, 16, 35];
const putCard = c => save('cards', [...allCards().filter(x => x.id !== c.id), { box: 0, due: today(), ...c, id: c.id || id() }]);
const dueCards = () => allCards().filter(c => c.due <= today());
function answerCard(i, known) { const c = allCards().find(x => x.id === i), box = known ? Math.min(5, c.box + 1) : 0; putCard({ ...c, box, due: addDays(today(), known ? WAITS[box] : 0) }); }
const shuffled = l => { l = [...l]; for (let i = l.length - 1; i > 0; i--) { const j = Math.floor(Math.random() * (i + 1)); [l[i], l[j]] = [l[j], l[i]]; } return l; };
```
### FILE: cards-screen.js
```js
let round = null; // { left: [ids], open, all }
function editCard(c) {
  form(c ? 'Change card' : 'New card', [{ name: 'ask', label: 'Question', required: true }, { name: 'answer', label: 'Answer', required: true }], c || {}, v => { putCard(v); redraw(); },
    c && { remove() { save('cards', allCards().filter(x => x.id !== c.id)); redraw(); toast('Deleted', () => { putCard(c); redraw(); }); } });
}
addScreen({
  id: 'cards', name: 'Cards', icon: 'book',
  actions: () => iconButton('add', 'New card', () => editCard()),
  draw(el) {
    const l = allCards(), n = dueCards().length;
    if (!l.length) return void el.append(empty('No cards yet.', button('New card', () => editCard(), 'main'), 'book'));
    el.append(card(n ? n + (n === 1 ? ' card' : ' cards') + ' to learn today' : 'All done for today', button(n ? 'Start' : 'Practice anyway', () => { const ids = shuffled((n ? dueCards() : l).map(c => c.id)); round = { left: ids, open: false, all: ids.length }; go('learn'); }, 'main', 'play')),
      list(l, c => ({ title: c.ask, detail: c.answer, right: c.due <= today() ? 'Today' : niceDate(c.due), onclick: () => editCard(c) })));
  },
});
addScreen({
  id: 'learn', under: 'cards', name: 'Learn', title: 'Learn',
  draw(el) {
    const c = round && allCards().find(x => x.id === round.left[0]);
    if (!c) return void el.append(empty('That was all of them.', button('Back to the cards', back, 'main'), 'check'));
    const show = () => { round.open = true; redraw(); };
    const say = known => { answerCard(c.id, known); const i = round.left.shift(); if (!known) round.left.push(i); round.open = false; redraw(); };
    const key = e => { if (document.querySelector('dialog[open]')) return; if (e.key === ' ' && !round.open) { e.preventDefault(); show(); } else if (round.open && e.key === '1') say(false); else if (round.open && e.key === '2') say(true); };
    addEventListener('keydown', key); leaving(() => removeEventListener('keydown', key));
    el.append(progress(round.all - round.left.length, round.all), card(null, h('p', { style: { fontSize: '1.8rem', textAlign: 'center', padding: '2rem 0' } }, c.ask), round.open ? h('p', { style: { fontSize: '1.4rem', textAlign: 'center' }, role: 'status' }, c.answer) : null),
      round.open ? buttons(button('Not yet', () => say(false)), button('I knew it', () => say(true), 'main')) : buttons(button('Show the answer', show, 'main')));
  },
});
```
### TESTS
```js
test('a known card comes back later, an unknown one again', async t => {
  putCard({ ask: 'Hund', answer: 'dog' }); redraw();
  await t.see('1 card to learn today'); await t.tap('Start'); await t.gone('dog');
  await t.tap('Show the answer'); await t.see('dog'); await t.tap('Not yet');
  await t.see('Hund'); await t.tap('Show the answer'); await t.tap('I knew it');
  await t.see('That was all of them.'); t.same(allCards()[0].due, addDays(today(), 1));
  await t.tap('Back to the cards'); await t.see('All done for today');
});
```
