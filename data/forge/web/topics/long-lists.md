---
title: Lists of hundreds or thousands of things that stay fast
when: thousands*, scrolls*, hundreds, long list, huge, big list, slow, dictionary, words, contacts, log, database, all songs
ready: longlist.js
---
Use this for more than about 300 rows; below that use `list`. `longList(items, draw, {height: 64})` is ready: `draw` gives the same as in `list`, and every row has the same height. For long texts keep the detail to one line. Read and sort the saved list once per drawing, not once per row: `load` reads everything each time. Saved things come back in the order they were saved, so sort them.

### FILE: words-screen.js
```js
let wordSearch = '';
const allWords = () => load('words', []);
const byName = new Intl.Collator(); // sorts thousands quickly, é next to e
addScreen({
  id: 'words', name: 'Words', icon: 'book',
  draw(el) {
    const all = allWords().sort((a, b) => byName.compare(a.word, b.word)), rows = h('div'), count = h('p', { class: 'soft' });
    const drawRows = () => {
      const w = wordSearch.toLowerCase(), l = w ? all.filter(x => x.word.toLowerCase().startsWith(w)) : all;
      count.textContent = l.length.toLocaleString() + (l.length === 1 ? ' word' : ' words');
      rows.replaceChildren(longList(l, x => ({ title: x.word, detail: x.means, onclick: () => go('word', x.word) })));
    };
    el.append(h('input', { type: 'search', placeholder: 'Find a word', 'aria-label': 'Find a word', value: wordSearch, oninput: e => { wordSearch = e.target.value; drawRows(); } }), count, rows);
    drawRows();
  },
});
addScreen({ id: 'word', under: 'words', name: 'Word', title: w => w, draw(el, w) { const x = allWords().find(x => x.word === w); el.append(card(null, h('p', null, x ? x.means : 'This word is gone.'))); } });
```
### TESTS
```js
test('five thousand words, few rows', async t => {
  save('words', Array.from({ length: 5000 }, (_, i) => ({ word: 'word' + (4999 - i), means: 'number ' + (4999 - i) }))); redraw();
  await t.wait(100);
  t.check(document.querySelectorAll('.item').length < 60, 'only what is in sight is drawn');
  t.check(document.querySelector('.item').textContent.includes('word0'), 'sorted');
  await t.fill('Find a word', 'word4999');
  await t.see('1 word');
  await t.wait(100);
  await t.tap('word4999');
  await t.see('number 4999');
});
```
