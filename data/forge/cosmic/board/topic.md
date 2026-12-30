---
title: A game or picture on a canvas, with mouse and keys
when: game*, board*, canvas*, chess*, draw, drawing, tiles, puzzle, cards, grid, arrow keys, play, squares, snake, moves
---
Keep the rules in a type of their own, without drawing, and test them. The canvas turns a press into a place on the board and sends a `Msg`; it changes nothing itself. For something that moves by itself add `time::every(Duration::from_millis(16))` to the subscription and move by the time passed.

{{app.rs}}
