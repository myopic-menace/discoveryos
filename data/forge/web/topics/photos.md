---
title: Photos the person adds
when: photo*, photos*, camera*, gallery*, picture, pictures, image, before and after, receipt, scan
ready: photo.js
---
Ready: `await addPhoto(info)` asks for a photo, makes it small, keeps it and gives `{id, added, ...info}`, or null when nothing was chosen. `photo(id, 'what it shows')` is a square picture to put anywhere; `bigPhoto(id, 'what it shows', ...under)` shows it whole. Save only the photo's id with a thing (`plant.photo = p.id`), never the picture itself: `save()` has room for text only. When a thing is deleted, also `forgetFile(thing.photo)`.

### FILE: garden-screen.js
```js
const addGardenPhoto = async () => { if (await addPhoto({ day: today(), note: '' })) redraw(); };
const gardenPhotos = async () => (await keptFiles()).filter(f => f.type.startsWith('image/'));
function openGardenPhoto(p) {
  const d = bigPhoto(p.id, 'Garden, ' + niceDate(p.day), h('p', { class: 'soft' }, niceDate(p.day)),
    button('Delete', () => sure('Delete this photo?', async () => { await forgetFile(p.id); d.close(); redraw(); }, 'Delete'), 'danger'));
}
addScreen({
  id: 'garden', name: 'Garden', icon: 'photo',
  actions: () => iconButton('add', 'Add a photo', addGardenPhoto),
  async draw() {
    const l = await gardenPhotos();
    if (!l.length) return empty('No photos yet.', button('Add a photo', addGardenPhoto, 'main'), 'photo');
    return grid(l.map(p => h('button', { type: 'button', style: { border: 0, padding: 0, background: 'none' }, 'aria-label': 'Photo of ' + niceDate(p.day), onclick: () => openGardenPhoto(p) }, photo(p.id, 'Garden'), h('span', { class: 'soft' }, niceDate(p.day)))));
  },
});
```
### TESTS
```js
test('a photo is kept small and can be deleted', async t => {
  const c = h('canvas', { width: 3000, height: 1000 }); c.getContext('2d').fillRect(0, 0, 9, 9);
  const small = await smallPhoto(await new Promise(yes => c.toBlob(yes)));
  t.same((await createImageBitmap(small)).width, 1600);
  await keepFile(new File([small], 'a.jpg', { type: 'image/jpeg' }), { day: today() }); redraw();
  await t.wait(200);
  await t.tap('Photo of Today');
  await t.tap('Delete');
  await t.tap('Delete');
  await t.wait(200);
  await t.see('No photos yet.');
});
```
