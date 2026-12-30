---
title: Open and save files, spreadsheets (CSV)
when: csv*, spreadsheet*, import, export, excel, open a file, save as, choose a file, file window, table, bring in, bank
---
Asking for a file waits for the person, so it runs in the background and comes back as a message. For a folder: `file_chooser::open::Dialog::new().open_folder()`. Cargo.toml needs:

```toml
{{Cargo.add}}```

{{app.rs}}
