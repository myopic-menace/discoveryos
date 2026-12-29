---
title: A form with rows to add (ingredients, sets, items) and boxes that depend on a choice
when: ingredients, steps, sets, several, more rows, items in one, invoice, recipe with, workout, questions that change, depends on, only when
---
`form` has a fixed number of boxes. When one thing holds several rows, make a page of its own. Work on a copy (`draft`) and save it at the end; draw only the rows anew when one is added, so what was typed stays. Every box needs its own `aria-label`.

### FILE: workouts.js
```js
const allWorkouts = () => load('workouts', []);
const putWorkout = w => save('workouts', [...allWorkouts().filter(x => x.id !== w.id), { ...w, id: w.id || id() }]);
const newWorkout = () => ({ day: today(), kind: 'Weights', sets: [{ move: '', reps: '', weight: '' }], minutes: '' });
```
### FILE: workouts-screen.js
```js
addScreen({
  id: 'workouts', name: 'Workouts', icon: 'list',
  actions: () => iconButton('add', 'Add a workout', () => go('workout')),
  draw(el) {
    const l = [...allWorkouts()].sort((a, b) => b.day.localeCompare(a.day));
    el.append(l.length ? list(l, w => ({ title: w.kind + ', ' + niceDate(w.day), detail: w.kind === 'Run' ? w.minutes + ' minutes' : w.sets.map(s => s.move + ' ' + s.reps + ' × ' + s.weight).join(', '), onclick: () => go('workout', w.id) })) : empty('No workouts yet.', button('Add a workout', () => go('workout'), 'main')));
  },
});
addScreen({
  id: 'workout', under: 'workouts', name: 'Workout', title: i => (i ? 'Change workout' : 'New workout'),
  draw(el, i) {
    const draft = structuredClone(allWorkouts().find(w => w.id === i) || newWorkout()), part = h('div'), wrong = h('p', { class: 'wrong', role: 'alert' });
    const box = (o, key, label, number) => h('input', { type: 'text', inputmode: number ? 'decimal' : null, 'aria-label': label, placeholder: label, value: o[key], oninput: e => { o[key] = number ? +e.target.value || '' : e.target.value; } });
    const setRow = (s, n) => h('div', { class: 'buttons', style: { flexWrap: 'nowrap' } }, box(s, 'move', 'Move ' + (n + 1)), box(s, 'reps', 'Times ' + (n + 1), true), box(s, 'weight', 'Pounds ' + (n + 1), true),
      draft.sets.length > 1 ? iconButton('close', 'Take out row ' + (n + 1), () => { draft.sets.splice(n, 1); drawPart(); }) : null);
    const drawPart = () => part.replaceChildren(...(draft.kind === 'Run'
      ? [h('label', { class: 'field' }, 'How long', box(draft, 'minutes', 'Minutes', true))]
      : [...draft.sets.map(setRow), button('Add a row', () => { const last = draft.sets.at(-1); draft.sets.push({ move: last.move, reps: '', weight: last.weight }); drawPart(); part.querySelectorAll('input')[draft.sets.length * 3 - 2].focus(); }, 'quiet', 'add')]));
    const done = () => {
      draft.sets = draft.sets.filter(s => s.move.trim());
      if (draft.kind === 'Run' ? !draft.minutes : !draft.sets.length) { wrong.textContent = draft.kind === 'Run' ? 'Say how many minutes.' : 'Write at least one move.'; if (!draft.sets.length) draft.sets = newWorkout().sets; return drawPart(); }
      putWorkout(draft); back(); toast('Saved');
    };
    el.append(h('label', { class: 'field' }, 'Kind', h('select', { value: draft.kind, onchange: e => { draft.kind = e.target.value; drawPart(); } }, ['Weights', 'Run'].map(k => h('option', { value: k }, k)))), part, wrong, buttons(button('Save', done, 'main')));
    drawPart();
  },
});
```
### TESTS
```js
test('rows are added and saved together', async t => {
  await t.tap('Add a workout'); await t.fill('Move 1', 'Squat'); await t.fill('Times 1', '5'); await t.fill('Pounds 1', '100');
  await t.tap('Add a row'); await t.fill('Times 2', '8'); await t.tap('Save');
  await t.see('Squat 5 × 100, Squat 8 × 100');
  await t.tap('Weights, Today'); await t.tap('Take out row 1'); await t.tap('Save');
  await t.see('Squat 8 × 100'); t.same(allWorkouts().length, 1);
});
test('the boxes follow the kind', async t => {
  await t.tap('Add a workout'); await t.fill('Kind', 'Run'); await t.gone('Add a row');
  await t.tap('Save'); await t.see('Say how many minutes.');
  await t.fill('Minutes', '30'); await t.tap('Save'); await t.see('30 minutes');
});
```
