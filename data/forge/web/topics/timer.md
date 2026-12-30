---
title: Timers and stopwatches that stay right
when: timer*, countdown*, stopwatch*, pomodoro, interval, rest, seconds, minutes, alarm, focus, cooking, meditation, workout timer
---
Keep the moment it ends, not a count of ticks: ticks slow down when the window is hidden. The tick only draws. Save the end, so the timer goes on after the app was closed. Change the one text on each tick, never `redraw()`.

### FILE: timer.js
```js
/** {end: ms} while running, {left: ms} while paused, null when off */
const theTimer = () => load('timer', null);
function startTimer(ms, now = Date.now()) { save('timer', { end: now + ms, of: ms }); bellWasRung = false; }
function timerLeft(now = Date.now()) {
  const t = theTimer();
  return !t ? 0 : t.end ? Math.max(0, t.end - now) : t.left;
}
function pauseTimer(now = Date.now()) { const t = theTimer(); if (t?.end) save('timer', { left: timerLeft(now), of: t.of }); }
function goOnTimer(now = Date.now()) { const t = theTimer(); if (t && !t.end) save('timer', { end: now + t.left, of: t.of }); }
const stopTimer = () => save('timer', null);

let bellWasRung = false, sound;
/** Call this in the press that starts the timer: sound is only allowed after a press. */
function allowSound() { sound = sound || new AudioContext(); sound.resume(); }
function ring() {
  if (bellWasRung) return;
  bellWasRung = true;
  if (window.Phone) Phone.vibrate(600);
  if (!sound) return;
  for (let i = 0; i < 3; i++) {
    const o = sound.createOscillator(), g = sound.createGain(), at = sound.currentTime + i * 0.35;
    o.frequency.value = 880; g.gain.setValueAtTime(0.25, at); g.gain.exponentialRampToValueAtTime(0.001, at + 0.3);
    o.connect(g).connect(sound.destination); o.start(at); o.stop(at + 0.3);
  }
}
```
### FILE: timer-screen.js
```js
addScreen({
  id: 'timer', name: 'Timer', icon: 'clock',
  draw(el) {
    const t = theTimer();
    if (!t) {
      el.append(card('How long', h('div', { class: 'grid' }, [1, 5, 10, 25].map(m => button(m + ' min', () => { allowSound(); startTimer(m * 60000); redraw(); })))));
      return;
    }
    const text = h('div', { role: 'timer', style: { fontSize: '72px', fontWeight: 300, textAlign: 'center', fontVariantNumeric: 'tabular-nums' } }), bar = progress(0, 1);
    const show = () => {
      const left = timerLeft();
      text.textContent = mmss(Math.ceil(left / 1000));
      bar.firstChild.style.width = 100 * (1 - left / t.of) + '%';
      if (t.end && !left) { ring(); stopTimer(); toast('Time is up.'); redraw(); }
    };
    el.append(card(null, text, bar, buttons(
      t.end ? button('Pause', () => { pauseTimer(); redraw(); }) : button('Go on', () => { allowSound(); goOnTimer(); redraw(); }, 'main'),
      button('Stop', () => { stopTimer(); redraw(); }, 'quiet'))));
    show();
    const tick = setInterval(show, 250);
    leaving(() => clearInterval(tick));
  },
});
```
### TESTS
```js
test('time is counted from the clock', async t => {
  startTimer(60000, 1000000);
  t.same(timerLeft(1010000), 50000);
  pauseTimer(1010000);
  t.same(timerLeft(9000000), 50000, 'a pause stands still');
  goOnTimer(9000000);
  t.same(timerLeft(9050001), 0);
});
test('start and stop', async t => {
  await t.tap('5 min');
  await t.see('Pause');
  await t.tap('Stop');
  await t.see('How long');
});
```
