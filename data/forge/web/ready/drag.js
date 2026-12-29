'use strict';
// A list whose rows can be dragged into another order, by finger, mouse or
// keyboard: dragList(items, draw, neworder => {...}).
(() => {
  const css = document.createElement('style');
  css.textContent = `
.grip{touch-action:none;cursor:grab;width:44px;height:44px;margin-left:-12px;padding:0;border:0;background:none;color:var(--soft);display:grid;place-items:center;flex:none}
.held{position:relative;z-index:2;background:var(--card);box-shadow:0 8px 24px #000a;border-radius:12px}
.held .grip{cursor:grabbing}`;
  document.head.append(css);
  const dots = () => h('span', { 'aria-hidden': 'true', html: '<svg width="14" height="20" fill="currentColor"><circle cx="3" cy="4" r="2"/><circle cx="11" cy="4" r="2"/><circle cx="3" cy="10" r="2"/><circle cx="11" cy="10" r="2"/><circle cx="3" cy="16" r="2"/><circle cx="11" cy="16" r="2"/></svg>' });
  window.dragList = (items, draw, onmove) => {
    const box = h('div', { class: 'list' });
    items.forEach((item, i) => {
      const r = draw(item, i), e = r instanceof Node ? r : row(r);
      e._item = item;
      const grip = h('button', { type: 'button', class: 'grip', 'aria-label': 'Move ' + (e.querySelector('.words')?.firstChild?.textContent || 'this') }, dots());
      grip.addEventListener('click', ev => ev.stopPropagation());
      const tell = () => onmove([...box.children].map(c => c._item));
      grip.addEventListener('keydown', ev => {
        if (ev.key !== 'ArrowUp' && ev.key !== 'ArrowDown') return;
        ev.preventDefault(); ev.stopPropagation();
        const other = ev.key === 'ArrowUp' ? e.previousElementSibling : e.nextElementSibling;
        if (!other) return;
        ev.key === 'ArrowUp' ? other.before(e) : other.after(e);
        grip.focus(); tell();
      });
      grip.addEventListener('pointerdown', ev => {
        if (ev.button) return;
        ev.preventDefault(); grip.setPointerCapture(ev.pointerId);
        let from = ev.clientY, moved = false, y = ev.clientY;
        const start = [...box.children], main = document.getElementById('main');
        e.classList.add('held');
        const place = () => {
          e.style.transform = `translateY(${y - from}px)`;
          for (let next; (next = e.nextElementSibling);) { const m = e.getBoundingClientRect(), n = next.getBoundingClientRect(); if (m.bottom < n.top + n.height / 2) break; const was = e.offsetTop; next.after(e); from += e.offsetTop - was; moved = true; e.style.transform = `translateY(${y - from}px)`; }
          for (let prev; (prev = e.previousElementSibling);) { const m = e.getBoundingClientRect(), n = prev.getBoundingClientRect(); if (m.top > n.top + n.height / 2) break; const was = e.offsetTop; prev.before(e); from += e.offsetTop - was; moved = true; e.style.transform = `translateY(${y - from}px)`; }
        };
        // Near the top or bottom edge the page scrolls along.
        const roll = setInterval(() => { if (!main) return; const a = main.getBoundingClientRect(), by = y < a.top + 60 ? -9 : y > a.bottom - 60 ? 9 : 0, was = main.scrollTop; if (by) { main.scrollTop += by; from -= main.scrollTop - was; place(); } }, 16);
        const move = ev => { y = ev.clientY; place(); };
        const end = ev => {
          clearInterval(roll); grip.removeEventListener('pointermove', move); grip.removeEventListener('pointerup', end); grip.removeEventListener('pointercancel', end);
          e.classList.remove('held'); e.style.transform = '';
          if (ev.type === 'pointercancel') { start.forEach(c => box.append(c)); return; }
          if (moved) tell();
        };
        grip.addEventListener('pointermove', move); grip.addEventListener('pointerup', end); grip.addEventListener('pointercancel', end);
      });
      e.prepend(grip); box.append(e);
    });
    return box;
  };
})();
