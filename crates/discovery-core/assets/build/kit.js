'use strict';
// The parts every app made by Local AI starts with. Each one is a property of
// window that may be replaced, so an app's own name for something never clashes.
(() => {
  const K = window, D = document;
  // A browser writes "null" on the screen for nothing, and [object ...] for a list.
  for (const n of ['append', 'prepend', 'replaceChildren']) { const own = Element.prototype[n]; Element.prototype[n] = function (...kids) { return own.apply(this, kids.flat(9).filter(k => k !== null && k !== undefined && k !== false && k !== true)); }; }
  const put = (e, kids) => { for (const k of kids.flat(9)) if (k !== null && k !== undefined && k !== false && k !== true) e.append(k instanceof Node ? k : String(k)); return e; };
  const h = (tag, props, ...kids) => {
    const e = D.createElement(tag);
    if (props !== null && props !== undefined && (typeof props !== 'object' || props instanceof Node || Array.isArray(props))) { kids.unshift(props); props = null; }
    for (const [k, v] of Object.entries(props || {})) {
      if (v === null || v === undefined || v === false) continue;
      if (k.startsWith('on') && typeof v === 'function') e.addEventListener(k.slice(2).toLowerCase(), v);
      else if (k === 'class' || k === 'className') e.className = v;
      else if (k === 'style' && typeof v === 'object') for (const [a, b] of Object.entries(v)) a.startsWith('--') ? e.style.setProperty(a, b) : e.style[a] = b;
      else if (k === 'html') e.innerHTML = v;
      else if (k === 'text') e.textContent = v;
      else if (k === 'value' || k === 'checked' || k === 'selected' || k === 'disabled') e[k] = v;
      else if (k === 'dataset') Object.assign(e.dataset, v);
      else e.setAttribute(k, v === true ? '' : v);
    }
    put(e, kids);
    if (tag === 'select' && props && props.value !== undefined) e.value = props.value;
    return e;
  };

  // ---- pictures for buttons
  const I = {
    home: 'M3 11l9-8 9 8v9a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1z', add: 'M12 5v14M5 12h14', back: 'M15 5l-7 7 7 7', next: 'M9 5l7 7-7 7', down: 'M6 9l6 6 6-6', close: 'M6 6l12 12M18 6L6 18', check: 'M5 13l4 4L19 7',
    list: 'M8 6h13M8 12h13M8 18h13M3.5 6h.01M3.5 12h.01M3.5 18h.01', chart: 'M4 20V10M10 20V4M16 20v-7M22 20H2', calendar: 'M4 6h16v15H4zM4 11h16M8 3v5M16 3v5', clock: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 7v5l3 2',
    settings: 'M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM12 2v3M12 19v3M2 12h3M19 12h3M5 5l2 2M17 17l2 2M5 19l2-2M17 7l2-2', search: 'M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM16 16l5 5', edit: 'M4 20l1-5L16 4l4 4L9 19z', trash: 'M4 7h16M9 7V4h6v3M6 7l1 14h10l1-14',
    heart: 'M12 20S4 15 4 9a4 4 0 0 1 8-1 4 4 0 0 1 8 1c0 6-8 11-8 11z', star: 'M12 3l2.8 5.8 6.2.9-4.5 4.4 1 6.3L12 17.5 6.500 20.400l1-6.300L3 9.700l6.200-.9z', book: 'M5 4h13a1 1 0 0 1 1 1v15H6a2 2 0 0 1-2-2V5a1 1 0 0 1 1-1zM4 18a2 2 0 0 1 2-2h13', music: 'M9 18V5l11-2v13M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0zM20 16a3 3 0 1 1-6 0 3 3 0 0 1 6 0z',
    play: 'M7 4l13 8-13 8z', pause: 'M8 5v14M16 5v14', forward: 'M5 5l9 7-9 7zM18 5v14', rewind: 'M19 5l-9 7 9 7zM6 5v14', photo: 'M4 5h16v14H4zM4 16l5-5 4 4 3-3 4 4M15 9h.01', folder: 'M3 6h7l2 2h9v11H3z', file: 'M6 3h8l4 4v14H6zM14 3v5h4', download: 'M12 4v11M7 11l5 5 5-5M4 20h16', upload: 'M12 16V5M7 9l5-5 5 5M4 20h16',
    bell: 'M6 16V11a6 6 0 0 1 12 0v5l2 2H4zM10 21h4', person: 'M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM4 21c0-4 4-6 8-6s8 2 8 6', people: 'M9 5a3.500 3.500 0 1 0 0 7 3.500 3.500 0 0 0 0-7zM2 20c0-4 3-6 7-6s7 2 7 6M16 5a3.500 3.500 0 0 1 0 7M18 14c3 .5 4 3 4 6', grid: 'M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z', more: 'M12 5h.01M12 12h.01M12 19h.01',
    drop: 'M12 3s7 8 7 12a7 7 0 0 1-14 0c0-4 7-12 7-12z', food: 'M6 3v8a2 2 0 0 0 4 0V3M8 13v8M17 3c-2 1-3 4-3 7h3zM17 3v18', walk: 'M13 4h.01M10 21l2-6-2-3 1-5 4 3 3 1M8 12l1-4 2-1M12 15l3 2 1 4', sun: 'M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM12 2v2M12 20v2M2 12h2M20 12h2M5 5l1 1M18 18l1 1M5 19l1-1M18 6l1-1', moon: 'M20 14A8 8 0 0 1 10 4a8 8 0 1 0 10 10z', money: 'M3 6h18v12H3zM12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z', pin: 'M12 21s-7-6-7-11a7 7 0 0 1 14 0c0 5-7 11-7 11zM12 8a2 2 0 1 0 0 4 2 2 0 0 0 0-4z', undo: 'M8 5L4 9l4 4M4 9h10a6 6 0 0 1 0 12h-4', phone: 'M7 2h10v20H7zM11 19h2', tag: 'M3 3h9l9 9-9 9-9-9zM8 8h.01', help: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM9.500 9.500a2.500 2.500 0 1 1 3.500 2.300c-.8.4-1 1-1 1.700M12 17h.01',
    shuffle: 'M3 7h3c4 0 6 10 10 10h5M3 17h3c1.500 0 2.700-1.400 3.800-3.200M13 9.500C14 8 15 7 16 7h5M18 4l3 3-3 3M18 14l3 3-3 3', repeat: 'M4 11V9a3 3 0 0 1 3-3h13M17 3l3 3-3 3M20 13v2a3 3 0 0 1-3 3H4M7 21l-3-3 3-3', refresh: 'M19.500 14A8 8 0 1 1 18 6.700M19 3v5h-5', stop: 'M6 6h12v12H6z', volume: 'M4 9h4l5-4v14l-5-4H4zM16.500 9a4 4 0 0 1 0 6M19 6.500a8 8 0 0 1 0 11', mute: 'M4 9h4l5-4v14l-5-4H4zM17 10l4 4M21 10l-4 4',
    minus: 'M5 12h14', lock: 'M6 11h12v10H6zM8 11V8a4 4 0 0 1 8 0v3', eye: 'M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z', filter: 'M3 5h18l-7 8v6l-4-2v-4z', sort: 'M7 4v16M4 17l3 3 3-3M17 20V4M14 7l3-3 3 3', share: 'M12 15V4M8 8l4-4 4 4M5 12v8h14v-8', copy: 'M9 9h11v11H9zM5 15H4V4h11v1', link: 'M10 14a4 4 0 0 0 6 0l3-3a4 4 0 0 0-6-6l-1 1M14 10a4 4 0 0 0-6 0l-3 3a4 4 0 0 0 6 6l1-1', info: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 11v5M12 8h.01', warning: 'M12 4l9 16H3zM12 10v4M12 17h.01', camera: 'M4 7h4l2-3h4l2 3h4v12H4zM12 10a3 3 0 1 0 0 6 3 3 0 0 0 0-6z', mic: 'M12 3a3 3 0 0 0-3 3v5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM5 11a7 7 0 0 0 14 0M12 18v3', send: 'M4 12l16-8-6 16-3-7z', globe: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3 12h18M12 3c4 5 4 13 0 18M12 3c-4 5-4 13 0 18',
  };
  // The same pictures by other names they are asked for.
  const ALSO = { plus: 'add', delete: 'trash', remove: 'trash', bin: 'trash', pencil: 'edit', user: 'person', artist: 'person', users: 'people', group: 'people', location: 'pin', map: 'pin', image: 'photo', note: 'file', document: 'file', album: 'folder', save: 'download', notification: 'bell', favorite: 'heart', like: 'heart', cog: 'settings', gear: 'settings', tick: 'check', done: 'check', loop: 'repeat', skip: 'forward', previous: 'rewind', prev: 'rewind', water: 'drop', run: 'walk', steps: 'walk', reset: 'refresh', sync: 'refresh', restart: 'refresh', speaker: 'volume', sound: 'volume', history: 'clock', time: 'clock', timer: 'clock', stats: 'chart', menu: 'more', question: 'help', theme: 'moon', call: 'phone', label: 'tag', web: 'globe' };
  // Asked for, but not there: the self-test tells.
  const missing = window.noPicture = new Set();
  const icon = name => { const s = D.createElementNS('http://www.w3.org/2000/svg', 'svg'), p = D.createElementNS('http://www.w3.org/2000/svg', 'path'); s.setAttribute('viewBox', '0 0 24 24'); s.setAttribute('class', 'icon'); s.setAttribute('aria-hidden', 'true'); const d = Object.hasOwn(I, name) ? I[name] : Object.hasOwn(ALSO, name) ? I[ALSO[name]] : ''; if (!d) missing.add(String(name)); p.setAttribute('d', d || I.grid); s.append(p); return s; };

  // ---- what is kept
  // Pages opened from a folder can share one store in a browser, so each app
  // keeps its things under its own name.
  const OWN = K.APP_ID ? K.APP_ID + ':' : '', PRE = 'app:' + OWN;
  const stored = (key, fallback) => {
    try {
      const v = localStorage.getItem(PRE + key);
      if (v !== null) return JSON.parse(v);
      // A list that starts with a few things is kept at once: with id() in it each reading would give them new ones, and a tick would find none of them.
      if (Array.isArray(fallback) && fallback.some(x => x && x.id)) localStorage.setItem(PRE + key, JSON.stringify(fallback));
    } catch { /* then as if nothing was kept */ }
    return structuredClone(fallback);
  };
  let saves = 0, draws = 0, drawn = 0;
  // One list saved over something with several lists in it: the rest is gone, and every screen breaks somewhere else.
  const shape = {}; let lost = '';
  const parts = v => v && typeof v === 'object' && !Array.isArray(v) && Object.values(v).some(Array.isArray) ? Object.keys(v) : null;
  // The lines of the page that led here: the builder says which of the app's it is.
  const at = () => ' @at[' + String(new Error().stack).split('\n').map(l => l.match(/:(\d+):\d+\)?$/)).filter(Boolean).map(m => m[1]).join(' ') + ']';
  const gives = (key, was, saved) => { lost = `save('${key}', …) was given a list, and what is kept there is an object with ${was.join(', ')}: all of that is gone then. Save the whole: save('${key}', { ...load('${key}', {}), ${was[0]}: the new list })`; if (saved && K.TRYING) lost += at(); };
  // What is kept lacks a list the app starts with (nothing saved yet and load(key, {}), or a list that came with a later piece): it gets that list, as it starts.
  const starts = {};
  // While it is tried out: which id goes with which name.
  const named = new Map(), know = v => { for (const l of Array.isArray(v) ? [v] : v && typeof v === 'object' ? Object.values(v).filter(Array.isArray) : []) for (const x of l) if (x && x.id !== undefined && (x.name || x.title)) named.set(String(x.name || x.title), String(x.id)); };
  const load = (key, fallback) => { const v = stored(key, fallback); if (parts(fallback)) starts[key] = { ...starts[key], ...fallback }; if (starts[key] && v && typeof v === 'object' && !Array.isArray(v)) for (const k of Object.keys(starts[key])) if (!(k in v) && Array.isArray(starts[key][k])) v[k] = structuredClone(starts[key][k]); shape[key] = parts(v); if (!lost && Array.isArray(v) && parts(fallback)) gives(key, parts(fallback)); if (K.TRYING) know(v); return v; };
  const save = (key, value) => { saves++; if (shape[key] && Array.isArray(value)) gives(key, shape[key], true); try { localStorage.setItem(PRE + key, JSON.stringify(value)); return value; } catch { toast('There is no room left to save this.'); return value; } };
  const db = () => new Promise((yes, no) => { const r = indexedDB.open(OWN + 'files', 1); r.onupgradeneeded = () => r.result.createObjectStore('files', { keyPath: 'id' }); r.onsuccess = () => yes(r.result); r.onerror = () => no(r.error); });
  const inDb = async (mode, f) => { const d = await db(); try { return await new Promise((yes, no) => { const t = d.transaction('files', mode), r = f(t.objectStore('files')); t.oncomplete = () => yes(r && r.result); t.onerror = t.onabort = () => no(t.error); }); } finally { d.close(); } };
  const id = () => Date.now().toString(36) + Math.random().toString(36).slice(2, 7);
  const keepFile = async (file, info) => { const f = { id: id(), name: file.name || 'file', type: file.type || '', size: file.size || 0, added: Date.now(), ...(info || {}), blob: file }; await inDb('readwrite', s => s.put(f)); const { blob, ...rest } = f; return rest; };
  const keptFiles = async () => (await inDb('readonly', s => s.getAll())).map(({ blob, ...rest }) => rest).sort((a, b) => b.added - a.added);
  const fileBlob = async i => ((await inDb('readonly', s => s.get(i))) || {}).blob || null;
  const urls = new Map();
  const fileUrl = async i => { if (!urls.has(i)) { const b = await fileBlob(i); if (!b) return ''; urls.set(i, URL.createObjectURL(b)); } return urls.get(i); };
  const forgetFile = async i => { if (urls.has(i)) { URL.revokeObjectURL(urls.get(i)); urls.delete(i); } await inDb('readwrite', s => s.delete(i)); };
  const pickFiles = (accept, many) => new Promise(yes => { const i = h('input', { type: 'file', accept: accept || null, multiple: !!many, style: { display: 'none' } }); i.onchange = () => { yes([...i.files]); i.remove(); }; i.oncancel = () => { yes([]); i.remove(); }; D.body.append(i); i.click(); });
  const saveAs = (name, content) => {
    if (K.Phone && K.Phone.saveFile) return K.Phone.saveFile(name, content);
    const u = URL.createObjectURL(content instanceof Blob ? content : new Blob([content], { type: 'text/plain' })), a = h('a', { href: u, download: name }); D.body.append(a); a.click(); a.remove(); setTimeout(() => URL.revokeObjectURL(u), 9000);
  };

  // ---- small parts
  const button = (text, onclick, look, pic) => h('button', { type: 'button', class: 'btn ' + (look || ''), onclick }, pic ? icon(pic) : null, text);
  const iconButton = (pic, label, onclick) => h('button', { type: 'button', class: 'round', 'aria-label': label, title: label, dataset: { sign: pic }, onclick: e => { e.stopPropagation(); onclick(e); } }, icon(pic));
  const buttons = (...b) => h('div', { class: 'buttons' }, ...b);
  const card = (title, ...kids) => {
    const c = h('section', { class: 'card' }, title ? h('h2', null, title) : null, ...kids);
    // A chart named like its card doesn't say its name twice.
    for (const f of c.querySelectorAll('.drawn figcaption')) if (f.textContent === title) f.remove();
    return c;
  };
  // ---- quiet by itself: one line for each thing, rare things behind three dots or in a line that opens.
  // A small window by the button it came from; on a phone it stands in the middle.
  const near = (b, kids) => { const d = dialog(h('div', { class: 'in' }, kids)); d.classList.add('near'); const r = b.getBoundingClientRect(), w = d.getBoundingClientRect(); if (K.innerWidth > 720) Object.assign(d.style, { margin: 0, left: Math.max(14, Math.min(r.right - w.width, K.innerWidth - w.width - 14)) + 'px', top: Math.max(14, Math.min(r.bottom + 6, K.innerHeight - w.height - 14)) + 'px' }); return d; };
  const LAST = /^(delete|remove|reset|clear)\b/i;
  // One of the things behind the dots: [words, what it does], { title, onclick } or a button.
  const way = w => { if (!w) return null; if (w instanceof Element) return [w.getAttribute('aria-label') || w.textContent.trim(), () => w.click()]; if (Array.isArray(w)) return [String(w[0]), w[1]]; return [String(w.title ?? w.label ?? w.text ?? w.name), w.onclick ?? w.run ?? w.action]; };
  const menu = (ways, label) => {
    const b = iconButton('more', label || 'More', () => { const d = near(b, b.ways.map(([t, f]) => h('button', { type: 'button', class: 'way' + (LAST.test(t) ? ' last' : ''), onclick: e => { d.close(); then(() => f(e)); } }, t))); });
    b.classList.add('dots', 'more'); b.ways = [ways].flat().length && !Array.isArray(ways[0]) && typeof ways[0] === 'string' ? [way(ways)] : ways.map(way).filter(Boolean); return b;
  };
  const info = (text, label) => { const b = iconButton('info', label || 'What this is', () => { const d = near(b, [h('p', null, text), buttons(button('OK', () => d.close(), 'quiet'))]); }); b.classList.add('why'); return b; };
  // What is unfolded stays so while the app is open.
  const unfolded = new Set();
  const fold = (title, value, ...kids) => {
    if (typeof value === 'function' || value instanceof Node || Array.isArray(value)) { kids.unshift(value); value = null; }
    const key = now + '|' + title, e = h('div', { class: 'fold' }), body = h('div', { class: 'inside' });
    const head = h('button', { type: 'button', class: 'item tap', onclick: () => { unfolded.has(key) ? unfolded.delete(key) : unfolded.add(key); show(); } }, h('div', { class: 'words' }, h('div', null, title)), value === null || value === undefined || value === '' ? null : h('div', { class: 'value' }, value), icon('down'));
    const show = () => { const on = unfolded.has(key); head.setAttribute('aria-expanded', String(on)); body.hidden = !on; body.replaceChildren(...(on ? [kids.map(k => typeof k === 'function' ? k(body) : k).filter(k => k !== body && typeof k !== 'number')] : [])); };
    e.append(head, body); show(); return e;
  };
  // Rare things: they don't need a button of their own on every line.
  const RARE = /^(edit|change|rename|delete|remove|duplicate|copy|share|export|archive|move|undo)\b/i;
  const row = o => {
    if (o.open) return fold(o.title, o.value ?? o.detail, ...[o.open].flat());
    let right = [o.right].flat(9).filter(x => x !== null && x !== undefined && x !== false && x !== true);
    right = right.flatMap(x => x instanceof Element && x.className === 'buttons' ? [...x.children] : [x]);
    const isButton = x => x instanceof Element && x.matches('button:not(.dots)'), rare = x => isButton(x) && !x.disabled && RARE.test(x.getAttribute('aria-label') || x.textContent.trim());
    let more = o.more ? menu(o.more, 'More for ' + String(o.title instanceof Node ? o.title.textContent : o.title)) : null;
    if (right.filter(isButton).length + (more ? 1 : 0) > 1 && right.some(rare)) { const l = right.filter(rare); right = right.filter(x => !rare(x)); more = more || menu(l, 'More for ' + String(o.title instanceof Node ? o.title.textContent : o.title)); if (o.more) more.ways.push(...l.map(way)); }
    // A switch written like a box of a form: { name, on, onchange }.
    if (o.onswitch && typeof o.onswitch === 'object') { const w = o.onswitch; o = { ...o, on: w.on ?? w.checked ?? w.value ?? o.on, onswitch: w.onchange || w.onclick || w.onswitch || w.fn || (() => {}), named: w.label || w.name }; }
    const flip = o.onswitch ? h('input', { type: 'checkbox', role: 'switch', class: 'flip', 'aria-label': String(o.named || o.title), checked: !!o.on, onclick: e => e.stopPropagation(), onchange: e => o.onswitch(e.target.checked) }) : null;
    // A press on the line; one on a button in it is that button's alone.
    const press = o.onclick || (flip ? () => flip.click() : null);
    if (o.info) right.push(info(o.info, 'About ' + o.title)); if (more) right.push(more); if (flip) right.push(flip);
    const e = h('div', { class: 'item' + (press ? ' tap' : ''), ...(press ? { role: flip ? null : 'button', tabindex: flip ? null : 0, onclick: x => { const b = x.target.closest('button,a,input,select,label'); if (!b || b === e || !e.contains(b)) press(x); }, onkeydown: k => { if ((k.key === 'Enter' || k.key === ' ') && k.target === e) { k.preventDefault(); press(k); } } } : {}) }, o.left ? h('div', { class: 'left' }, o.left) : null, h('div', { class: 'words' }, h('div', null, o.title), o.detail ? h('div', { class: 'soft' }, o.detail) : null), o.value === undefined || o.value === null || o.value === '' ? null : h('div', { class: 'value' + (o.late ? ' late' : '') }, o.value), right.length ? h('div', { class: 'right' }, right) : null); return e;
  };
  // Where every line's second half is short, it stands beside the name instead of under it.
  const list = (items, draw) => { const all = items.map((x, i) => { const r = draw ? draw(x, i) : x; return r instanceof Node ? r : typeof r === 'object' && r ? r : { title: String(r) }; }); const one = all.every(r => r instanceof Node || !r.detail || (typeof r.detail !== 'object' && String(r.detail).length <= 28 && (r.value ?? '') === '')); return h('div', { class: 'list' + (one ? ' one' : '') }, all.map(r => r instanceof Node ? r : row(r))); };
  const steps = (title, before, after) => h('div', { class: 'steps' }, iconButton('back', 'Previous', before), h('div', null, title), iconButton('next', 'Next', after));
  const empty = (text, act, pic) => h('div', { class: 'empty' }, icon(pic || 'list'), h('p', null, text), act || null);
  const stat = (number, label) => h('div', { class: 'stat' }, h('b', null, number), h('span', { class: 'soft' }, label));
  const stats = (...s) => h('div', { class: 'stats' }, ...s);
  const grid = (...s) => h('div', { class: 'grid' }, ...s);
  const progress = (now, most) => h('div', { class: 'progress', role: 'progressbar', 'aria-valuenow': now, 'aria-valuemax': most }, h('i', { style: { width: Math.max(0, Math.min(100, most ? 100 * now / most : 0)) + '%' } }));
  // One of several to choose from: a word, [value, words] or { value, label }.
  const choice = o => { if (Array.isArray(o)) return o; if (!o || typeof o !== 'object') return [o, o]; const v = o.value ?? o.id ?? o.name ?? o.label; return [v, o.label ?? o.title ?? o.text ?? o.name ?? v]; };
  const chips = (choices, chosen, onpick) => h('div', { class: 'chips' }, choices.map(c => { const [v, t] = choice(c); return h('button', { type: 'button', class: 'chip', 'aria-pressed': String(v === chosen), onclick: () => onpick(v) }, t); }));
  const checkbox = (label, on, onchange) => h('label', { class: 'check' }, h('input', { type: 'checkbox', checked: !!on, onchange: e => onchange(e.target.checked) }), label);
  const chart = o => {
    const pts = (o.points || []).filter(p => p.value !== null && p.value !== undefined && p.value !== '' && Number.isFinite(+p.value)), W = K.innerWidth && K.innerWidth < 560 ? 360 : 640, H = o.height || 220, L = 44, B = 26, T = 12, R = 12;
    if (!pts.length) return empty(o.empty || 'Nothing to show yet.', null, 'chart');
    const line = o.type !== 'bar', vs = pts.map(p => +p.value).concat(Number.isFinite(o.goal) ? [o.goal] : []);
    let hi = Math.max(...vs), lo = line ? Math.min(...vs) : Math.min(0, ...vs); if (hi === lo) { hi += 1; if (line) lo -= 1; }
    // Round numbers along the side, and never below nothing when nothing is.
    const least = Math.min(...vs), rough = (hi - lo) / 3, ten = 10 ** Math.floor(Math.log10(rough)), step = [1, 2, 2.5, 5, 10].map(m => m * ten).find(m => m >= rough && (m >= 1 ? m % 1 === 0 : true)) || 10 * ten;
    lo = Math.floor(lo / step + 1e-9) * step; hi = Math.ceil(hi / step - 1e-9) * step; if (least >= 0) lo = Math.max(0, lo);
    const x = i => line ? L + (pts.length === 1 ? (W - L - R) / 2 : i * (W - L - R) / (pts.length - 1)) : L + (i + .5) * (W - L - R) / pts.length, y = v => T + (hi - v) * (H - T - B) / (hi - lo), n = v => Math.abs(v) >= 100 ? Math.round(v) : +v.toFixed(step < .1 ? 2 : 1), q = s => String(s).replace(/[&<>"]/g, c => '&#' + c.charCodeAt(0) + ';');
    let s = ''; for (let k = 0; lo + k * step <= hi + step / 1e6; k++) { const v = lo + k * step; s += `<line x1="${L}" x2="${W - R}" y1="${y(v)}" y2="${y(v)}" stroke="var(--line)"/><text x="${L - 8}" y="${y(v) + 4}" text-anchor="end">${n(v)}</text>`; }
    if (Number.isFinite(o.goal)) s += `<line x1="${L}" x2="${W - R}" y1="${y(o.goal)}" y2="${y(o.goal)}" stroke="var(--good)" stroke-width="2" stroke-dasharray="6 5"/>`;
    if (line) s += `<polyline fill="none" stroke="var(--mark)" stroke-width="2.500" stroke-linejoin="round" points="${pts.map((p, i) => x(i) + ',' + y(+p.value)).join(' ')}"/>` + pts.map((p, i) => `<circle cx="${x(i)}" cy="${y(+p.value)}" r="${pts.length > 40 ? 2 : 4}" fill="var(--mark)"><title>${q(p.label)}: ${n(+p.value)}${q(o.unit || '')}</title></circle>`).join('');
    else { const w = Math.min(46, (W - L - R) / pts.length * .7); s += pts.map((p, i) => `<rect x="${x(i) - w / 2}" y="${Math.min(y(0), y(+p.value))}" width="${w}" height="${Math.abs(y(0) - y(+p.value))}" rx="4" fill="var(--mark)"><title>${q(p.label)}: ${n(+p.value)}${q(o.unit || '')}</title></rect>`).join(''); }
    const each = Math.ceil(pts.length / Math.max(1, Math.min(8, Math.floor((W - L - R) / (Math.max(...pts.map(p => String(p.label ?? '').length)) * 7 + 10))))); s += pts.map((p, i) => i % each ? '' : `<text x="${x(i)}" y="${H - 6}" text-anchor="middle">${q(p.label)}</text>`).join('');
    const drawn = h('div', { html: `<svg class="chart" viewBox="0 0 ${W} ${H}" role="img" aria-label="${q(o.title || 'Chart')}">${s}</svg>` }).firstChild;
    // Its name is seen too (card() leaves it out where it says the same).
    return o.title ? h('figure', { class: 'drawn', style: { margin: 0 } }, h('figcaption', { class: 'soft' }, o.title), drawn) : drawn;
  };

  // ---- days, as 'YYYY-MM-DD'
  const two = n => String(n).padStart(2, '0'), ymd = d => d.getFullYear() + '-' + two(d.getMonth() + 1) + '-' + two(d.getDate()), asDate = d => d instanceof Date ? new Date(d) : typeof d === 'number' ? new Date(d) : /^\d{4}-\d\d-\d\d$/.test(d) ? new Date(d + 'T12:00:00') : new Date(d);
  const today = () => ymd(new Date()), addDays = (d, n) => { const x = asDate(d); x.setDate(x.getDate() + n); return ymd(x); }, daysBetween = (a, b) => Math.round((asDate(ymd(asDate(b))) - asDate(ymd(asDate(a)))) / 864e5);
  const niceDate = d => { const x = asDate(d); if (isNaN(x)) return ''; const n = daysBetween(today(), ymd(x)); return n === 0 ? 'Today' : n === -1 ? 'Yesterday' : n === 1 ? 'Tomorrow' : x.toLocaleDateString(undefined, { weekday: 'short', month: 'short', day: 'numeric', ...(Math.abs(n) > 180 && x.getFullYear() !== new Date().getFullYear() ? { year: 'numeric' } : {}) }); };
  const niceTime = d => asDate(d).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
  const weekOf = (day = today()) => { const from = addDays(day, -((new Date(day + 'T12:00:00').getDay() + 6) % 7)); return Array.from({ length: 7 }, (_, i) => addDays(from, i)); };
  const lastDays = n => Array.from({ length: n }, (_, i) => addDays(today(), i - n + 1));
  const mmss = s => { s = Math.max(0, Math.floor(s || 0)); const m = Math.floor(s / 60); return m >= 60 ? Math.floor(m / 60) + ':' + two(m % 60) + ':' + two(s % 60) : m + ':' + two(s % 60); };

  // ---- questions and notes
  const dialog = (...kids) => { const d = h('dialog', null, ...kids); d.addEventListener('close', () => d.remove()); let out = false;
    // A press beside it closes it, but not one on its edge, nor a mouse let go
    // out there while choosing words: what was typed would be gone.
    const beside = e => { const b = d.getBoundingClientRect(); return e.target === d && (e.clientX < b.left || e.clientX > b.right || e.clientY < b.top || e.clientY > b.bottom); };
    d.addEventListener('pointerdown', e => { out = beside(e); }); d.addEventListener('click', e => { if (out && beside(e) && !d.typed) d.close(); out = false; }); D.body.append(d); d.showModal(); return d; };
  // Something was changed in a window or taken back, and the screen still shows it as it was: drawn again.
  const then = f => { const s = saves, n = draws, look = () => { if (saves !== s && draws === n) redraw(); }, r = f(); r instanceof Promise ? r.then(look) : look(); };
  // The same for a button on a line of a list, unless something is being typed or played there.
  for (const kind of ['click', 'change']) K.addEventListener(kind, e => {
    const s = saves, n = draws, at = D.getElementById('screen'); if (!at || !e.target.closest?.('#screen .list')) return;
    setTimeout(() => { if (saves !== s && draws === n && at.isConnected && !at.querySelector('input:not([type=checkbox]),select,textarea,canvas,audio,video')) redraw(); });
  }, true);
  let gone; const toast = (text, undo) => { clearTimeout(gone); D.getElementById('toast')?.remove(); const t = h('div', { id: 'toast', role: 'status' }, text, undo ? h('button', { type: 'button', onclick: () => { t.remove(); then(undo); } }, 'Undo') : null); D.body.append(t); gone = setTimeout(() => t.remove(), undo ? 7000 : 3500); };
  const sure = (text, onYes, yes) => { const d = dialog(h('div', { class: 'in' }, h('h2', null, text), buttons(button('Cancel', () => d.close(), 'quiet'), button(yes || 'Yes', () => { d.close(); then(onYes); }, 'main')))); };
  // `remove() { /* nothing to remove yet */ }` in the form that adds one: no button for it.
  const nothing = f => /^[^{]*\{\s*(\/\*[^]*?\*\/|\/\/[^\n]*)?\s*\}$/.test(String(f));
  // A form in draw() is the screen itself: a window there stood in front of everything and came up again with each change.
  const inPlace = f => { const d = h('div', { class: 'card' }, f); d.place = true; const here = now, alone = () => d.parentElement.children.length < 2; d.close = was => { if (now !== here || !(was ?? d.isConnected)) return; if (!(was ?? alone())) return redraw(); if (past.length) back(); else if (came) go(...came); else redraw(); }; d.alone = () => d.isConnected && alone(); D.getElementById('screen').append(d); return d; };
  const form = (title, fields, values, onsave, more) => {
    // `form('New', fields, v => …)`: nothing filled in yet, left out.
    if (typeof values === 'function') [values, onsave, more] = [{}, values, onsave];
    values = values || {}; const boxes = {}, whole = {}, wrong = h('div', { class: 'wrong', role: 'alert' });
    // The names of things offered where their id is meant: the name is kept then, and nothing is found by it.
    for (const f of K.TRYING ? [fields].flat().filter(f => f && f.options && f.options.length) : []) {
      const l = f.options.map(o => String(choice(o)[0])), v = String(values[f.name] ?? f.value ?? '');
      if (l.every(n => named.has(n) && named.get(n) !== n) && (/id$/i.test(f.name) || [...named.values()].includes(v))) throw new Error(`The box “${f.label || f.name}” of the form “${title}” offers names (${l.slice(0, 2).join(', ')}), and ${f.name} is an id: the name is saved then, and nothing is found by it. Give it both, options: the list.map(x => [x.id, x.name]), and as its value the id.` + at());
    }
    const box = (f, v, p) => f.type === 'select' || f.options ? h('select', p, (f.options || []).map(o => { const [a, t] = choice(o); return h('option', { value: a, selected: String(a) === String(v) }, t); }))
      : f.type === 'textarea' ? h('textarea', { ...p, value: v })
      : h('input', { ...p, type: f.type || 'text', value: v, min: f.min ?? null, max: f.max ?? null, step: f.step ?? (f.type === 'number' ? 'any' : null), inputmode: f.type === 'number' ? 'decimal' : null });
    // What a box holds, as it is kept, or what is wrong with it.
    const read = (f, b) => {
      const raw = f.type === 'checkbox' ? b.checked : typeof b.value === 'string' ? b.value.trim() : b.value;
      // Typed, but not one the box can read: it would be kept as nothing.
      if (b.validity && b.validity.badInput) return [null, f.label + (f.type === 'number' ? ' must be a number.' : ' is not complete.'), b];
      if (f.required && raw === '') return [null, f.label + ' is missing.', b];
      if (f.type !== 'number') return [raw];
      if (raw === '') return [null];
      const x = +raw; if (!Number.isFinite(x)) return [null, f.label + ' must be a number.', b];
      if (f.min !== undefined && x < f.min) return [null, f.label + ' must be at least ' + f.min + '.', b];
      if (f.max !== undefined && x > f.max) return [null, f.label + ' must be at most ' + f.max + '.', b];
      return [x];
    };
    // Several of a kind, a line each: there is always an empty one below.
    const rows = (f, had) => {
      const el = h('div', { class: 'rows' }), lines = [];
      const bare = l => l.boxes.every(([c, b]) => c.type === 'checkbox' ? !b.checked : b.tagName === 'SELECT' || !b.value.trim() && !b.validity.badInput);
      const count = () => { if (!lines.length || !bare(lines[lines.length - 1])) add({}); lines.forEach((l, i) => { for (const [c, b] of l.boxes) b.setAttribute('aria-label', c.label + ' ' + (i + 1)); l.out.setAttribute('aria-label', 'Remove line ' + (i + 1)); l.out.style.visibility = bare(l) && i === lines.length - 1 ? 'hidden' : ''; }); };
      const add = r => {
        const l = { had: r, boxes: f.fields.map(c => [c, c.type === 'checkbox' ? h('input', { type: 'checkbox', checked: !!r[c.name] }) : box(c, r[c.name] ?? c.value ?? '', { placeholder: c.placeholder || c.label })]) };
        l.out = iconButton('close', 'Remove', () => { lines.splice(lines.indexOf(l), 1); l.el.remove(); count(); el.dispatchEvent(new Event('input', { bubbles: true })); });
        l.el = h('div', { class: 'line' }, l.boxes.map(([c, b]) => c.type === 'checkbox' ? h('label', { class: 'check' }, b, c.label) : b), l.out); lines.push(l); el.append(l.el);
      };
      (Array.isArray(had) ? had : []).forEach(r => add(r && typeof r === 'object' ? r : { [f.fields[0].name]: r })); count();
      el.addEventListener('input', count);
      // Enter goes on to the next line, it doesn't send the form off.
      el.addEventListener('keydown', e => { if (e.key !== 'Enter' || e.target.tagName !== 'INPUT') return; e.preventDefault(); const i = lines.findIndex(l => l.el.contains(e.target)); (lines[i + 1] || lines[i]).boxes[0][1].focus(); });
      el.read = () => {
        const out = []; for (const l of lines.filter(l => !bare(l))) { const o = { ...l.had }; for (const [c, b] of l.boxes) { const [v, no, at] = read(c, b); if (no) return [null, no, at]; o[c.name] = v; } out.push(o); }
        return f.required && !out.length ? [null, f.label + ': add at least one.', lines[0].boxes[0][1]] : [out];
      };
      return el;
    };
    // What a person rarely fills in waits under More details, when there is a lot.
    let asked = fields.filter(f => !f.more);
    if (asked.length > 6) { const l = asked.filter((f, i) => i > 3 && !f.required && !f.when && f.type !== 'rows'); if (l.length > 1) asked = asked.filter(f => !l.includes(f)); }
    const later = fields.filter(f => !asked.includes(f)), make = f => {
      const v = values[f.name] ?? f.value ?? (f.type === 'checkbox' ? false : ''); let b;
      if (f.type === 'rows') { b = rows(f, v); boxes[f.name] = [f, b]; return whole[f.name] = h('div', { class: 'field', role: 'group', 'aria-label': f.label }, f.label, b); }
      if (f.type === 'checkbox') { b = h('input', { type: 'checkbox', name: f.name, checked: !!v }); boxes[f.name] = [f, b]; return whole[f.name] = h('label', { class: 'check' }, b, f.label); }
      b = box(f, v, { name: f.name, placeholder: f.placeholder || null });
      boxes[f.name] = [f, b]; return whole[f.name] = h('label', { class: 'field' }, f.label, b);
    };
    // Boxes with a `when` are there only while it holds.
    const sort = () => { const now = {}; for (const [n, [f, b]] of Object.entries(boxes)) now[n] = f.type === 'rows' ? b.read()[0] || [] : f.type === 'checkbox' ? b.checked : f.type === 'number' ? (b.value === '' ? null : +b.value) : b.value; for (const [n, [f]] of Object.entries(boxes)) if (f.when) whole[n].hidden = !f.when(now); };
    // While it is tried out: a box that is filled in, and what is in it is never looked at.
    const from = K.TRYING ? at() : '', reads = out => {
      // Handed on whole, or used only now and then: then it is used.
      const src = String(onsave), v = /^(?:async\s*)?(?:function\s*\w*\s*)?\(?\s*([\w$]+)/.exec(src)?.[1], rest = src.slice(src.search(/=>|\{/) + 1);
      if (!v || new RegExp('(^|[^\\w$.])' + v.replace(/\$/g, '\\$&') + '(?![\\w$.?]|\\s*=>)').test(rest)) return () => {};
      const left = new Set(Object.keys(boxes).filter(n => !whole[n].hidden && !new RegExp('\\b' + n + '\\b').test(rest)));
      for (const n of [...left]) { let v = out[n]; Object.defineProperty(out, n, { enumerable: true, configurable: true, get() { left.delete(n); return v; }, set(x) { v = x; } }); }
      return () => { if (left.size) throw new Error(`The form “${title}” asks for ${[...left].map(n => '“' + (boxes[n][0].label || n) + '”').join(' and ')}, and what is filled in there is never used: ${[...left].map(n => 'v.' + n).join(', ')} is missing where it is saved.` + from); };
    };
    const done = e => {
      e.preventDefault(); const out = { ...values };
      for (const [n, [f, b]] of Object.entries(boxes)) {
        if (whole[n].hidden) { out[n] = null; continue; }
        const [v, no, at] = f.type === 'rows' ? b.read() : read(f, b);
        if (no) { wrong.textContent = no; if (rest && rest.contains(at)) unfold(true); at.focus(); return; }
        out[n] = v;
      }
      const unused = K.TRYING ? reads(out) : null; let no; const alone = d.place && d.alone(); then(() => no = onsave(out)); if (typeof no === 'string') { wrong.textContent = no; return; } if (unused) Promise.resolve(no).then(() => setTimeout(unused, 30)); alone ? d.close(true) : d.close(); if (d.place && !D.getElementById('toast')) toast('Saved');
    };
    const rest = later.length ? h('div', { class: 'later', hidden: true }, later.map(make)) : null, opener = rest ? h('button', { type: 'button', class: 'item tap opener', onclick: () => unfold(rest.hidden) }, h('div', { class: 'words' }, 'More details'), h('div', { class: 'value' }, later.map(f => f.label).join(', ')), icon('down')) : null;
    const unfold = on => { rest.hidden = !on; opener.setAttribute('aria-expanded', String(on)); };
    const d = (drawing ? inPlace : dialog)(h('form', { novalidate: true, onsubmit: done, oninput: () => { d.typed = true; sort(); }, onchange: sort }, drawing && !D.getElementById('screen').hasChildNodes() ? null : h('h2', null, title), asked.map(make), opener, rest, wrong, buttons(more && more.remove && !nothing(more.remove) ? button(more.removeText || 'Delete', () => { d.close(); then(() => more.remove()); }, 'danger') : null, button('Cancel', () => d.close(), 'quiet'), h('button', { type: 'submit', class: 'btn main' }, (more && more.save) || 'Save'))));
    sort(); return d;
  };

  // ---- screens
  let all = [], now = null, given, past = [], after = [];
  const say = e => { console.error(e); throw e; };
  // A page meant to be given something, opened by its button in the menu.
  const bare = (s, e) => { if (lost && e instanceof TypeError) e.message += ' (' + lost + ')'; else if (given === undefined && !s.hidden && !s.under && s.draw.length > 1 && e instanceof TypeError) e.message += ' (the page "' + s.id + '" was opened from the menu, which gives it no data. Is it only opened from another page? Then it needs under: \'the id of that page\' to stay out of the menu)'; return e; };
  let drawing = false;
  const draw = () => { drawing = true; try { paint(); } finally { drawing = false; } };
  const paint = () => {
    draws++; drawn = saves;
    for (const f of after.splice(0)) try { f(); } catch { /* it is leaving anyway */ }
    const s = all.find(x => x.id === now); if (!s) return;
    const old = D.getElementById('screen'), el = h('div', { id: 'screen' }), head = D.getElementById('head');
    old.replaceWith(el); head.replaceChildren();
    if (past.length) head.append(iconButton('back', 'Back', back));
    const t = h('h1', null, typeof s.title === 'function' ? s.title(given) : s.title || s.name); head.append(t);
    let ways = [];
    if (s.actions) {
      let l = [s.actions(given)].flat().filter(Boolean); if (past.length) l = l.filter(b => b.dataset?.sign !== 'back'); const mine = l.filter(b => b.ways); l = l.filter(b => !b.ways); ways = mine.flatMap(b => b.ways); const sign = b => b.dataset?.sign, same = b => sign(b) && l.filter(x => sign(x) === sign(b)).length > 1;
      head.append(...l.filter(b => !same(b)));
      // Several with one sign can't be told apart: those get their words, in a row below.
      const alike = l.filter(same); for (const b of alike) { b.className = 'btn'; b.replaceChildren(b.title); }
      if (alike.length) el.append(h('div', { class: 'buttons', style: 'justify-content:flex-start' }, alike));
    }
    if (ways.length || !past.length) head.append(menu([...ways, ...(past.length ? [] : [['Save a copy of my entries', backup], ['Bring back a copy', restore]])]));
    for (const b of D.querySelectorAll('#nav button')) b.dataset.id === (s.under || s.id) ? b.setAttribute('aria-current', 'page') : b.removeAttribute('aria-current');
    const tidy = () => {
      const h1 = t.textContent.trim().toLowerCase(), h2 = el.querySelector('h2'); if (h2 && h2.textContent.trim().toLowerCase() === h1 && h2.parentElement.matches('.card,#screen')) h2.remove();
      for (const l of el.querySelectorAll('.list')) if (l.querySelectorAll('.item').length > 1) for (const b of l.querySelectorAll('.item .btn.main')) b.classList.remove('main');
      for (const b of [...el.children]) if (b.matches('button.btn')) { const p = b.previousElementSibling; if (p && p.beside) p.append(b); else if (b.nextElementSibling?.matches('button.btn')) { const l = buttons(); l.beside = true; b.replaceWith(l); l.append(b); } }
      // Lines that open, one after the other, are one list.
      for (const f of [...el.children]) if (f.className === 'fold') { const p = f.previousElementSibling; if (p && p.folds) p.append(f); else { const l = h('div', { class: 'list' }); l.folds = true; f.replaceWith(l); l.append(f); } }
    };
    try { const r = s.draw(el, given); if (r instanceof Node) el.append(r); else if (Array.isArray(r)) put(el, r); else if (r && r.then) r.then(x => { if (el.isConnected && x instanceof Node) el.append(x); else if (el.isConnected && Array.isArray(x)) put(el, x); tidy(); }).catch(e => say(bare(s, e))); } catch (e) { say(bare(s, e)); }
    tidy();
  };
  // A form that is all of a screen, once saved or cancelled, leads back to where it was opened from.
  let came = null;
  const go = (to, data) => { const s = all.find(x => x.id === to); if (!s) throw new Error('There is no screen "' + to + '". There are: ' + all.map(x => x.id).join(', ')); if (s.hidden || s.under) past.push([now, given]); else past = []; came = now && now !== to ? [now, given] : null; now = to; given = data; draw(); D.getElementById('main').scrollTop = 0; };
  const back = () => { const p = past.pop(); if (p) { [now, given] = p; draw(); } };
  const redraw = () => { const m = D.getElementById('main'), y = m ? m.scrollTop : 0; draw(); if (m) m.scrollTop = y; };
  const leaving = f => after.push(f);
  // A title made of what the page is given: it can't be one in the menu.
  const addScreen = s => { if (typeof s.title === 'function' && s.title.length && !s.under && s.hidden === undefined) s.hidden = true; const i = all.findIndex(x => x.id === s.id); if (i >= 0) all[i] = s; else all.push(s); };
  const start = first => {
    const name = D.title;
    D.getElementById('app')?.remove();
    // A page about one thing (draw(el, car)) that another page opens with it, and that has no answer to nothing given, is empty in the menu: it stays out, and gets a back button.
    const text = [...D.scripts].filter(x => !['kit.js', 'try.js'].includes(x.dataset.file)).map(x => x.textContent).join('\n'), plain = s => s.replace(/[$.*+?^{}()|[\]\\]/g, '\\$&');
    const aboutOne = (s, i) => {
      const src = String(s.draw), given = s.draw.length > 1 && /^(?:async\s+)?(?:function\s*)?\w*\s*\(\s*[\w$]+\s*,\s*([\w$]+)\s*\)/.exec(src)?.[1]; if (!i || !given) return false;
      const rest = src.slice(src.indexOf(')') + 1), g = plain(given);
      return new RegExp('\\b' + g + '\\b').test(rest) && !new RegExp('\\b' + g + '\\s*(\\?|\\|\\||&&|\\)\\s*(return|\\{)|[!=]==?)|!' + g + '\\b').test(rest) && new RegExp('\\bgo\\(\\s*[\'"`]' + plain(s.id) + '[\'"`]\\s*,').test(text);
    };
    all.forEach((s, i) => { if (!s.hidden && !s.under && aboutOne(s, i)) s.under = (all.find(x => !x.hidden && !x.under) || all[0]).id; });
    const tabs = all.filter(s => !s.hidden && !s.under);
    const nav = h('nav', { id: 'nav' }, h('div', { class: 'name' }, name), tabs.map(s => h('button', { type: 'button', dataset: { id: s.id }, onclick: () => { go(s.id); came = null; } }, icon(s.icon), h('span', null, s.name))));
    D.body.prepend(h('div', { id: 'app' }, tabs.length > 1 ? nav : null, h('main', { id: 'main' }, h('header', { id: 'head' }), h('div', { id: 'screen' }))));
    past = []; go(first && all.some(s => s.id === first) ? first : (tabs[0] || all[0]).id);
  };
  const kept = () => { const o = {}; for (let i = 0; i < localStorage.length; i++) { const k = localStorage.key(i); if (k.startsWith(PRE)) o[k.slice(PRE.length)] = localStorage.getItem(k); } return o; };
  const keepAll = o => { for (const k of Object.keys(kept())) localStorage.removeItem(PRE + k); for (const [k, x] of Object.entries(o)) localStorage.setItem(PRE + k, x); };
  const backup = () => { const o = kept(); const went = saveAs(D.title.toLowerCase().replace(/[^a-z0-9]+/g, '-') + '-backup-' + today() + '.json', JSON.stringify({ app: D.title, kept: o })); const said = n => toast('A copy of what you entered was saved.' + (n ? ' Photos and other files you added are not in it.' : '')); 
    // On a phone they pick where it goes first, and can think better of it.
    Promise.resolve(went).then(ok => ok === false ? 0 : keptFiles().then(l => said(l.length), () => said(0)), () => toast('The copy could not be saved.')); };
  const restore = async () => { const [f] = await pickFiles('.json,application/json'); if (!f) return; try { const v = JSON.parse(await f.text()); if (v.app !== D.title || !v.kept) return toast('That is not a copy made by this app.'); sure('Replace everything here with the copy?', () => { const was = kept(); try { keepAll(v.kept); } catch { keepAll(was); return toast('There is no room for that copy. Nothing was changed.'); } location.reload(); }, 'Replace'); } catch { toast('That file could not be read.'); } };
  K.KEPT = { get saves() { return saves; }, get drawn() { return drawn; } };
  Object.assign(K, { h, icon, load, save, id, keepFile, keptFiles, fileBlob, fileUrl, forgetFile, pickFiles, saveAs, button, iconButton, buttons, card, row, list, menu, fold, info, steps, empty, stat, stats, grid, progress, chips, checkbox, chart, today, addDays, daysBetween, niceDate, niceTime, lastDays, weekOf, mmss, dialog, toast, sure, form, go, back, redraw, leaving, addScreen, start });
})();
