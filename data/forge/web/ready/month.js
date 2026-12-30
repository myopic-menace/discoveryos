'use strict';
// A month as a calendar: monthView('2026-12', day => ({mark, text, strong}), day => {...}, newMonth => {...})
(() => {
  const css = document.createElement('style');
  css.textContent = `
.month{display:grid;grid-template-columns:repeat(7,minmax(0,1fr));gap:4px;text-align:center}
.month .soft{font-size:12.5px;padding:4px 0}
.month button{aspect-ratio:1;min-width:0;padding:2px;border:0;border-radius:12px;background:none;display:flex;flex-direction:column;align-items:center;justify-content:center;line-height:1.15;font-variant-numeric:tabular-nums}
.month button:hover{background:var(--fill)}
.month button.today{box-shadow:inset 0 0 0 1.5px var(--soft)}
.month button.mark{background:var(--tint);color:var(--mark)}
.month button.strong{background:var(--mark);color:var(--on);font-weight:600}
.month button:disabled{opacity:.35;cursor:default}
.month button span{font-size:11px;max-width:100%;overflow:hidden;white-space:nowrap}
.month-head{display:flex;align-items:center;justify-content:space-between}`;
  document.head.append(css);
  const at = (m, by) => { const [y, n] = m.split('-').map(Number), d = new Date(y, n - 1 + by, 1, 12); return d.getFullYear() + '-' + String(d.getMonth() + 1).padStart(2, '0'); };
  // The first day of the week where the person lives (Sunday if unknown).
  const first = () => { try { const l = new Intl.Locale(navigator.language), w = l.getWeekInfo ? l.getWeekInfo() : l.weekInfo; return w.firstDay % 7; } catch { return 0; } };
  window.monthView = (month, about, onday, onmonth) => {
    const start = month + '-01', lead = (new Date(start + 'T12:00:00').getDay() - first() + 7) % 7, days = daysBetween(start, at(month, 1) + '-01'), cells = [];
    for (let i = 0; i < 7; i++) cells.push(h('div', { class: 'soft' }, new Date(2023, 0, 1 + first() + i, 12).toLocaleDateString(undefined, { weekday: 'narrow' })));
    for (let i = 0; i < lead; i++) cells.push(h('span'));
    for (let i = 0; i < days; i++) {
      const d = addDays(start, i), a = (about && about(d)) || {};
      cells.push(h('button', { type: 'button', class: [d === today() && 'today', a.mark && 'mark', a.strong && 'strong'].filter(Boolean).join(' '), 'aria-label': niceDate(d) + (a.text ? ', ' + a.text : ''), disabled: !onday || a.off, onclick: () => onday(d) }, i + 1, a.text ? h('span', null, a.text) : null));
    }
    const name = new Date(start + 'T12:00:00').toLocaleDateString(undefined, { month: 'long', year: 'numeric' });
    return h('div', null, h('div', { class: 'month-head' }, iconButton('back', 'Month before', () => onmonth(at(month, -1))), h('h2', null, name), iconButton('next', 'Month after', () => onmonth(at(month, 1)))), h('div', { class: 'month' }, cells));
  };
  window.thisMonth = () => today().slice(0, 7);
})();
