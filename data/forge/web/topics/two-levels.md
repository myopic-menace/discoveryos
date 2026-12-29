---
title: Things that hold other things, with a page for each
when: detail, details, page for each, open one, inside, project, tasks, trip, recipe, ingredients, steps, workout, sets, exercises, album, folder, sub, contains, belongs
---
Keep the inner things in their owner (`trip.items`), save the whole list after a change, and give the page `under:` the screen it is opened from. Pass the id to `go`, never the thing: the page reads it anew each time it is drawn.

### FILE: trips.js
```js
const allTrips = () => load('trips', []);
const tripBy = tid => allTrips().find(t => t.id === tid);
/** Change one trip: changeTrip(tid, t => { t.name = 'x'; }) */
function changeTrip(tid, change) {
  const l = allTrips(), t = l.find(t => t.id === tid);
  if (t) { change(t); save('trips', l); }
}
function addTrip(name) {
  const t = { id: id(), name, items: [] };
  save('trips', [...allTrips(), t]);
  return t.id;
}
```
### FILE: trips-screen.js
```js
addScreen({
  id: 'trips', name: 'Trips', icon: 'folder',
  actions: () => iconButton('add', 'Add a trip', () => form('Add a trip', [{ name: 'name', label: 'Where to', required: true }], {}, v => { go('trip', addTrip(v.name)); })),
  draw(el) {
    const l = allTrips();
    el.append(l.length ? list(l, t => ({ title: t.name, detail: t.items.filter(i => i.done).length + ' of ' + t.items.length + ' packed', right: icon('next'), onclick: () => go('trip', t.id) })) : empty('No trips yet.', null, 'folder'));
  },
});
addScreen({
  id: 'trip', under: 'trips', name: 'Trip', title: tid => tripBy(tid)?.name || 'Trip',
  actions: tid => iconButton('trash', 'Delete trip', () => sure('Delete this trip?', () => { save('trips', allTrips().filter(t => t.id !== tid)); back(); }, 'Delete')),
  draw(el, tid) {
    const t = tripBy(tid);
    if (!t) return empty('This trip is gone.');
    const box = h('input', { placeholder: 'Something to pack', 'aria-label': 'Something to pack' });
    const add = e => {
      e.preventDefault();
      if (!box.value.trim()) return;
      changeTrip(tid, t => { t.items.push({ id: id(), name: box.value.trim(), done: false }); });
      redraw();
      document.querySelector('#screen input').focus(); // ready for the next one
    };
    el.append(h('form', { class: 'buttons', style: { flexWrap: 'nowrap' }, onsubmit: add }, box, h('button', { type: 'submit', class: 'btn main' }, 'Add')));
    if (t.items.length) el.append(progress(t.items.filter(i => i.done).length, t.items.length));
    el.append(list(t.items, i => ({
      title: checkbox(i.name, i.done, on => { changeTrip(tid, t => { t.items.find(x => x.id === i.id).done = on; }); redraw(); }),
      right: iconButton('close', 'Remove ' + i.name, () => { changeTrip(tid, t => { t.items = t.items.filter(x => x.id !== i.id); }); redraw(); }),
    })));
  },
});
```
### TESTS
```js
test('a trip opens and keeps what is packed', async t => {
  await t.tap('Add a trip');
  await t.fill('Where to', 'Norway');
  await t.tap('Save');
  await t.fill('Something to pack', 'Boots');
  await t.tap('Add');
  await t.fill('Boots', true);
  await t.tap('Back');
  await t.see('1 of 1 packed');
});
```
