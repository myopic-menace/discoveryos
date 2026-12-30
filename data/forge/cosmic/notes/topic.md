---
title: A big box to write in that saves itself
when: notes, note, write, writing, text, editor, journal, diary, document, autosave, long text, many lines, letter, story
---
`text_input` is one line. For more, `text_editor::text_editor` with a `Content` in the state. Never make the `Content` anew while the person types: the cursor would jump. It can't take `.id()`.

{{app.rs}}
