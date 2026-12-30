## already been declared
All files share one scope, so a name can only be declared once in the whole app. Rename the new one, or use the one that is there.
## is not defined
The name isn't in any file read so far. Look for a slip in its spelling; if it is in a later file, use it only inside functions; if it was never written, write it. Parts of the kit: h, button, list, card, form, load, save, id, redraw, go.
## import statement|Unexpected token 'export'|require is not defined
There are no modules here: take out every import, export and require. Everything is shared by itself.
## .sort is not a function|.map is not a function|.filter is not a function|.find is not a function|is not iterable
What was kept isn't a list. Read it with a list as the fallback, `load('things', [])`, and never save anything else under the same key.
## appendChild|parameter 1 is not of type 'Node'
Something that isn't an element was put on the screen. `el.append(...)` takes elements and text; for lists write `el.append(...items)`.
## should be on the screen and is not
The test presses real buttons and reads real words. Check that the change was saved, that `redraw()` is called after it, and that the words in the test are the very words on the screen.
## took longer than 8 seconds
Something never ended: a promise that is never answered (a file window in a test), or a loop. Hand the function its data in the test instead.
