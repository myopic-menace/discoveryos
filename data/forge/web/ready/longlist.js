'use strict';
// A list of thousands of rows that stays fast: only the rows in sight exist.
// longList(items, draw, {height: 64}). Every row has the same height.
window.longList = (items, draw, o) => {
  const tall = (o && o.height) || 64, box = h('div', { class: 'list', style: { position: 'relative', padding: 0, height: items.length * tall + 'px' } }), up = new Map();
  let main, asked = false;
  const show = () => {
    asked = false;
    if (!box.isConnected) { main.removeEventListener('scroll', ask); removeEventListener('resize', ask); return; }
    const top = main.getBoundingClientRect().top - box.getBoundingClientRect().top, from = Math.max(0, Math.floor(top / tall) - 6), to = Math.min(items.length, Math.ceil((top + main.clientHeight) / tall) + 6);
    for (const [i, e] of up) if (i < from || i >= to) { e.remove(); up.delete(i); }
    for (let i = from; i < to; i++) if (!up.has(i)) {
      const r = draw(items[i], i), e = r instanceof Node ? r : row(r);
      Object.assign(e.style, { position: 'absolute', left: 0, right: 0, top: i * tall + 'px', height: tall + 'px', overflow: 'hidden' });
      up.set(i, e); box.append(e);
    }
  };
  const ask = () => { if (!asked) { asked = true; requestAnimationFrame(show); } };
  requestAnimationFrame(() => { main = document.getElementById('main'); main.addEventListener('scroll', ask, { passive: true }); addEventListener('resize', ask); show(); });
  return box;
};
