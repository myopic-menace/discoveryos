## expected `Element<|expected enum `Element|expected struct `Element|expected struct `cosmic::Element|match` arms have incompatible types
A widget has to become an `Element`: end it with `.into()`. In a `match` with different widgets give the variable a type: `let page: Element<_> = match ... { A => x.into(), B => y.into() };`
## cannot return value referencing|borrowed value does not live long enough|cannot return reference to
The widget borrows words made on the spot. Hand it the `String` itself, not a borrow: `text::body(format!("{n} left"))`, `text_input("Page", typed)` (not `&typed`, not `typed.as_str()`), or borrow from `self`: `t.name.as_str()`.
## closure may outlive|E0373
Write `move` before the closure: `move |on| Msg::Done(i, on)`.
## `Msg` doesn't implement|the trait bound `Msg|Msg: Clone|Msg: Debug|Msg: Send
Everything in `Msg` must be `Clone` and `Debug`, and `Send` for background work. Wrap what can't be cloned in `Arc`, or send only its data.
## non-exhaustive patterns
A new message or page is missing in a `match`: add its arm. In `update` every message is handled.
## E0502|E0499|cannot borrow ... as mutable
Two borrows of `self` at once. Take what is needed out first (`let i = self.open;` or `.clone()`), then change `self`.
## FromSql ... usize|ToSql ... usize|usize: FromSql|usize: ToSql
SQLite knows `i64`, not `usize`: read `let n: i64 = r.get(0)?`, write `n as i64`.
## found module `text_editor`|function `text_editor`
The function is in the module of its name: `text_editor::text_editor(&self.writing)`.
## can't find crate|unresolved import|use of undeclared|use of unresolved
Only the crates of the kit exist, and each must stand in Cargo.toml under `[dependencies]`. `chrono`, `rand`, `csv`, `rusqlite`, `walkdir` and `tokio` are not in the starter's.
## E0716|temporary value dropped
Give the value a name with `let` before it is used.
## no method named `places`|no method named `place`|no method named `header`|no method named `dialog`|no method named `escape`|no method named `go`
`app.rs` lacks this line: `impl crate::Extras for App {}`. It stays empty when the app has no side menu, title bar button or dialog.
