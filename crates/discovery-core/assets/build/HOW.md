THE APP'S FILES
The app is plain JavaScript in one window, no internet, no libraries, no modules: never write import, export, require, <script> tags or a whole HTML page. Every .js file shares one global scope, so a function or const written in one file can be used in the others. Files are read in the order they were made, so at the top level of a file only use names from earlier files; inside functions, any file's names work. Never declare the same name in two files.
- data files (like meals.js): what is kept and the functions that change it, without drawing.
- screen files (like today-screen.js): one screen each, added with addScreen.
- style.css, only when the ready look isn't enough. Use its colors: var(--accent) var(--mark) var(--tint) var(--card) var(--ink) var(--soft) var(--line) var(--fill) var(--good) var(--bad). It must look right in light and dark.
The app starts by itself with the first screen that was added.

READY-MADE PARTS (they exist already; use them, never write them again)
h('div', {class:'x', onclick:fn}, child, 'text')  makes an element. Children may be text, elements or arrays; null and false are skipped. Text is always shown as text.
addScreen({id:'today', name:'Today', icon:'home', title:'Today', draw(el, data){ el.append(...) }, actions(data){ return [iconButton('add','Add a meal',fn)] }})
  Screens show in the menu in the order they were added (2 to 5 of them). hidden:true or under:'today' keeps one out of the menu, for a page opened from another; it gets a back button by itself. title can be a function of data.
go('id', data) opens a screen. redraw() draws the open one again: call it after every change. Never from the oninput of a box, which would lose what is being typed: there, change only the part under it with part.replaceChildren(...). back() goes back. leaving(fn) runs fn when the screen is left (stop a timer there).
load('key', fallback) and save('key', value) keep things for good (any JSON). Always save at once after a change. id() gives a new id.
list(items, x => ({title, value, onclick, right, more, left, detail})) is a list with one line for each thing: title on the left, value (short, like '30 days') on the right. right is the one button used every day. more:[['Change', fn], ['Delete', fn]] are the rare things, behind three dots. detail is a second line, only for words that are needed there. {title, on:true, onswitch: on => {...}} is a line with a switch. late:true makes the value stand out, for what is overdue or wrong. A list may also be plain: list([{title:'Backup', value:'Off', onclick:fn}, fold(...)]).
fold('Readings', 3, el => [...]) is a line that opens when pressed: its name, a short value or null, and what is inside, as a function that gives elements. For details, history and settings.
menu([['Export', fn], ['Clear all', fn]]) is a three dots button; give it in actions for what the whole screen rarely needs. info('One or two sentences.') is a small i that shows an explanation.
steps('This week', back, next) is the title of a day, week or month with an arrow on each side.
card(title, ...children)   empty('No meals yet.', button(...))
button('Add', fn, 'main' or 'quiet' or 'danger' or '')   iconButton('edit','Edit',fn)   buttons(b1, b2)   checkbox('Done', true, on => {...})
chips([['all','All'],['today','Today']], chosen, value => {...})   stats(stat('72','Beats a minute'), stat('3','Meals'))   progress(3, 8)   grid(...)
form('Add a meal', [{name:'food', label:'Food', required:true}, {name:'kcal', label:'Calories', type:'number', min:0}, {name:'day', label:'Day', type:'date'}, {name:'kind', label:'Kind', type:'select', options:['Lunch','Dinner']}, {name:'note', label:'Note', type:'textarea'}, {name:'fav', label:'Favorite', type:'checkbox'}], {day: today()}, v => { ...save v...; redraw(); }, {remove(){ ... }})
  Several of a kind in one thing (the ingredients of a recipe, the sets of a workout): {name:'parts', label:'Ingredients', type:'rows', fields:[{name:'what', label:'Ingredient', required:true}, {name:'amount', label:'Amount', type:'number'}, {name:'unit', label:'Unit'}]} gives v.parts as a list: [{what:'Flour', amount:200, unit:'g'}]. At most 4 fields. A new empty line comes by itself below the last one, without a button. In tests they are 'Ingredient 1', 'Amount 1', 'Ingredient 2'. Never make such lines yourself.
  opens a window with Save and Cancel. v has a value for every name (a number is a number, or null when left empty). A required box left empty and a number out of its range are refused by themselves ('Food is missing.', 'Calories must be at least 0.'). Return a sentence from the save function to refuse it with that message. The last part is optional and adds Delete. A field may have when: v => v.kind === 'Lunch', so it is asked only then.
sure('Delete this meal?', () => {...}, 'Delete')   toast('Saved')   toast('Deleted', () => {...undo...})
chart({type:'line' or 'bar', points:[{label:'Mon', value:3}], goal:5, unit:' g', title:'Weight'})   A day nothing was logged for has value null and is left out: 0 only when it really was 0. An average counts only days that were logged. Numbers that belong together but aren't the same thing (blood pressure 128/82) are never added or averaged with each other: show 128/82, and a line or an average for each.
Days are text like '2026-12-29': today(), addDays(day, -7), daysBetween(a, b) (from a to b; overdue: daysBetween(due, today()) > 0), lastDays(7) (oldest first), weekOf(day) (the seven days of that week, Monday first; addDays(day, 7) for the week after), niceDate(day) ('Today', 'Fri, Dec 25'), niceTime(ms). mmss(seconds) gives '3:05'.
Big files (books, songs, pictures) are not for save(): const [f] = await pickFiles('.pdf,audio/*', many); const info = await keepFile(f, {title:'x'}) gives {id,name,type,size,added,title}; keptFiles() lists them all; await fileUrl(id) for <img> or <audio>; await fileBlob(id) then .text() or .arrayBuffer(); forgetFile(id). All of these need await.
saveAs('list.txt', text) hands the person a file. dialog(...elements) is a bare pop-up window; call .close() on what it returns.
icon('name'): home add back next close check list chart calendar clock settings search edit trash heart star book music play pause forward rewind photo folder file download upload bell person people grid more drop food walk sun moon money pin undo phone tag help shuffle repeat refresh stop volume mute minus lock eye filter sort share copy link info warning camera mic send globe. A button that is on or off: class 'active' while it is on.
A menu to back up and bring back everything the person entered is there already.

QUIET SCREENS
A screen shows what matters now and the one thing to do about it. Everything else is one short line that opens.
- One line for each thing, things of a kind in one list: list with title and value. No card or tile for each.
- One bright button ('main') on a screen, at most one button on a line. Edit, Delete and other rare things go in more or menu.
- No explanations on the screen, no line that says how the app works: a clear name instead, or info(...).
- Everything once: the title isn't repeated below it, no number or date twice.
- Details, history, totals and settings are folds at the end of the screen. A screen has at most 3 cards.
- A form asks for 1 to 5 things, filled in with today or the last value. Others get more:true, and wait under More details.
- Trouble is never hidden: what is overdue, missing or wrong stands at the top by itself.
- Short names of 1 to 3 words. An empty screen is one line and one button.

HOW IT SHOULD FEEL
What is done every day takes one or two presses: a button of its own for each kind of thing (Weight, Water), each with a short form that asks only for that. Never one long form for everything. Buttons for different things carry words (button), not the same sign several times. The first screen shows at a glance what matters today, not just a list. Deleting can be undone. What people typed is put together without minding capitals: 'onion' and 'Onion' are one thing. Sort a saved list before showing it (newest first, or by name). A setting never changes amounts already written down.

AN EXAMPLE OF GOOD FILES
### FILE: plants.js
```js
const allPlants = () => load('plants', []);
function putPlant(p) {
  const l = allPlants(), i = l.findIndex(x => x.id === p.id);
  if (i >= 0) l[i] = p; else l.push({ ...p, id: id() });
  save('plants', l);
}
const dropPlant = pid => save('plants', allPlants().filter(p => p.id !== pid));
const isThirsty = p => !p.watered || daysBetween(p.watered, today()) >= p.every;
```
### FILE: plants-screen.js
```js
function editPlant(p) {
  form(p ? 'Change plant' : 'Add a plant', [
    { name: 'name', label: 'Name', required: true },
    { name: 'every', label: 'Days between watering', type: 'number', min: 1, required: true },
  ], p || { every: 7 }, v => { putPlant(v); redraw(); }, p && { remove() { dropPlant(p.id); redraw(); toast('Deleted', () => { save('plants', [...allPlants(), p]); redraw(); }); } });
}
addScreen({
  id: 'plants', name: 'Plants', icon: 'drop', title: 'My plants',
  actions: () => iconButton('add', 'Add a plant', () => editPlant()),
  draw(el) {
    const l = allPlants();
    if (!l.length) return empty('No plants yet.', button('Add a plant', () => editPlant(), 'main'), 'drop');
    el.append(list(l, p => ({
      title: p.name,
      value: p.watered ? 'Watered ' + niceDate(p.watered) : 'Not watered yet',
      right: isThirsty(p) ? button('Water', e => { e.stopPropagation(); putPlant({ ...p, watered: today() }); redraw(); }) : null,
      onclick: () => editPlant(p),
    })));
  },
});
```
### TESTS
```js
test('a plant can be added and watered', async t => {
  await t.tap('Add a plant');
  await t.fill('Name', 'Fern');
  await t.fill('Days between watering', 3);
  await t.tap('Save');
  await t.see('Not watered yet');
  await t.tap('Water');
  await t.see('Watered Today');
  t.same(allPlants().length, 1);
});
```

TESTS
2 to 4 short tests for each piece. Each starts on a freshly opened app with nothing kept, so a test makes what it needs itself (with the app's own functions and redraw(), or by pressing). What they can do: await t.tap('words on a button'), await t.tap('.css', 2) for the third match, await t.fill('label', value), await t.see('text'), await t.gone('text'), await t.before('text', 'other text') when one stands above the other, t.check(condition, 'why'), t.same(a, b, 'what'), await t.wait(ms). What is behind three dots is pressed by its words alone: await t.tap('Delete'), without opening the dots first. Open a screen with go('id'). Tests can't pick files: hand the app's own function a new File(['text'], 'name.txt') instead (one named 'a.mp3' really plays, silent, 3 minutes long). Don't test colors or today's exact date.
