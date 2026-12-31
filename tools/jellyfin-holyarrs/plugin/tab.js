// The HolyArrs tab in Jellyfin's web page, in both of its layouts: beside Home
// and Favorites in the classic one, in the top bar in the newer one.
(function () {
    'use strict';
    if (window.__holyarrsTab) return;
    window.__holyarrsTab = true;

    var pane = null;      // holds HolyArrs, kept once opened so that it stays where you left it
    var openAt = null;    // the address the tab was opened on, while it is open
    var wasActive = null; // the classic tab that was lit before

    var style = document.createElement('style');
    style.textContent =
        '#holyarrs-pane{position:fixed;left:0;right:0;bottom:0;z-index:900;background:#101010}' +
        '#holyarrs-pane iframe{border:0;width:100%;height:100%;display:block}' +
        '#holyarrs-top{flex:none;background:none;border:0;color:inherit;font-family:inherit;font-size:.8125rem;font-weight:500;padding:6px 8px;border-radius:4px;cursor:pointer}' +
        '#holyarrs-top:hover,#holyarrs-top.on{background:rgba(255,255,255,.14)}';
    document.head.appendChild(style);

    function header() {
        return document.querySelector('header.MuiAppBar-root') || document.querySelector('.skinHeader');
    }

    function place() {
        var h = header();
        if (pane && h) pane.style.top = Math.max(0, Math.round(h.getBoundingClientRect().bottom)) + 'px';
    }

    function light() {
        var on = openAt !== null;
        var top = document.getElementById('holyarrs-top');
        if (top && top.classList.contains('on') !== on) top.classList.toggle('on', on);
        var tab = document.getElementById('holyarrs-tab');
        if (tab && tab.classList.contains('emby-tab-button-active') !== on) tab.classList.toggle('emby-tab-button-active', on);
    }

    function open() {
        if (openAt !== null) return;
        if (!pane) {
            pane = document.createElement('div');
            pane.id = 'holyarrs-pane';
            var frame = document.createElement('iframe');
            frame.src = '/holyarrs/';
            frame.title = 'HolyArrs';
            frame.allow = 'fullscreen; clipboard-write';
            pane.appendChild(frame);
            document.body.appendChild(pane);
        }
        // One step in the browser's history, so that Back closes the tab.
        history.pushState(history.state, '', location.href);
        openAt = location.href;
        wasActive = document.querySelector('.headerTabs .emby-tab-button-active');
        if (wasActive) wasActive.classList.remove('emby-tab-button-active');
        pane.style.display = '';
        place();
        light();
    }

    function close(stepBack) {
        if (openAt === null) return;
        openAt = null;
        pane.style.display = 'none';
        if (wasActive && wasActive.isConnected && !document.querySelector('.headerTabs .emby-tab-button-active:not(#holyarrs-tab)')) {
            wasActive.classList.add('emby-tab-button-active');
        }
        wasActive = null;
        light();
        if (stepBack) history.back();
    }

    // Jellyfin moves between its pages without the browser saying so.
    ['pushState', 'replaceState'].forEach(function (name) {
        var real = history[name];
        history[name] = function () {
            var r = real.apply(this, arguments);
            if (openAt !== null && location.href !== openAt) close(false);
            return r;
        };
    });
    window.addEventListener('popstate', function () { close(false); });
    window.addEventListener('hashchange', function () { close(false); });
    window.addEventListener('resize', place);

    // A press on the tab or link of the page that is already underneath.
    document.addEventListener('click', function (e) {
        if (openAt === null || !e.target.closest) return;
        if (e.target.closest('#holyarrs-tab, #holyarrs-top')) return;
        var home = e.target.closest('.headerTabs .emby-tab-button, .headerHomeButton');
        var link = e.target.closest('a[href]');
        if (home || (link && link.href === openAt) || (link && /#\/(home)?$/.test(link.href) && onHome())) close(true);
    }, true);

    function onHome() {
        return /^#?\/?(home)?(\?|$)/.test(location.hash);
    }

    function add() {
        var bar = document.querySelector('header.MuiAppBar-root .MuiToolbar-root');
        if (bar && !document.getElementById('holyarrs-top') && signedIn()) {
            var b = document.createElement('button');
            b.id = 'holyarrs-top';
            b.type = 'button';
            b.textContent = 'HolyArrs';
            b.addEventListener('click', open);
            // Dressed as the links beside it.
            var link = bar.querySelector('a.MuiButton-sizeMedium');
            if (link) b.className = link.className;
            bar.insertBefore(b, bar.children[1] || null);
        }
        var tabs = document.querySelector('.skinHeader .headerTabs .emby-tabs-slider');
        var mine = document.getElementById('holyarrs-tab');
        if (mine && !onHome()) {
            mine.remove();
        } else if (tabs && !mine && onHome() && tabs.querySelector('.emby-tab-button')) {
            var t = document.createElement('button');
            t.id = 'holyarrs-tab';
            t.type = 'button';
            t.className = 'emby-tab-button emby-button';
            t.innerHTML = '<div class="emby-button-foreground">HolyArrs</div>';
            // Jellyfin counts its own tabs by number: it isn't told about this one.
            t.addEventListener('click', function (e) { e.stopPropagation(); open(); });
            tabs.appendChild(t);
        }
        light();
        if (openAt !== null) place();
    }

    function signedIn() {
        return !!(window.ApiClient && window.ApiClient.getCurrentUserId && window.ApiClient.getCurrentUserId());
    }

    var waiting = false;
    function soon() {
        if (waiting) return;
        waiting = true;
        requestAnimationFrame(function () { waiting = false; add(); });
    }
    new MutationObserver(soon).observe(document.body, { childList: true, subtree: true });
    soon();
})();
