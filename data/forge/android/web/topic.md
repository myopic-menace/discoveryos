---
title: An app whose screens are a web page (HTML and JavaScript inside)
when: html*, webview*, javascript*, web, page inside, css, web page, bridge, convert, turn into an app
---
Good when there is a page already, or for rich, moving screens. On `<activity>` in AndroidManifest.xml: `android:configChanges="orientation|screenSize|screenLayout|keyboardHidden|uiMode" android:windowSoftInputMode="adjustResize"`, so turning the phone doesn't start the page anew. The page is `assets/index.html`, with its files beside it. In it: `padding-top: var(--top)`, `Phone.save('name', text)`, `Phone.load('name')`.

{{src/forge/app/MainActivity.java}}
