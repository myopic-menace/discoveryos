---
title: A database for thousands of entries
when: database*, sqlite*, thousands*, many entries, big list, library, catalog, records, fast search, history, log
---
`crate::save` writes the whole file each time: fine up to about 2,000 small things. For more, use this. The state holds only what is shown. Put this file at `src/app/store.rs` and `mod store;` at the top of `app.rs`. Cargo.toml needs `{{Cargo.add}}`

{{app/store.rs}}

In `app.rs`:

{{app.rs}}
