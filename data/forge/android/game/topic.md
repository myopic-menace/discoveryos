---
title: A game that moves
when: game*, arcade*, play, player, jump, enemy, score, high score, ball, snake, level, moving, animation, draw, canvas, touch, finger, dodge
---
On `<activity>` in AndroidManifest.xml: `android:screenOrientation="portrait"`. Everything moves by the time passed, so it runs alike on every phone, and stops when the app isn't in front.

{{src/forge/app/World.java}}

{{src/forge/app/GameView.java}}

{{src/forge/app/MainActivity.java}}
