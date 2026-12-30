---
title: Find, filter and sort in a list
when: search*, find, filter, sort, order, look up, browse, collection, library, catalog, categories, tags
---
Draw the search box once and only draw the rows again: `redraw()` after every letter would take the box away and lose the typing. Keep what is chosen in a variable outside `draw`, so it is still there when the person comes back.

### FILE: books-screen.js
```js
let bookSearch = '', bookShelf = 'all', bookOrder = 'title';
const allBooks = () => load('books', []);

function booksShown() {
  const words = bookSearch.toLowerCase().split(' ').filter(Boolean);
  const l = allBooks().filter(b => (bookShelf === 'all' || b.shelf === bookShelf)
    && words.every(w => (b.title + ' ' + b.writer).toLowerCase().includes(w)));
  // localeCompare puts é beside e; numbers are subtracted.
  return l.sort((a, b) => bookOrder === 'pages' ? b.pages - a.pages : a[bookOrder].localeCompare(b[bookOrder]));
}

addScreen({
  id: 'books', name: 'Books', icon: 'book',
  draw(el) {
    const rows = h('div');
    const drawRows = () => {
      const l = booksShown();
      rows.replaceChildren(l.length
        ? list(l, b => ({ title: b.title, detail: b.writer + ' · ' + b.pages + ' pages' }))
        : empty(allBooks().length ? 'Nothing matches.' : 'No books yet.', null, 'book'));
    };
    const search = h('input', { type: 'search', placeholder: 'Title or writer', 'aria-label': 'Search', value: bookSearch,
      oninput: e => { bookSearch = e.target.value; drawRows(); } });
    const order = h('select', { 'aria-label': 'Order', value: bookOrder, onchange: e => { bookOrder = e.target.value; drawRows(); } },
      h('option', { value: 'title' }, 'By title'), h('option', { value: 'writer' }, 'By writer'), h('option', { value: 'pages' }, 'Longest first'));
    el.append(search, chips([['all', 'All'], ['read', 'Read'], ['later', 'Later']], bookShelf, v => { bookShelf = v; redraw(); }), order, rows);
    drawRows();
  },
});
```
### TESTS
```js
const someBooks = () => { save('books', [{ title: 'Emma', writer: 'Austen', pages: 400, shelf: 'read' }, { title: 'Dune', writer: 'Herbert', pages: 600, shelf: 'later' }]); redraw(); };
test('typing finds a book and keeps the box', async t => {
  someBooks();
  await t.fill('Search', 'her');
  await t.see('Dune');
  await t.gone('Emma');
  await t.fill('Search', 'zzz');
  await t.see('Nothing matches.');
});
test('a shelf and an order', async t => {
  someBooks();
  await t.fill('Order', 'Longest first');
  t.same(booksShown().map(b => b.title), ['Dune', 'Emma']);
  await t.tap('Read');
  await t.gone('Dune');
});
```
