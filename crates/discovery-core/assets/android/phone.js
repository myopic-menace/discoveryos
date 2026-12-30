/* window.Phone: what a page made into an Android app can ask of the phone.
   The same words run in the app (PhoneShell is Calls.java) and in a browser
   while the page is tried out (PhoneShell is pretend.js). */
(() => {
  const shell = window.PhoneShell, key = '__PHONE_KEY__';
  if (!shell || window.Phone) return;
  let count = 0;
  const waiting = {};
  const ask = (name, ...args) => new Promise((ok, no) => {
    waiting[++count] = [ok, no];
    shell.call(key, count, name, JSON.stringify(args));
  });
  const tell = (name, ...args) => { shell.call(key, 0, name, JSON.stringify(args)); };
  const words = x => x == null ? '' : String(x);
  const show = e => console.error('Phone: ' + (e && e.message || e));

  // ---- files
  const base64 = blob => new Promise((ok, no) => {
    const f = new FileReader();
    f.onload = () => ok(String(f.result).split(',')[1] || '');
    f.onerror = () => no(f.error);
    f.readAsDataURL(blob);
  });
  const send = async (name, data, passing) => {
    const b = data instanceof Blob ? data : new Blob([data == null ? '' : data]);
    const id = await ask('keepStart', words(name) || 'file', b.type || '', !!passing);
    for (let i = 0; i < b.size; i += 600000) await ask('keepPart', id, await base64(b.slice(i, i + 600000)));
    return ask('keepEnd', id);
  };
  const idOf = f => words(f && typeof f === 'object' ? f.id : f);
  const got = async f => {
    const all = await ask('files');
    const id = idOf(f), one = all.find(x => x.id === id || x.url === id);
    if (!one) throw new Error('That file is not kept in the app any more.');
    return one;
  };
  const isFile = x => x && typeof x === 'object' && !(x instanceof Blob) && x.id;

  // ---- books
  const TAGS = 'p div span h1 h2 h3 h4 h5 h6 em strong b i u s sup sub br hr img a ul ol li dl dt dd blockquote pre code table thead tbody tfoot tr td th caption figure figcaption section article aside header footer nav small cite q ruby rt rp abbr mark'.split(' ');
  const KEEP = ['id', 'title', 'alt', 'colspan', 'rowspan', 'lang', 'dir'];
  const plain = s => words(s).replace(/&/g, '&amp;').replace(/</g, '&lt;');
  const inside = (f, path) => f.parts ? f.parts[path] || '' : f.url + '/in/' + path.split('/').map(encodeURIComponent).join('/');
  // "../images/a.png" as written in OEBPS/text/one.xhtml
  const from = (base, to) => {
    const out = base.split('/').slice(0, -1);
    let path = words(to).split('#')[0].split('?')[0];
    try { path = decodeURIComponent(path); } catch (e) { /* as it's written */ }
    if (!path) return base;
    for (const p of path.split('/')) if (p === '..') out.pop(); else if (p && p !== '.') out.push(p);
    return out.join('/');
  };
  const read = async url => {
    const r = await fetch(url);
    if (!r.ok) throw new Error('That part of the book could not be read.');
    const b = await r.arrayBuffer();
    try { return new TextDecoder('utf-8', { fatal: true }).decode(b); } catch (e) { return new TextDecoder('windows-1252').decode(b); }
  };
  const xml = t => new DOMParser().parseFromString(t, 'text/xml');
  // XHTML may close a tag at once (<title/>); read as HTML, that would swallow the rest.
  const page = t => new DOMParser().parseFromString(t.replace(/<(title|script|style|a|p|div|span|i|b|em|strong|h[1-6]|li|td|th|iframe|textarea)\b([^<>]*)\/>/gi, '<$1$2></$1>'), 'text/html');
  const tags = (d, name) => [...d.getElementsByTagNameNS('*', name)];
  // A book is somebody else's: only its words, headings, tables and pictures come through.
  const clean = (html, picture, link) => {
    const d = page(html);
    d.querySelectorAll('script,style,link,meta,title,iframe,object,embed,form,template,noscript,math,textarea,select,video,audio').forEach(e => e.remove());
    const make = n => {
      if (n.nodeType === 3) return document.createTextNode(n.data);
      if (n.nodeType !== 1) return null;
      const tag = n.localName.toLowerCase(), ref = n.getAttribute('src') || n.getAttribute('xlink:href') || n.getAttribute('href');
      const out = TAGS.includes(tag) ? document.createElement(tag) : tag === 'image' ? document.createElement('img') : document.createDocumentFragment();
      if (out.setAttribute) {
        for (const k of KEEP) if (n.hasAttribute(k)) out.setAttribute(k, n.getAttribute(k));
        if (out.localName === 'img') {
          const u = picture(words(ref));
          if (!u) return null;
          out.setAttribute('src', u);
          out.style.maxWidth = '100%';
        } else if (tag === 'a' && ref) link(out, ref);
      }
      n.childNodes.forEach(c => { const m = make(c); if (m) out.append(m); });
      return out;
    };
    const box = document.createElement('div');
    d.body.childNodes.forEach(c => { const m = make(c); if (m) box.append(m); });
    return box;
  };
  const epub = async f => {
    const main = tags(xml(await read(inside(f, 'META-INF/container.xml'))), 'rootfile')[0];
    if (!main) throw new Error('This book has no list of its parts.');
    const opf = main.getAttribute('full-path'), d = xml(await read(inside(f, opf)));
    const items = {};
    for (const i of tags(d, 'item')) items[i.getAttribute('id')] = { path: from(opf, i.getAttribute('href')), type: i.getAttribute('media-type') || '', props: ' ' + (i.getAttribute('properties') || '') + ' ' };
    const spine = tags(d, 'itemref').map(r => items[r.getAttribute('idref')]).filter(Boolean).map(i => i.path);
    if (!spine.length) throw new Error('This book has no chapters.');
    const names = {}, all = Object.values(items);
    const name = (base, ref, t) => { const p = from(base, ref); t = words(t).replace(/\s+/g, ' ').trim(); if (t && !names[p]) names[p] = t; };
    try {
      const nav = all.find(i => i.props.includes(' nav ')), ncx = all.find(i => i.type === 'application/x-dtbncx+xml');
      if (nav) tags(page(await read(inside(f, nav.path))), 'a').forEach(a => a.getAttribute('href') && name(nav.path, a.getAttribute('href'), a.textContent));
      if (ncx) tags(xml(await read(inside(f, ncx.path))), 'navPoint').forEach(p => { const c = tags(p, 'content')[0], t = tags(p, 'text')[0]; if (c && t) name(ncx.path, c.getAttribute('src'), t.textContent); });
    } catch (e) { /* no list of chapters: they get numbers */ }
    const old = tags(d, 'meta').find(m => m.getAttribute('name') === 'cover');
    const cover = all.find(i => i.props.includes(' cover-image ')) || (old && items[old.getAttribute('content')]);
    const text = n => { const t = tags(d, n)[0]; return t ? t.textContent.trim() : ''; };
    const box = async i => {
      const p = spine[i];
      if (!p) return document.createElement('div');
      return clean(await read(inside(f, p)), r => /^data:image\//.test(r) ? r : inside(f, from(p, r)), (a, r) => {
        if (/^https?:/i.test(r)) return a.setAttribute('href', r);
        const to = spine.indexOf(from(p, r)), at = r.split('#')[1] || '';
        if (to >= 0) a.dataset.part = to;
        if (at) a.dataset.at = at;
      });
    };
    return {
      kind: 'text', title: text('title') || f.name.replace(/\.\w+$/, ''), author: text('creator'), cover: cover && /image/.test(cover.type) ? inside(f, cover.path) : '',
      count: spine.length, parts: spine.map((p, i) => names[p] || 'Part ' + (i + 1)),
      html: async i => (await box(i)).innerHTML, text: async i => (await box(i)).textContent.replace(/\s+/g, ' ').trim(),
    };
  };
  const wordsOnly = async f => {
    const t = (await read(f.url)).replace(/\r\n?/g, '\n'), isPage = /html/.test(f.type) || /\.x?html?$/i.test(f.name);
    const parts = [];
    if (isPage) parts.push(['', clean(t, r => /^data:image\//.test(r) ? r : '', (a, r) => /^https?:/i.test(r) && a.setAttribute('href', r)).innerHTML]);
    else {
      let now = ['', []], size = 0;
      const done = () => { if (now[1].length || now[0]) parts.push([now[0], (now[0] ? '<h2>' + plain(now[0]) + '</h2>' : '') + now[1].map(p => '<p>' + plain(p).replace(/\n/g, '<br>') + '</p>').join('')]); };
      for (const p of t.split(/\n\s*\n/).map(p => p.trim()).filter(Boolean)) {
        const head = p.length < 80 && /^(#{1,3} |chapter\b|part\b|prologue\b|epilogue\b)/i.test(p);
        if (head || size > 20000) { done(); now = [head ? p.replace(/^#+ /, '') : '', []]; size = 0; }
        if (!head) { now[1].push(p); size += p.length; }
      }
      done();
    }
    if (!parts.length) parts.push(['', '']);
    return {
      kind: 'text', title: f.name.replace(/\.\w+$/, ''), author: '', cover: '', count: parts.length, parts: parts.map((p, i) => p[0] || 'Part ' + (i + 1)),
      html: async i => (parts[i] || ['', ''])[1], text: async i => { const d = new DOMParser().parseFromString((parts[i] || ['', ''])[1], 'text/html'); return d.body.textContent; },
    };
  };
  const pdf = async f => {
    const p = await ask('pdf', f.id);
    const picture = (i, width) => p.pictures ? p.pictures[i] || '' : f.url + '?page=' + i + '&w=' + Math.round(width || Math.min(innerWidth * devicePixelRatio, 2000));
    return { kind: 'pages', title: f.name.replace(/\.\w+$/, ''), author: '', cover: picture(0, 400), count: p.pages, parts: Array.from({ length: p.pages }, (_, i) => 'Page ' + (i + 1)), picture, text: i => ask('pdfText', f.id, i) };
  };

  // ---- the widget
  let filling = null, pressed = null;
  const presses = [];
  const refill = () => { if (filling) try { const w = typeof filling === 'function' ? filling() : filling; if (w) tell('widget', w); } catch (e) { show(e); } };
  const press = async () => {
    while (pressed && presses.length) {
      const id = presses.shift();
      if (id) try { await pressed(id); } catch (e) { show(e); }
      refill();
      tell('pressed');
    }
  };
  document.addEventListener('visibilitychange', () => { if (document.hidden && typeof filling === 'function') refill(); });

  // ---- what the phone says by itself
  const hears = { music: [], home: [], apps: [] };
  window.__phone = (id, ok, value) => {
    if (id) {
      const w = waiting[id];
      delete waiting[id];
      if (w) ok ? w[0](value) : w[1](new Error(value));
    } else if (ok === 'press') {
      presses.push(value);
      if (!pressed && !value) { presses.pop(); refill(); tell('pressed'); } else press();
    } else if (ok === 'download') {
      const a = [...document.querySelectorAll('a[download]')].find(x => x.href === value.url);
      fetch(value.url).then(r => r.blob()).then(b => Phone.saveFile(a && a.download || 'file', b)).catch(show);
    } else (hears[ok] || []).forEach(f => { try { f(value); } catch (e) { show(e); } });
  };
  const hear = (what, f) => { hears[what].push(f); };

  const song = s => {
    if (typeof s === 'string') s = { url: s };
    if (!s || !s.url) throw new Error('A song needs a url: give music.play the songs from Phone.songs() or files from Phone.pick("audio", true).');
    const full = u => u ? new URL(u, location.href).href : '';
    return { id: words(s.id), url: full(s.url), title: words(s.title || s.name || 'Unknown').replace(/\.(mp3|m4a|m4b|flac|ogg|opus|wav|aac)$/i, ''), artist: words(s.artist), album: words(s.album), cover: full(s.cover) };
  };
  const when = t => {
    const m = typeof t === 'string' && /^(\d{1,2}):(\d{2})$/.exec(t);
    if (!m) return +new Date(t) || 0;
    const d = new Date();
    d.setHours(+m[1], +m[2], 0, 0);
    if (d <= Date.now()) d.setDate(d.getDate() + 1);
    return +d;
  };

  window.Phone = {
    remind: (id, title, text, at, daily) => tell('remind', words(id), words(title), words(text), when(at), !!daily),
    cancelReminder: id => tell('cancelReminder', words(id)),
    vibrate: ms => tell('vibrate', +ms || 50),
    share: x => isFile(x) ? tell('shareFile', x.id) : x instanceof Blob ? send(x.name || 'file', x, true).then(f => tell('shareFile', f.id)).catch(show) : tell('share', words(x)),
    keepScreenOn: on => tell('keepScreenOn', !!on),
    saveFile: async (name, data) => ask('save', words(name), isFile(data) ? data.id : (await send(name, data, true)).id),

    pick: (kind, many) => ask('pick', words(kind || 'any'), !!many),
    photo: () => ask('photo'),
    files: () => ask('files'),
    keep: (name, data) => send(name, data),
    forget: f => ask('forget', idOf(f)),
    book: async f => {
      f = isFile(f) && f.url && f.name ? f : await got(f);
      const is = (type, end) => f.type === type || f.name.toLowerCase().endsWith(end);
      return is('application/pdf', '.pdf') ? pdf(f) : is('application/epub+zip', '.epub') ? epub(f) : wordsOnly(f);
    },

    songs: () => ask('songs'),
    music: {
      play: async (list, start, more) => ask('musicPlay', (Array.isArray(list) ? list : [list]).map(song), Math.max(0, Math.floor(+start || 0)), more || {}),
      pause: () => ask('music', 'pause'), resume: () => ask('music', 'resume'), next: () => ask('music', 'next'), previous: () => ask('music', 'previous'),
      seek: s => ask('music', 'seek', +s || 0), stop: () => ask('music', 'stop'), state: () => ask('music', 'state'), on: f => hear('music', f),
    },

    widget: w => { filling = w; refill(); },
    onWidget: f => { pressed = f; press(); },
    addWidget: () => ask('addWidget'),

    where: () => new Promise((ok, no) => navigator.geolocation.getCurrentPosition(p => ok({ lat: p.coords.latitude, lon: p.coords.longitude, accuracy: p.coords.accuracy, time: p.timestamp }), e => no(new Error(e.code === 1 ? "The person didn't allow the location." : "The place couldn't be found. Is location turned on?")), { enableHighAccuracy: true, timeout: 25000, maximumAge: 60000 })),
    steps: () => ask('steps'),
    health: (kind, days) => ask('health', words(kind), Math.max(1, Math.min(365, +days || 30))),

    apps: () => ask('apps'),
    openApp: a => ask('openApp', idOf(a)),
    appInfo: a => ask('appInfo', idOf(a)),
    becomeHome: () => ask('becomeHome'),
    isHome: () => ask('isHome'),
    onHome: f => hear('home', f),
    onApps: f => hear('apps', f),

    backup: () => ask('backup', JSON.stringify(Object.assign({}, localStorage))),
    restore: async () => {
      const t = await ask('restore');
      if (!t) return false;
      const d = JSON.parse(t);
      localStorage.clear();
      for (const k in d) localStorage.setItem(k, d[k]);
      location.reload();
      return true;
    },
  };
})();
