# The look and the ready parts

The app has the look of Duskfall: always dark, the font Jost, in `res/`. Colors: `getColor(R.color.accent)` (what can be pressed), `mark` (data), `ink`, `soft`, `heading`, `card`, `line`, `good`, `bad`. Pictures for buttons, as `R.drawable.ic_NAME`: home add back next close check list chart calendar clock settings search edit trash heart star book music play pause forward rewind photo folder file download upload bell person people grid more drop food walk sun moon money pin undo phone tag help.

`Ui` (page, text, button, add, dp) and `Parts` are there already; use them, never write them again. `c` is the activity:

    LinearLayout page = Ui.page(this);                  // scrolls; Parts.still(this) doesn't
    Parts.title(page, "Books");
    LinearLayout card = Parts.card(page, "Reading");    // heading or null
    Ui.add(card, Parts.row(this, "Emma", "Page 12", null, () -> open(b)), 4); // title, detail, view at the right, pressed
    Parts.toggle(card, "Remind me", "At eight", on, now -> save(now));
    EditText name = Parts.field(page, "Name", ""), n = Parts.number(page, "Pages", "", false); // true: with a dot
    Ui.add(page, Parts.main(Ui.button(this, "Save", this::save)), 16);  // one main button on a page
    Parts.icon(this, R.drawable.ic_add, "Add a book", () -> add());
    Parts.ask(this, "Delete it?", "Delete", () -> drop());
    Parts.undo(this, "Emma deleted", () -> putBack());
    Parts.fill(page, view);                             // takes the room that is left on a still page
    LinearLayout page = Parts.tabs(this, names, icons, open, i -> { open = i; show(); }); // pages in a bar at the bottom

Draw a screen in one method `show()` and call it again after every change. Lists of more than 100 rows: a `ListView` on a still page.
An example may do more than was asked: leave out what this app doesn't need.
