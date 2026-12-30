---
title: A game that moves (canvas, keys, touch, a loop)
when: game*, arcade*, canvas*, player, jump, shoot, snake, ball, paddle, level, enemy, score, high score, animation, moving, steer, dodge
---
Three parts: the world (plain numbers and `step(world, seconds)`, no drawing), the picture (`paint`), and the loop. Everything moves by the time passed, so it runs alike on every screen. Work in made-up units (here 100 wide, 150 high) and scale once. The loop stops when the page is left and pauses when the window is hidden. Test `step` without a picture.

### FILE: dodge.js
```js
const newWorld = () => ({ x: 50, rocks: [], next: 0, time: 0, over: false });
// steer: -1 left, 0, 1 right. rand can be handed in, for tests.
function step(w, dt, steer, rand = Math.random) {
  if (w.over) return w;
  w.time += dt;
  w.x = Math.max(4, Math.min(96, w.x + steer * 70 * dt));
  w.next -= dt;
  if (w.next <= 0) { w.rocks.push({ x: 5 + rand() * 90, y: -5, r: 3 + rand() * 3 }); w.next = Math.max(.25, .9 - w.time / 80); }
  for (const r of w.rocks) r.y += (45 + w.time) * dt;
  w.rocks = w.rocks.filter(r => r.y < 160);
  w.over = w.rocks.some(r => Math.hypot(r.x - w.x, r.y - 138) < r.r + 4);
  return w;
}
```
### FILE: dodge-screen.js
```js
addScreen({
  id: 'dodge', name: 'Play', title: 'Dodge', icon: 'play',
  draw(el) {
    const cv = h('canvas', { 'aria-label': 'The game', style: { width: '100%', maxWidth: '46vh', aspectRatio: '2/3', display: 'block', margin: '0 auto', borderRadius: '20px', background: 'var(--card)', touchAction: 'none' } });
    const score = h('p', { style: { textAlign: 'center' }, role: 'status' }), under = h('div', { class: 'buttons', style: { justifyContent: 'center' } });
    let w = null, frame = 0, last = 0; const held = new Set(); let finger = null;
    const color = n => getComputedStyle(cv).getPropertyValue(n);
    const paint = () => {
      const k = Math.min(3, devicePixelRatio || 1), W = Math.round(cv.clientWidth * k); if (cv.width !== W) { cv.width = W; cv.height = W * 1.5; }
      const c = cv.getContext('2d'); c.setTransform(W / 100, 0, 0, W / 100, 0, 0); c.clearRect(0, 0, 100, 150);
      const dot = (x, y, r, f) => { c.fillStyle = f; c.beginPath(); c.arc(x, y, r, 0, 7); c.fill(); };
      if (w) for (const r of w.rocks) dot(r.x, r.y, r.r, color('--soft'));
      dot(w ? w.x : 50, 138, 4, color('--mark'));
    };
    const steer = () => (finger !== null ? (Math.abs(finger - w.x) < 1.500 ? 0 : Math.sign(finger - w.x)) : (held.has('ArrowRight') ? 1 : 0) - (held.has('ArrowLeft') ? 1 : 0));
    const tick = t => {
      step(w, Math.min(.05, (t - last) / 1000), steer()); last = t; paint();
      score.textContent = Math.floor(w.time) + ' seconds, best ' + load('best', 0);
      if (w.over) { save('best', Math.max(load('best', 0), Math.floor(w.time))); frame = 0; return ask('Play again'); }
      frame = requestAnimationFrame(tick);
    };
    const run = () => { if (!frame && w && !w.over) { under.replaceChildren(); last = performance.now(); frame = requestAnimationFrame(tick); } };
    const stop = () => { cancelAnimationFrame(frame); frame = 0; held.clear(); finger = null; };
    const ask = (text, f) => under.replaceChildren(button(text, f || (() => { w = newWorld(); run(); }), 'main', 'play'));
    const key = e => { if (!e.key.startsWith('Arrow')) return; if (frame) e.preventDefault(); e.type === 'keydown' ? held.add(e.key) : held.delete(e.key); };
    const hide = () => { if (document.hidden && frame) { stop(); ask('Go on', run); } };
    const to = e => { const b = cv.getBoundingClientRect(); finger = (e.clientX - b.left) / b.width * 100; };
    cv.onpointerdown = e => { cv.setPointerCapture(e.pointerId); to(e); }; cv.onpointermove = e => { if (finger !== null) to(e); }; cv.onpointerup = cv.onpointercancel = () => { finger = null; };
    addEventListener('keydown', key); addEventListener('keyup', key); document.addEventListener('visibilitychange', hide);
    leaving(() => { stop(); removeEventListener('keydown', key); removeEventListener('keyup', key); document.removeEventListener('visibilitychange', hide); });
    el.append(cv, score, under); score.textContent = 'Arrow keys or your finger. Best ' + load('best', 0); ask('Start'); requestAnimationFrame(paint);
  },
});
```
### TESTS
```js
test('rocks fall and end it', t => {
  const w = newWorld(); for (let i = 0; i < 400 && !w.over; i++) step(w, .02, 0, () => .5);
  t.check(w.over, 'a rock straight above hits'); const at = w.time; step(w, 1, 0); t.same(w.time, at);
  const s = newWorld(); step(s, .05, 1); t.check(s.x > 50, 'steers right');
});
test('it starts and counts', async t => { await t.tap('Start'); await t.wait(1300); await t.see('1 seconds'); });
```
