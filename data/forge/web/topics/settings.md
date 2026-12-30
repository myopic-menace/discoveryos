---
title: A settings screen with switches, sliders and choices
when: settings*, switch*, slider*, setting, preferences, options, toggle, on or off, units, goal, configure
ready: settings-parts.js
---
Ready rows, put together with `settingsList(...)`: `toggle(label, on, fn, detail)`, `slider(label, value, {min, max, step, unit, show}, fn)`, `choice(label, [['kg','Kilograms'], ...], chosen, fn)`, `stepper(label, value, {min, max, step}, fn)`. Each calls `fn` with the new value. Keep all settings in one object with a default for each, so a setting added later works for people who saved before. A setting counts for what comes next and never changes what was already written down: with a changeable cup size, keep the amount with each entry (`{day, ml: settings().cup}`) and add up `ml`, instead of counting cups and multiplying.

### FILE: settings.js
```js
const DEFAULTS = { unit: 'kg', goal: 8, loud: 60, tips: true };
const settings = () => ({ ...DEFAULTS, ...load('settings', {}) });
const setSetting = (name, value) => save('settings', { ...settings(), [name]: value });
/** Weights are always kept in kg; only the words change. */
const weightWords = kg => settings().unit === 'lb' ? (kg * 2.20462).toFixed(1) + ' lb' : kg.toFixed(1) + ' kg';
```
### FILE: settings-screen.js
```js
addScreen({
  id: 'settings', name: 'Settings', icon: 'settings',
  draw(el) {
    const s = settings();
    el.append(
      settingsList(
        choice('Weights in', [['kg', 'Kilograms'], ['lb', 'Pounds']], s.unit, v => { setSetting('unit', v); redraw(); }),
        stepper('Glasses of water a day', s.goal, { min: 1, max: 20 }, v => setSetting('goal', v)),
        slider('Loudness', s.loud, { max: 100, step: 5, unit: '%' }, v => setSetting('loud', v)),
        toggle('Show tips', s.tips, v => { setSetting('tips', v); redraw(); }, 'A short hint on each page')),
      s.tips && h('p', { class: 'soft' }, 'Tip: 70 kilograms show as ' + weightWords(70) + '.') || '',
      card('Start over', h('p', { class: 'soft' }, 'Puts these settings back as they were.'), buttons(button('Reset settings', () => { save('settings', {}); redraw(); }))));
  },
});
```
### TESTS
```js
test('settings change what is shown and are kept', async t => {
  await t.fill('Weights in', 'Pounds');
  await t.see('154.3 lb');
  await t.fill('Show tips', false);
  await t.gone('Tip:');
  await t.tap('More: Glasses of water a day');
  t.same([settings().goal, settings().tips, settings().loud], [9, false, 60]);
});
```
