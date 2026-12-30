---
title: A board of squares to press or paint
when: board*, squares, grid, cells, paint, pixel, pattern, knitting, chart rows, cross stitch, puzzle, sudoku, tic tac toe, minesweeper, seating, garden plan, drawing
---
Up to about 40 by 40, use real buttons in a CSS grid. Make them once, keep them in an array, and change only the pressed one: drawing 1,000 buttons again for each press is slow. Keep the squares as one list, row after row.

### FILE: pattern.js
```js
const COLORS = ['#F4F6FA', '#BAF8F0', '#B4C0FF', '#FFB0C8'];
const newPattern = (wide, high) => ({ wide, high, cells: Array(wide * high).fill(0) });
const thePattern = () => load('pattern', newPattern(12, 10));
/** How many of each color there are. */
const countColors = p => COLORS.map((_, c) => p.cells.filter(x => x === c).length);
```
### FILE: pattern-screen.js
```js
let brush = 1;
addScreen({
  id: 'pattern', name: 'Pattern', icon: 'grid',
  draw(el) {
    const p = thePattern(), before = [], counts = h('p', { class: 'soft' });
    const board = h('div', { style: { display: 'grid', gridTemplateColumns: `repeat(${p.wide}, minmax(0, 1fr))`, gap: '2px', touchAction: 'none' } });
    const cells = p.cells.map((c, i) => h('button', { type: 'button', 'aria-label': `Row ${Math.floor(i / p.wide) + 1}, ${i % p.wide + 1}`, dataset: { i }, style: { aspectRatio: '1', minWidth: 0, padding: 0, border: 0, borderRadius: '3px', background: COLORS[c] } }));
    board.append(...cells);
    const say = () => { counts.textContent = 'Colored: ' + (p.cells.length - countColors(p)[0]) + ' of ' + p.cells.length; };
    const paint = (i, c) => { if (p.cells[i] === c) return; before.push([i, p.cells[i]]); p.cells[i] = c; cells[i].style.background = COLORS[c]; say(); };
    // A press and a stroke: the finger is caught by the first square, so ask what is under it.
    const under = e => { const i = document.elementFromPoint(e.clientX, e.clientY)?.dataset?.i; if (i !== undefined) paint(+i, brush); };
    board.addEventListener('pointerdown', e => { board.setPointerCapture(e.pointerId); under(e); });
    board.addEventListener('pointermove', e => { if (e.buttons) under(e); });
    board.addEventListener('pointerup', () => save('pattern', p));
    board.addEventListener('click', e => { if (e.target.dataset.i && !e.pointerType) { paint(+e.target.dataset.i, brush); save('pattern', p); } }); // the keyboard
    el.append(chips(COLORS.map((c, i) => [i, h('span', null, h('i', { style: { display: 'inline-block', width: '14px', height: '14px', borderRadius: '50%', background: c, border: '1px solid #0006', marginRight: '6px', verticalAlign: '-2px' } }), ['White', 'Mint', 'Blue', 'Rose'][i])]), brush, v => { brush = v; redraw(); }),
      card(null, board, counts),
      buttons(button('Undo', () => { const u = before.pop(); if (!u) return; p.cells[u[0]] = u[1]; cells[u[0]].style.background = COLORS[u[1]]; say(); save('pattern', p); }),
        button('Clear', () => sure('Clear the whole pattern?', () => { save('pattern', newPattern(p.wide, p.high)); redraw(); }, 'Clear'), 'quiet')));
    say();
  },
});
```
### TESTS
```js
test('squares are colored, kept and undone', async t => {
  await t.tap('Rose');
  await t.tap('[data-i="13"]');
  await t.see('Colored: 1 of 120');
  t.same(thePattern().cells[13], 3);
  await t.tap('Undo');
  await t.see('Colored: 0 of 120');
});
```
