---
title: Music and sound files that play on while other screens are open
when: music*, songs*, podcast*, song, audio, player, play, playlist, audiobook, sound, listen, mp3, album
---
Make one `new Audio()` outside every screen. A screen's own `<audio>` stops when the screen is drawn again. Listen to its events and change only the small parts that show the time.

### FILE: player.js
```js
const player = new Audio();
let queue = [], playing = -1;
const nowPlaying = () => queue[playing] || null;
async function playSong(songs, i) {
  if (!songs[i]) return;
  queue = songs; playing = i;
  player.src = await fileUrl(songs[i].id);
  if ('mediaSession' in navigator) {
    navigator.mediaSession.metadata = new MediaMetadata({ title: songTitle(songs[i]) });
    navigator.mediaSession.setActionHandler('nexttrack', nextSong);
    navigator.mediaSession.setActionHandler('previoustrack', songBefore);
  }
  redraw();
  try { await player.play(); } catch (e) { if (e.name !== 'AbortError') toast('This file could not be played.'); }
}
const nextSong = () => playSong(queue, playing + 1);
const songBefore = () => player.currentTime > 3 ? (player.currentTime = 0) : playSong(queue, Math.max(0, playing - 1));
const songTitle = s => s.title || s.name.replace(/\.[^.]+$/, '');
player.addEventListener('ended', nextSong);
async function addSongs(files) { for (const f of files) await keepFile(f); redraw(); }
```
### FILE: songs-screen.js
```js
const chooseSongs = async () => addSongs(await pickFiles('audio/*', true));
function playerCard() {
  const s = nowPlaying();
  if (!s) return null;
  const time = h('span', { class: 'soft' }), play = h('button', { type: 'button', class: 'round', onclick: () => player.paused ? player.play() : player.pause() });
  const seek = h('input', { type: 'range', min: 0, max: 1000, value: 0, 'aria-label': 'Place in the song', oninput: () => { if (player.duration) player.currentTime = player.duration * seek.value / 1000; } });
  const show = () => {
    time.textContent = mmss(player.currentTime) + ' / ' + mmss(player.duration);
    if (document.activeElement !== seek) seek.value = 1000 * player.currentTime / (player.duration || 1);
    play.replaceChildren(icon(player.paused ? 'play' : 'pause'));
    play.setAttribute('aria-label', player.paused ? 'Play' : 'Pause');
  };
  const on = ['timeupdate', 'play', 'pause', 'loadedmetadata'];
  on.forEach(n => player.addEventListener(n, show));
  leaving(() => on.forEach(n => player.removeEventListener(n, show)));
  show();
  return card('Playing', h('div', null, songTitle(s)), seek, h('div', { class: 'buttons', style: { alignItems: 'center' } }, iconButton('rewind', 'Song before', songBefore), play, iconButton('forward', 'Next song', nextSong), time));
}
addScreen({
  id: 'songs', name: 'Songs', icon: 'music',
  actions: () => iconButton('add', 'Add songs', chooseSongs),
  async draw(el) {
    const songs = (await keptFiles()).filter(f => f.type.startsWith('audio/'));
    if (!songs.length) return empty('No songs yet.', button('Add songs', chooseSongs, 'main'), 'music');
    return [playerCard(), list(songs, (s, i) => ({ title: songTitle(s), onclick: () => playSong(songs, i),
      right: iconButton('trash', 'Remove ' + songTitle(s), async () => { await forgetFile(s.id); redraw(); }) }))];
  },
});
```
### TESTS
```js
test('songs are kept and one can be chosen', async t => {
  await addSongs([new File(['x'], 'Moon River.mp3', { type: 'audio/mpeg' })]);
  await t.see('Moon River');
  await t.tap('Moon River', 0);
  await t.see('Playing');
  t.same(songTitle(nowPlaying()), 'Moon River');
});
```
