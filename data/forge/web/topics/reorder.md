---
title: Drag things into another order
when: drag*, reorder*, drop, move up, arrange, own order, priority, rank, playlist order, queue
ready: drag.js
---
`dragList(items, draw, onmove)` is ready. It looks like `list(...)`, with a handle on each row that works by finger, mouse and arrow keys. `onmove` gets all the items in their new order. The order in the saved list is the order; no numbers are needed. Only drag a whole list, never one that is filtered or sorted, or the hidden things are lost.

### FILE: chores-screen.js
```js
const allChores = () => load('chores', []);
const addChore = () => form('Add a chore', [{ name: 'name', label: 'Chore', required: true }], {}, v => { save('chores', [...allChores(), { ...v, id: id() }]); redraw(); });
addScreen({
  id: 'chores', name: 'Chores', icon: 'list',
  actions: () => iconButton('add', 'Add a chore', addChore),
  draw(el) {
    const l = allChores();
    if (!l.length) return empty('No chores yet.', button('Add a chore', addChore, 'main'));
    el.append(h('p', { class: 'soft' }, 'The most important goes on top.'),
      dragList(l, c => ({ title: c.name, right: iconButton('check', 'Done: ' + c.name, () => { save('chores', allChores().filter(x => x.id !== c.id)); redraw(); toast('Done', () => { save('chores', l); redraw(); }); }) }),
        order => save('chores', order)));
  },
});
```
### TESTS
```js
test('a chore moves up with the keyboard', async t => {
  save('chores', [{ id: 'a', name: 'Dishes' }, { id: 'b', name: 'Laundry' }]); redraw();
  const grip = t.find('[aria-label="Move Laundry"]');
  grip.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowUp', bubbles: true }));
  t.same(allChores().map(c => c.name), ['Laundry', 'Dishes']);
});
```
