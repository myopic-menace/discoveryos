/* A made-up phone behind phone.js, so a page can be tried in a browser: it
   gives made-up files, songs, steps and apps, and remembers what it was asked.
   Phone.pretend.shown is the widget as the page last filled it in,
   Phone.pretend.press(id) presses a widget button, Phone.pretend.calls lists
   everything asked, and Phone.pretend.refuse(true) says no to every permission. */
(() => {
  if (window.PhoneShell || window.Phone) return;
  const files = [], calls = [], coming = {}, later = f => setTimeout(f, 0);
  let n = 0, no = false, shown = null, home = false, player = null;
  const music = { playing: false, index: 0, at: 0, length: 0, count: 0, id: '', title: '', artist: '', album: '' };
  const blob = (type, data) => URL.createObjectURL(new Blob([data], { type }));
  const canvas = (w, h, a, b, t) => {
    const c = document.createElement('canvas'), g = c.getContext('2d');
    c.width = w; c.height = h;
    if (g) { g.fillStyle = a; g.fillRect(0, 0, w, h); g.fillStyle = b; g.beginPath(); g.arc(w / 2, h / 2, w / 4, 0, 7); g.fill(); g.font = w / 12 + 'px sans-serif'; g.fillText(t, w / 12, h * 0.93); }
    return c.toDataURL('image/png');
  };
  const tone = hz => {
    const rate = 8000, len = rate * 3, d = new DataView(new ArrayBuffer(44 + len));
    const put = (at, s) => [...s].forEach((c, i) => d.setUint8(at + i, c.charCodeAt(0)));
    put(0, 'RIFF'); d.setUint32(4, 36 + len, true); put(8, 'WAVEfmt '); d.setUint32(16, 16, true); d.setUint16(20, 1, true); d.setUint16(22, 1, true);
    d.setUint32(24, rate, true); d.setUint32(28, rate, true); d.setUint16(32, 1, true); d.setUint16(34, 8, true); put(36, 'data'); d.setUint32(40, len, true);
    for (let i = 0; i < len; i++) d.setUint8(44 + i, 128 + 20 * Math.sin(i * hz * 2 * Math.PI / rate));
    return blob('audio/wav', d.buffer);
  };
  const add = f => { f = Object.assign({ id: 'f' + ++n, size: 1000, added: Date.now(), small: '' }, f); files.push(f); return f; };
  const samples = {
    photo: i => { const u = canvas(600, 800, ['#7fa7c9', '#c9a77f'][i % 2], '#fff', 'Photo ' + (i + 1)); return { name: 'photo-' + (i + 1) + '.png', type: 'image/png', url: u, small: u }; },
    video: () => ({ name: 'video.mp4', type: 'video/mp4', url: blob('video/mp4', '') }),
    audio: i => ({ name: 'Sample song ' + (i + 1) + '.wav', type: 'audio/wav', url: tone(330 + 110 * i), title: 'Sample song ' + (i + 1), artist: 'Sample artist', album: 'Sample album', seconds: 3, cover: '' }),
    book: i => {
      if (i % 2) return { name: 'A sample PDF.pdf', type: 'application/pdf', url: blob('application/pdf', '%PDF-1.4'), small: canvas(300, 400, '#fff', '#345', 'Page 1') };
      const page = (t, b) => '<html xmlns="http://www.w3.org/1999/xhtml"><head><title/></head><body><h1>' + t + '</h1>' + b + '</body></html>', many = Array(30).fill('<p>It was a quiet morning, and the kettle had only just begun to sing.</p>').join('');
      const parts = {
        'META-INF/container.xml': '<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/book.opf"/></rootfiles></container>',
        'OEBPS/book.opf': '<package xmlns="http://www.idpf.org/2007/opf" xmlns:dc="http://purl.org/dc/elements/1.1/"><metadata><dc:title>A Sample Book</dc:title><dc:creator>A. Writer</dc:creator></metadata><manifest><item id="n" href="nav.xhtml" properties="nav" media-type="application/xhtml+xml"/><item id="c" href="cover.png" properties="cover-image" media-type="image/png"/><item id="a" href="text/one.xhtml" media-type="application/xhtml+xml"/><item id="b" href="text/two.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/><itemref idref="b"/></spine></package>',
        'OEBPS/nav.xhtml': page('Contents', '<nav><ol><li><a href="text/one.xhtml">The kettle</a></li><li><a href="text/two.xhtml">The garden</a></li></ol></nav>'),
        'OEBPS/text/one.xhtml': page('The kettle', '<p><img src="../cover.png" alt="Cover"/></p>' + many),
        'OEBPS/text/two.xhtml': page('The garden', many + '<p><a href="one.xhtml">Back to the start</a></p>'),
      };
      for (const k in parts) parts[k] = blob('text/plain', parts[k]);
      parts['OEBPS/cover.png'] = canvas(300, 400, '#2F7D4F', '#fff', 'A Sample Book');
      return { name: 'A Sample Book.epub', type: 'application/epub+zip', url: blob('application/epub+zip', 'PK'), parts };
    },
    any: () => ({ name: 'notes.txt', type: 'text/plain', url: blob('text/plain', 'Chapter 1\n\nA sample text.\n\nWith a few lines.') }),
  };
  const day = i => { const d = new Date(); d.setDate(d.getDate() - i); return d.getFullYear() + '-' + String(d.getMonth() + 1).padStart(2, '0') + '-' + String(d.getDate()).padStart(2, '0'); };
  const say = (...a) => later(() => window.__phone && window.__phone(0, ...a));
  const allowed = () => { if (no) throw "The person didn't allow it. It can be turned on in the phone's settings for this app."; };
  const apps = ['Calendar', 'Camera', 'Clock', 'Maps', 'Messages', 'Music', 'Notes', 'Phone', 'Photos', 'Weather'].map((a, i) => ({ id: 'sample.' + a.toLowerCase() + '/.Main', name: a, icon: 'data:image/svg+xml,' + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"><rect width="96" height="96" rx="48" fill="hsl(' + i * 36 + ' 45% 45%)"/><circle cx="48" cy="48" r="20" fill="white"/></svg>') }));
  let queue = [];
  const load = (i, at) => {
    const s = queue[i];
    if (player) { player.onended = player.ontimeupdate = null; player.pause(); }
    Object.assign(music, { index: i, at, length: 3, count: queue.length, id: s.id, title: s.title, artist: s.artist, album: s.album });
    player = new Audio(s.url);
    player.ontimeupdate = () => { music.at = player.currentTime; music.length = player.duration || 3; say('music', { ...music }); };
    player.onended = () => { if (i + 1 < queue.length || music.repeat) load((i + 1) % queue.length, 0); else { music.playing = false; say('music', { ...music }); } };
    if (at) player.currentTime = at;
    music.playing = true;
    // A browser may refuse sound nobody pressed for: it counts as playing all the same.
    Promise.resolve(player.play()).catch(() => {});
    say('music', { ...music });
  };
  const does = {
    keepStart: (name, type, passing) => { const id = 'k' + ++n; coming[id] = { name, type, passing, data: [] }; return id; },
    keepPart: (id, b) => { coming[id].data.push(Uint8Array.from(atob(b), c => c.charCodeAt(0))); },
    keepEnd: id => { const c = coming[id], b = new Blob(c.data, { type: c.type || 'text/plain' }), u = URL.createObjectURL(b), f = { id, name: c.name, type: b.type, size: b.size, added: Date.now(), url: u, small: /^image/.test(b.type) ? u : '' }; if (!c.passing) files.push(f); return f; },
    save: () => true,
    pick: (kind, many) => { const make = samples[kind] || samples.any; return Array.from({ length: many ? 2 : 1 }, (_, i) => add(make(i))); },
    photo: () => add(samples.photo(files.length)),
    files: () => files.slice().reverse(),
    forget: id => { const i = files.findIndex(f => f.id === id); if (i >= 0) files.splice(i, 1); return i >= 0; },
    pdf: () => ({ pages: 4, width: 600, height: 800, pictures: [1, 2, 3, 4].map(i => canvas(600, 800, '#fff', '#dde', 'Page ' + i)) }),
    pdfText: (id, i) => 'The words of page ' + (i + 1) + '.',
    songs: () => { allowed(); return Array.from({ length: 6 }, (_, i) => ({ id: 's' + i, title: 'Sample song ' + (i + 1), artist: ['Ada Sample', 'The Examples'][i % 2], album: ['First', 'Second'][i % 2], track: i + 1, year: 2020, seconds: 3, added: Date.now() - i * 864e5, url: tone(300 + 50 * i), cover: i % 3 ? canvas(300, 300, ['#456', '#864'][i % 2], '#fff', 'Album') : '' })); },
    musicPlay: (list, i, more) => { queue = list; if (!list.length) throw 'There is nothing to play.'; music.repeat = !!more.repeat; load(Math.min(i, list.length - 1), +more.at || 0); return true; },
    music: (what, s) => {
      if (what === 'state') return { ...music };
      if (!player) return false;
      if (what === 'pause' || what === 'stop') { player.pause(); music.playing = false; }
      if (what === 'resume') { music.playing = true; Promise.resolve(player.play()).catch(() => {}); }
      if (what === 'next' && music.index + 1 < queue.length) load(music.index + 1, 0);
      if (what === 'previous') load(Math.max(0, music.index - 1), 0);
      if (what === 'seek') player.currentTime = music.at = s;
      say('music', { ...music });
      return true;
    },
    widget: w => { shown = w; },
    addWidget: () => true,
    steps: () => { allowed(); const days = Array.from({ length: 30 }, (_, i) => ({ date: day(29 - i), steps: i === 29 ? 4210 : 3000 + (i * 1237) % 9000 })); return { today: 4210, days }; },
    health: (kind, days) => { allowed(); const base = { steps: 6000, sleep: 7.2, weight: 80, heart: 68 }[kind]; if (!base) throw 'health knows steps, sleep, weight and heart.'; return Array.from({ length: days }, (_, i) => ({ date: day(days - 1 - i), value: Math.round(base * (1 + 0.08 * Math.sin(i)) * 10) / 10 })); },
    apps: () => apps,
    openApp: id => { if (!apps.some(a => a.id === id)) throw 'That app is not on the phone.'; return true; },
    appInfo: () => true,
    becomeHome: () => home = true,
    isHome: () => home,
    backup: () => true,
    restore: () => null,
  };
  window.PhoneShell = {
    call(key, id, name, args) {
      args = JSON.parse(args);
      calls.push([name, ...args]);
      later(() => {
        try { const v = does[name] ? does[name](...args) : null; if (id) window.__phone(id, true, v === undefined ? null : v); } catch (e) { if (id) window.__phone(id, false, String(e && e.message || e)); }
      });
    },
  };
  const here = { coords: { latitude: 40.4406, longitude: -79.9959, accuracy: 12, altitude: null, altitudeAccuracy: null, heading: null, speed: null }, timestamp: Date.now() };
  const place = (ok, bad) => { later(() => no ? bad && bad({ code: 1, message: 'refused' }) : ok(here)); return 1; };
  try { Object.defineProperty(navigator, 'geolocation', { configurable: true, value: { getCurrentPosition: place, watchPosition: place, clearWatch() {} } }); } catch (e) { /* the browser's own then */ }
  const pretend = { calls, get shown() { return shown; }, press: id => say('press', id), refuse: on => { no = on !== false; }, home: () => say('home') };
  let phone;
  Object.defineProperty(window, 'Phone', { configurable: true, get: () => phone, set: p => { phone = Object.assign(p, { pretend }); } });
})();
