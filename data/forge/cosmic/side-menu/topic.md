---
title: Side menu, title bar button, question windows, settings
when: menu*, sidebar*, settings*, pages, tabs, navigation, dialog, ask, confirm, question, preferences, switch, screens, several pages, title bar
---
All of it goes in `impl crate::Extras for App`; `main.rs` does the rest. A question is a value in the state (`Option<Question>`): Some shows it, None closes it. Count and act by the place in the whole list, also when only a part is shown.

{{app.rs}}
