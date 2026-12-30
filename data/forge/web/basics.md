THE LOOK AND THE READY PIECES OF THE GUIDE
The app has the look of Duskfall: dark blue, always dark, so there is nothing to do for light. Colors only by name: var(--accent) lavender for what can be pressed, var(--mark) mint for data, var(--soft) quiet words, var(--line) borders. One bright button ('main') on a screen, the others plain. No shadows or fonts of your own.
Keep to these, they are what goes wrong most:
- A box being typed in must stay the same element: never redraw() from its oninput. Draw only the part under it anew: part.replaceChildren(...).
- Work out dates with addDays and daysBetween, never with hours or toISOString(): in the evening that is tomorrow.
- load() reads and parses everything: call it once per drawing, not once per row.
- Clean up in leaving(fn): timers, listeners on window or document, playing sound.
- An index in a sorted or filtered list isn't the place in the whole one: find things by id.
