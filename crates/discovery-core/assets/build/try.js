// Tries an app out: each test starts with nothing kept, on a fresh page.
(() => {
  const D = document, wait = ms => new Promise(r => setTimeout(r, ms)), tests = [];
  const shown = e => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && getComputedStyle(e).visibility !== 'hidden'; };
  const top = () => { const d = [...D.querySelectorAll('dialog[open]')]; return d.length ? d[d.length - 1] : D.body; };
  const words = e => (e.getAttribute?.('aria-label') || e.innerText || e.value || '').trim().replace(/\s+/g, ' ');
  const quote = s => '“' + s + '”';
  // Whole words only: 'Water' is not in 'Watered'.
  const has = (t, w) => { const letter = c => !!c && /[\p{L}\p{N}]/u.test(c); for (let i = t.indexOf(w); i >= 0; i = t.indexOf(w, i + 1)) if (!(letter(t[i - 1]) && letter(w[0])) && !(letter(t[i + w.length]) && letter(w[w.length - 1]))) return true; return false; };
  // What a person reads there, as it was written, without what's in drawings.
  const says = (most = 700) => { const out = [], w = D.createTreeWalker(top(), NodeFilter.SHOW_TEXT); while (w.nextNode()) { const e = w.currentNode.parentElement, t = w.currentNode.textContent.trim().replace(/\s+/g, ' '); if (t && !e.closest('svg,script,style,#nav') && shown(e)) out.push(t); } const v = filled(); return (out.join(' / ') + (v.length ? ' / in the boxes: ' + v.join(' / ') : '')).slice(0, most); };
  // What the boxes hold can be read as well.
  const filled = () => [...top().querySelectorAll('input,select,textarea')].filter(e => shown(e) && !['checkbox', 'radio', 'password'].includes(e.type)).map(e => e.tagName === 'SELECT' ? e.selectedOptions[0]?.text || '' : e.value).filter(Boolean);
  const folded = () => { const l = [...top().querySelectorAll('.fold>.item[aria-expanded=false]')].filter(shown); return l.length ? '. Folded up, press it first to see what is in it: ' + l.map(e => quote(words(e.firstElementChild))).join(', ') : ''; };
  const some = () => { const l = [...new Set([...top().querySelectorAll('button,[role=button],a[href],input[type=checkbox]')].filter(shown).map(e => words(e).slice(0, 30)).filter(Boolean))]; return l.slice(0, 14).map(quote).join(', ') || 'none'; };
  // Every test begins on the first screen, which is easily forgotten.
  const open = l => { const e = top() === D.body && l.slice(1).find(b => b.getAttribute('aria-current') === 'page'); return e ? '. This is the screen ' + quote(words(e)) + ', which the test opened: where this should be on it, the app lacks it, so add it to that screen' : ''; };
  const here = () => { const l = [...D.querySelectorAll('#nav button')]; return l.length > 1 && top() === D.body && l[0].getAttribute('aria-current') === 'page' ? '. This is the screen ' + quote(words(l[0])) + ', where the app opens. If it is on another screen, press that name first; if it belongs here, it was not drawn yet: redraw() after the change' : open(l); };
  // Behind three dots: pressed the way a person would.
  const behind = (w, just) => [...top().querySelectorAll('.dots')].filter(shown).flatMap(b => b.ways.map(x => [b, x[0]])).filter(([, t]) => just ? t.toLowerCase() === w : has(t.toLowerCase(), w) || w.startsWith(t.toLowerCase() + ' ')).map(([b, name]) => ({ innerText: name, scrollIntoView() { b.scrollIntoView({ block: 'center' }); }, click() { b.click(); [...top().querySelectorAll('.way')].find(e => words(e) === name).click(); } }));
  // What else a press could have meant, told when the test then fails.
  let meant = [];
  const find = (what, n) => {
    if (what instanceof Element) return what;
    let l = [];
    if (/^[#.\[]|^[a-z]+[.#\[:]/i.test(what)) try { l = [...top().querySelectorAll(what)].filter(shown); } catch { /* words, then */ }
    if (!l.length) {
      const all = [...top().querySelectorAll('button,[role=button],a[href],summary,label,option,[onclick],.item')].filter(shown), w = what.toLowerCase();
      l = all.filter(e => words(e).toLowerCase() === w); if (l.length <= (n || 0)) { const b = behind(w, true); if (b.length > (n || 0)) return b[n || 0]; }
      if (!l.length) {
        l = all.filter(e => has(words(e).toLowerCase(), w));
        // "Road Trip" is the row that begins with it, not the "Edit Road Trip" inside that row.
        const first = l.filter(e => words(e).toLowerCase().startsWith(w)); if (first.length > (n || 0)) l = first;
      }
      l = l.filter(e => !l.some(o => o !== e && e.contains(o)));
      const more = n === undefined && l.length ? all.filter(e => e !== l[0] && !e.closest('#nav') && !e.contains(l[0]) && !l[0].contains(e) && words(e) !== words(l[0]) && !all.some(x => x !== e && e.contains(x) && words(x) === words(l[0])) && has(words(e).toLowerCase(), w)) : [];
      if (more.length) meant.push(quote(what) + ' pressed ' + quote(words(l[0]).slice(0, 40)) + ', but these have the word too: ' + more.slice(0, 3).map(e => quote(words(e).slice(0, 50))).join(', ') + '. Use more of its words for another one.');
      // "Delete this recipe", where the one button for it says only "Delete".
      if (!l.length) { const s = all.filter(e => words(e) && w.startsWith(words(e).toLowerCase() + ' ') && !e.closest('#nav')); if (s.length === 1) l = s; }
      if (!l.length) l = behind(w, false);
      if (!l.length) l = [...top().querySelectorAll('*')].filter(e => shown(e) && !e.children.length && has(words(e).toLowerCase(), w));
    }
    // The wrong three dots were opened: closed again, and looked for on the screen.
    if (l.length <= (n || 0) && top().matches('.near')) { top().close(); return find(what, n); }
    if (l.length <= (n || 0)) throw new Error('There is nothing called ' + quote(what) + ' to press. On the screen: ' + some() + here());
    return l[n || 0];
  };
  const field = what => {
    if (what instanceof Element) return what;
    const l = [...top().querySelectorAll('input,select,textarea')].filter(e => shown(e) || e.type === 'checkbox'), w = what.toLowerCase();
    const label = e => ((e.labels && [...e.labels].map(x => x.innerText).join(' ')) || '') + ' ' + (e.getAttribute('aria-label') || '');
    const by = f => l.find(f), hit = by(e => label(e).trim().toLowerCase().split('\n')[0] === w) || by(e => e.name === what || e.id === what) || by(e => label(e).toLowerCase().includes(w)) || by(e => (e.placeholder || '').toLowerCase().includes(w));
    if (hit) return hit;
    const shut = top().querySelector('.opener'); if (shut && shut.nextElementSibling.hidden) { shut.click(); return field(what); }
    try { const e = top().querySelector(what); if (e) return e; } catch { /* not a selector */ }
    throw new Error('There is no box called ' + quote(what) + ' to fill in. There are: ' + (l.map(e => label(e).trim().split('\n')[0] || e.placeholder || e.name).map(quote).join(', ') || 'none'));
  };
  // A screen can take a moment to draw itself, so what isn't there yet is waited for.
  const soon = async look => { for (let i = 0; i < 15; i++) { try { return look(); } catch { await wait(60); } } return look(); };
  // A test makes its files up from a word or two. A song made that way never starts and a picture never shows, so those hold a real one: three silent minutes, a small blue square.
  const song = () => { const n = 8000 * 180, b = new Uint8Array(44 + n).fill(128), v = new DataView(b.buffer), t = (at, s) => [...s].forEach((c, i) => { b[at + i] = c.charCodeAt(0); }); t(0, 'RIFF'); v.setUint32(4, 36 + n, true); t(8, 'WAVEfmt '); v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, 1, true); v.setUint32(24, 8000, true); v.setUint32(28, 8000, true); v.setUint16(32, 1, true); v.setUint16(34, 8, true); t(36, 'data'); v.setUint32(40, n, true); return b; };
  const square = () => Uint8Array.from(atob('iVBORw0KGgoAAAANSUhEUgAAAAQAAAAECAIAAAAmkwkpAAAAEElEQVR42mMI7TgDRwzEcQCrghqRXsAT9gAAAABJRU5ErkJggg=='), c => c.charCodeAt(0));
  const Real = window.File;
  window.File = class File extends Real {
    constructor(parts, name, more) {
      super(parts, name, more); if (this.size > 60) return;
      const is = (type, ends) => this.type.startsWith(type) || (!this.type && ends.test(this.name));
      const b = is('audio/', /\.(mp3|m4a|ogg|opus|flac|wav)$/i) ? song() : is('image/', /\.(png|jpe?g|webp|gif)$/i) && !/svg/.test(this.type) ? square() : null;
      if (b) return new Real([b], name, more);
    }
  };
  // '.list button' is no text: what it picks out.
  const picked = w => { if (/^[#.\[]|^[a-z]+[.#\[:]\S/i.test(w)) try { return [...D.querySelectorAll(w)].filter(shown); } catch { /* words, then */ } return []; };
  // A button that is only a sign is on the screen by its whole name.
  const sign = w => [...top().querySelectorAll('button[aria-label]')].find(e => shown(e) && e.getAttribute('aria-label').trim().toLowerCase() === w);
  // What a test itself put in is drawn before it looks; what a press changed is the app's own work.
  let pressed = 0; const fresh = () => { const k = window.KEPT; if (k && k.saves > pressed && k.drawn < k.saves && top() === D.body && D.getElementById('screen') && !D.querySelector('#screen :is(input:not([type=checkbox]),select,textarea)')) redraw(); };
  // Not there, but behind a line that opens: the test is over anyway, so the first line is pressed to see, and the model is told the way.
  // 'Hat > Delete > Cancel': one press after the other, and Delete may stand behind the three dots of Hat's line.
  const way = async l => {
    for (let i = 0; i < l.length; i++) {
      const line = l[i + 1] && [...top().querySelectorAll('.item')].filter(shown).find(e => has(words(e).toLowerCase(), l[i].toLowerCase()) && e.querySelector('.dots')?.ways.some(x => x[0].toLowerCase() === l[i + 1].toLowerCase()));
      if (line) { line.querySelector('.dots').click(); await wait(60); } else await T.tap(l[i]);
    }
  };
  // Which screen is open, and whether the test went there by its name or by way of something else.
  const screen = () => D.querySelector('#nav button[aria-current]')?.dataset.id; let byName = false;
  const behindLine = async (what, no) => {
    // Behind a window that the test opened and never closed.
    const win = top();
    if (typeof what === 'string' && win.matches('dialog')) {
      const shutter = [...win.querySelectorAll('button')].find(b => /^(cancel|close|ok)$/i.test(words(b)));
      if (!shutter) return no;
      shutter.click(); await wait(80); if (top() !== D.body) return no;
      try { find(what); no.message = quote(what) + ' is behind the window that stands open: the test needs await t.tap(' + quote(words(shutter)) + ') before it, nothing else.'; } catch { /* not there either */ }
      return no;
    }
    // A screen the test itself opened and that has no such button lacks it, whatever other screens have.
    if (typeof what === 'string' && top() === D.body && (!byName || D.querySelector('#nav button')?.getAttribute('aria-current'))) {
      const tabs = [...D.querySelectorAll('#nav button')], on = []; let was = tabs.find(b => b.getAttribute('aria-current'));
      for (const b of tabs) if (b !== was) { b.click(); await wait(60); try { find(what); on.push(words(b)); } catch { /* not on this one */ } }
      if (on.length === 1) { no.message = quote(what) + ' is on the screen ' + quote(on[0]) + ': the test needs await t.tap(' + quote(on[0]) + ') before it, nothing else.'; return no; }
      if (was) { was.click(); await wait(60); }
    }
    const line = top().querySelector('#screen .item.tap'), name = line && words(line.querySelector('.words > div') || line).split('\n')[0].slice(0, 40); if (!line || typeof what !== 'string') return no;
    try { line.click(); await wait(80); find(what); no.message = quote(what) + ' comes up only once the line ' + quote(name) + ' is pressed: the test needs await t.tap(' + quote(name) + ') before it, nothing else.'; } catch { /* not there either */ } return no;
  };
  // The window the last press closed, and what stood in it.
  let shut = null, was = null;
  const since = had => { const old = had.split(' / '), l = [...new Set(says(1e6).split(' / '))].filter(w => w && w.length < 60 && !old.includes(w)).slice(0, 6); return l.length ? ' New on the screen: ' + l.map(quote).join(', ') + '.' : ''; };
  const T = {
    async tap(what, n) { fresh(); let e; if (/\S > \S/.test(what) && !T.sees(what)) return way(String(what).split(' > ').map(w => w.trim())); try { e = await soon(() => find(what, n)); } catch (x) { throw n === undefined ? await behindLine(what, x) : x; } if (e.disabled) throw new Error(quote(words(e)) + ' can\'t be pressed: it is switched off.'); e.scrollIntoView({ block: 'center' }); const to = screen(); const win = e.closest?.('dialog'), had = win && words(win); was = { had: says(1e6), by: words(e) }; e.click(); await wait(60); if (screen() !== to) byName = !!e.closest?.('#nav'); shut = had && !win.open ? { had, by: words(e) } : null; pressed = window.KEPT?.saves || 0; },
    async fill(what, value) { const e = await soon(() => field(what)); if (e.type === 'checkbox') { if (e.checked !== !!value) e.click(); return wait(20); } const set = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(e), 'value').set; set.call(e, value); if (e.tagName === 'SELECT' && e.value !== String(value)) { const o = [...e.options].find(o => o.text.trim().toLowerCase() === String(value).toLowerCase()) || (typeof value === 'number' && e.options[value]); if (!o) throw new Error(quote(what) + ' has no choice ' + quote(value) + '. It has: ' + [...e.options].map(o => quote(o.text)).join(', ')); e.value = o.value; } e.dispatchEvent(new Event('input', { bubbles: true })); e.dispatchEvent(new Event('change', { bubbles: true })); await wait(20); },
    sees(text) { const w = String(text).toLowerCase(), t = D.body.innerText.toLowerCase(), one = s => s.replace(/\s+/g, ' ').trim(); return t.includes(w) || one(t).includes(one(w)) || picked(String(text)).length > 0 || !!sign(w) || filled().some(v => v.toLowerCase().includes(w)) || (w.includes(' / ') && w.split(' / ').every(x => T.sees(x))); },
    async see(text) { fresh(); for (let i = 0; i < 15; i++) { if (T.sees(text)) return; await wait(60); } throw new Error(quote(text) + ' should be on the screen and is not. The screen says: ' + quote(says()) + folded() + (shut && shut.had.toLowerCase().includes(String(text).toLowerCase()) ? ' It was in the window that closed when ' + quote(shut.by) + ' was pressed, so nothing was missing there: a list to choose from starts with its first choice. The test is wrong.' : was && was.by && has(was.had.toLowerCase(), String(text).toLowerCase()) ? ' But ' + quote(text) + ' was there just before ' + quote(was.by) + ' was pressed, so the press worked and changed it.' + since(was.had) + ' If that is what the button is for, the test looks for the old words, and should look for the new ones.' : '')); },
    // "Water" is gone when only "Watered today" is left, and "Fern deleted" says so for a moment.
    async gone(text) { fresh(); const w = String(text).toLowerCase(), left = () => { const e = picked(String(text))[0] || sign(w); if (e) return words(e) || e.tagName; const said = (D.getElementById('toast')?.innerText || '').split('\n'); return [...D.body.innerText.split('\n').filter(l => l.trim() && !said.includes(l)), ...filled()].find(l => has(l.toLowerCase(), w)); }; let l; for (let i = 0; i < 15; i++) { if (!(l = left())) return; await wait(60); } throw new Error(quote(text) + ' should be gone from the screen and is still there, in ' + quote(l.trim().slice(0, 80)) + '.'); },
// In what order things stand, as it is read.
    async before(a, b) { const at = w => says(1e6).toLowerCase().indexOf(String(w).toLowerCase()); await T.see(a); await T.see(b); for (let i = 0; i < 15; i++) { if (at(a) < at(b)) return; await wait(60); } throw new Error(quote(a) + ' should come before ' + quote(b) + '. The screen says: ' + quote(says())); },
    // t.check('Gift', true): meant as ticking the box of that name.
    check(ok, why) { if (typeof ok === 'string' && typeof why === 'boolean') return T.fill(ok, why); if (!ok) throw new Error(why || 'a check is not true'); },
    same(a, b, why) { const x = JSON.stringify(a), y = JSON.stringify(b); if (x !== y) throw new Error((why ? why + ': ' : '') + 'it is ' + String(x).slice(0, 160) + ' and should be ' + String(y).slice(0, 160)); },
    wait, find, field,
  };
  window.test = (name, run) => tests.push([name, run]);
  window.TRY = {
    names: () => JSON.stringify(tests.map(t => t[0])),
    async run(i) {
      const [name, run] = tests[i], did = []; let late = null;
      // What it had done till then is told: a press too many is found by counting them.
      const noted = Object.fromEntries(Object.entries(T).map(([k, f]) => [k, ['tap', 'fill'].includes(k) ? (...a) => { did.push((k === 'tap' ? 'pressed ' : 'filled in ') + quote(a[0] instanceof Element ? words(a[0]).slice(0, 30) : a[0])); return f(...a); } : f]));
      meant = []; byName = false; shut = was = null; const no = e => { late = late || (e.reason || e.error || e); }; addEventListener('unhandledrejection', no); addEventListener('error', no);
      try { await Promise.race([run(noted), wait(8000).then(() => { throw new Error('it took longer than 8 seconds'); })]); await wait(80); if (late) throw late; return '[]'; } catch (e) {
        const at = String((e && e.stack) || '').split('\n').map(l => l.match(/:(\d+):\d+$/)).filter(Boolean).map(m => +m[1]);
        return JSON.stringify([name, [String((e && e.message) || e) + (did.length > 1 ? ' (Before that it had ' + did.slice(-6).join(', then ') + '.)' : ''), ...meant.slice(-2)].join(' Mind: '), at.join(' ')]); }
    },
    // Used for a while by somebody in no order at all, always the same way: what breaks only with two entries, or after a change.
    async play(seed, ms) {
      const rnd = () => (seed = seed * 16807 % 2147483647) / 2147483647, pick = l => l[Math.floor(rnd() * l.length)], did = [], until = performance.now() + ms; let bad = null;
      const no = e => { const x = e.reason || e.error; if (x && !['NotAllowedError', 'AbortError', 'NotSupportedError'].includes(x.name)) bad = bad || x; };
      addEventListener('error', no); addEventListener('unhandledrejection', no);
      addEventListener('click', e => { if (e.target.closest?.('a[href],input[type=file]')) e.preventDefault(); }, true);
      const value = e => e.tagName === 'SELECT' ? Math.floor(rnd() * e.options.length) : e.type === 'checkbox' ? rnd() < 0.5
        : e.type === 'number' || e.type === 'range' ? (e.min === '' ? 1 : +e.min) + Math.floor(rnd() * Math.min(20, (e.max === '' ? 99 : +e.max) - (e.min === '' ? 1 : +e.min) + 1))
        : e.type === 'date' ? addDays(today(), Math.floor(rnd() * 15) - 9) : e.type === 'time' ? '0' + Math.floor(rnd() * 10) + ':30' : e.type === 'month' ? today().slice(0, 7) : e.type === 'color' ? '#336699' : pick(['Apple', 'Bread', 'Coffee', 'Lamp', 'Garden', 'Train']);
      let same = 0;
      while (performance.now() < until && did.length < 400 && !bad) {
        const d = top(), asks = d !== D.body, name = asks ? words(d.querySelector('h2') || d).slice(0, 30) : '';
        const boxes = [...d.querySelectorAll('input,select,textarea')].filter(e => shown(e) && !e.disabled && !['file', 'radio', 'hidden'].includes(e.type)), press = [...d.querySelectorAll('button,[role=button],[onclick],.item')].filter(e => shown(e) && !e.disabled);
        const send = asks && press.find(e => e.type === 'submit');
        try {
          if (send && boxes.length && rnd() < 0.8 && same < 2) { for (const b of boxes) if (b.isConnected && rnd() < 0.9) await T.fill(b, value(b)); did.push('filled in and saved ' + quote(name)); send.click(); }
          else if (boxes.length && rnd() < 0.15) { const b = pick(boxes); did.push('typed in a box'); await T.fill(b, value(b)); }
          else if (press.length) { const e = same >= 2 && press.find(e => /cancel|close/i.test(words(e))) || pick(press); did.push('pressed ' + quote(words(e).slice(0, 30))); e.click(); }
          else if (asks) d.close(); else break;
        } catch (e) { if (!/is not a valid value|has no choice/.test(e.message)) bad = bad || e; }
        await wait(12);
        same = asks && top() === d ? same + 1 : 0;
      }
      await wait(60); removeEventListener('error', no); removeEventListener('unhandledrejection', no);
      if (!bad) return '[]';
      const at = String(bad.stack || '').split('\n').map(l => l.match(/:(\d+):\d+$/)).filter(Boolean).map(m => +m[1]);
      return JSON.stringify(['used at random', String(bad.message || bad) + '. It broke when somebody ' + did.slice(-7).join(', then ') + '. This is a check of every app, not one of your tests: put the app right, so that it can\'t happen', at.join(' ')]);
    },
  };
})();
