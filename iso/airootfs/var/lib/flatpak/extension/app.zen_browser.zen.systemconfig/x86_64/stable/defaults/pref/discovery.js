// DiscoveryOS defaults for Zen. Defaults only: people can change any of them in Zen.
pref("zen.view.compact.enable-at-startup", true); // compact mode on
pref("zen.view.compact.hide-tabbar", true); // tab strip slides away until hover
pref("zen.view.compact.hide-toolbar", true); // address bar slides away until hover
pref("zen.view.sidebar-expanded", false); // Collapsed sidebar layout: slim icon strip
pref("zen.view.use-single-toolbar", false); // Collapsed sidebar layout: address bar on top
pref("browser.toolbars.bookmarks.visibility", "newtab"); // bookmarks bar on every new tab
pref("zen.glance.activation-modifiers", "none"); // Glance off: 'none' never matches a click
pref("zen.glance.enable-contextmenu-search", false); // no Glance from right-click search
pref("zen.glance.open-essential-external-links", false); // no Glance from essentials
// Battery and memory (build 5.12)
pref("browser.tabs.unloadOnLowMemory", true); // when memory runs short, unload the tabs used least recently
pref("zen.tab-unloader.enabled", true); // Zen unloads tabs left alone for a while
pref("zen.tab-unloader.timeout-minutes", 30); // after half an hour; pinned and playing tabs stay
pref("browser.sessionstore.interval", 60000); // save open tabs once a minute, not every 15 s: fewer drive writes
// A shorter right-click menu (build 5.15). The rest of it is hidden by
// chrome/userChrome.css in the profile (see: discovery zen-menu).
pref("toolkit.legacyUserProfileCustomizations.stylesheets", true); // lets the profile's userChrome.css apply
pref("browser.translations.select.enable", false); // no "Translate Link Text" / "Translate Selection" entry (the page translate button stays)
pref("browser.search.visualSearch.featureGate", false); // no "Search Image with Google Lens"
pref("devtools.accessibility.enabled", false); // no "Inspect Accessibility Properties" (Inspect stays)
pref("privacy.query_stripping.strip_on_share.enabled", false); // no "Copy Clean Link"
// Video on the graphics chip (build 5.20): Zen already does this on Intel and
// AMD graphics; these make sure it stays on. The codecs come from the
// runtime's codecs-extra extension (checked by the daily app update).
pref("media.ffmpeg.vaapi.enabled", true); // decode video with VA-API (the graphics chip) instead of the processor
pref("media.hardware-video-decoding.enabled", true); // the master switch for hardware video decoding
// Downloads (build 5.26)
pref("browser.download.useDownloadDir", false); // ask where to save every download
// Extensions button (build 5.57): keep the puzzle-piece button in the toolbar,
// so an add-on can always be pinned from its menu.
pref("extensions.unifiedExtensions.button.always_visible", true);
// The Moonglass look (build 5.115): Zen's accent is the desktop's, Selenite's
// periwinkle (Skyglass's blue in 5.114, Northlight's teal from 5.101 to 5.113).
// Another palette picked with 'discovery look' moves it there too.
pref("zen.theme.accent-color", "#b4c0ff");
