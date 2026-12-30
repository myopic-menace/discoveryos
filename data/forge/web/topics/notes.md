---
title: Writing that saves itself (notes, a journal)
when: notes, note, journal, diary, write, writing, text, editor, autosave, saves itself, draft, letter, story, document
---
Never call `redraw()` while the person types: the box would lose its place. Save a moment after each change and once more when the page is left or the window is hidden. A new note is only kept once something is written in it. The box grows with its text.

### FILE: notes.js
```js
const allNotes = () => load('notes', []).sort((a, b) => b.changed - a.changed);
const noteOf = i => allNotes().find(n => n.id === i);
function writeNote(i, text) {
  const l = load('notes', []).filter(n => n.id !== i);
  if (text.trim()) l.push({ id: i, text, changed: Date.now() });
  save('notes', l);
}
const noteTitle = n => n.text.trim().split('\n')[0].slice(0, 80);
```
### FILE: notes-screen.js
```js
addScreen({
  id: 'notes', name: 'Notes', icon: 'edit',
  actions: () => iconButton('add', 'New note', () => go('note', id())),
  draw(el) {
    const l = allNotes();
    el.append(l.length ? list(l, n => ({ title: noteTitle(n), detail: niceDate(n.changed) + ', ' + niceTime(n.changed), onclick: () => go('note', n.id) })) : empty('No notes yet.', button('Write one', () => go('note', id()), 'main'), 'edit'));
  },
});
addScreen({
  id: 'note', under: 'notes', name: 'Note', title: 'Note',
  actions: i => iconButton('trash', 'Delete this note', () => { const n = noteOf(i); noteSaver = null; if (n) writeNote(i, ''); back(); if (n) toast('Deleted', () => { writeNote(i, n.text); redraw(); }); }),
  draw(el, i) {
    let later;
    const said = h('p', { class: 'soft', role: 'status' });
    const box = h('textarea', { 'aria-label': 'Your note', placeholder: 'Write here', value: noteOf(i)?.text || '', style: { minHeight: '50vh', overflow: 'hidden', resize: 'none' } });
    const grow = () => { box.style.height = 'auto'; box.style.height = box.scrollHeight + 'px'; };
    const keep = () => { clearTimeout(later); if (noteSaver === keep && box.value !== (noteOf(i)?.text || '')) { writeNote(i, box.value); said.textContent = 'Saved'; } };
    noteSaver = keep;
    box.oninput = () => { grow(); said.textContent = ''; clearTimeout(later); later = setTimeout(keep, 500); };
    leaving(keep);
    el.append(box, said);
    grow(); if (!box.value) box.focus();
  },
});
let noteSaver = null;
document.addEventListener('visibilitychange', () => { if (document.hidden && noteSaver) noteSaver(); });
```
### TESTS
```js
test('writing is kept without a button', async t => {
  await t.tap('New note'); await t.fill('Your note', 'Milk\nand bread'); await t.see('Saved');
  t.same(allNotes()[0].text, 'Milk\nand bread');
  await t.fill('Your note', 'Eggs'); await t.tap('Back');
  await t.see('Eggs'); t.same(allNotes().length, 1);
  await t.tap('Eggs'); await t.tap('Delete this note'); await t.see('No notes yet.');
  await t.tap('Undo'); await t.see('Eggs');
});
test('an empty note is not kept', async t => { await t.tap('New note'); await t.tap('Back'); t.same(allNotes().length, 0); });
```
