Keep to these, they are what goes wrong most:
- Another file of code goes in `src/app/NAME.rs`, with `mod NAME;` at the top of `app.rs`. `main.rs` stays as it is.
- A list that is searched or sorted is worked out in `view`; messages carry the place in the whole list or an id.
- Keep a saved type growing with `#[serde(default)]` on the struct, so older files still open.
- Time: keep when something ends, never count ticks.
- Anything that can take longer than a blink goes through `cosmic::task::future`.
- An example may do more than was asked (an order menu, a timer): leave out what this app doesn't need.
