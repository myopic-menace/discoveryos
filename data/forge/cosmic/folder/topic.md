---
title: Slow work in the background, with progress and Stop (folders, many files)
when: folder*, files, background, progress, slow, scan, look through, many files, stop, cancel, busy, copy files, walk, disk
---
`update` must return at once. This runs the slow part on its own thread and sends messages while it works. Cargo.toml needs:

```toml
{{Cargo.add}}```

{{app.rs}}
