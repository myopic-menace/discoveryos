'use strict';
// Ready-made settings rows: a switch, a slider, a choice, a number to step.
// Each saves nothing itself: it calls onchange with the new value.
(() => {
  const css = document.createElement('style');
  css.textContent = `
.toggle{appearance:none;position:relative;flex:none;width:54px;height:32px;margin:0;border-radius:99px;background:var(--fill);box-shadow:inset 0 0 0 1px var(--soft);cursor:pointer;transition:background .25s}
.toggle::after{content:"";position:absolute;top:4px;left:4px;width:24px;height:24px;border-radius:50%;background:#fff;transition:transform .25s}
.toggle:checked{background:linear-gradient(90deg,#B4C0FF,#E4C0F4);box-shadow:none}
.toggle:checked::after{transform:translateX(22px)}
.setting{display:flex;align-items:center;gap:14px;min-height:58px;padding:9px 20px;flex-wrap:wrap}
.setting+.setting{border-top:1px solid var(--line)}
.setting .words{flex:1;min-width:0}
.setting input[type=range]{flex-basis:100%}
.setting select{width:auto;max-width:60%}
.setting output{font-variant-numeric:tabular-nums}`;
  document.head.append(css);
  const words = (label, detail) => h('span', { class: 'words' }, h('span', null, label), detail ? h('span', { class: 'soft', style: { display: 'block' } }, detail) : null);
  const toggle = (label, on, onchange, detail) => h('label', { class: 'setting' }, words(label, detail),
    h('input', { type: 'checkbox', class: 'toggle', role: 'switch', checked: !!on, onchange: e => onchange(e.target.checked) }));
  const slider = (label, value, o, onchange) => {
    const show = v => (o.show ? o.show(v) : v + (o.unit || '')), out = h('output', null, show(value));
    return h('label', { class: 'setting' }, words(label), out,
      h('input', { type: 'range', min: o.min ?? 0, max: o.max ?? 100, step: o.step ?? 1, value, oninput: e => { out.textContent = show(+e.target.value); }, onchange: e => onchange(+e.target.value) }));
  };
  const choice = (label, options, chosen, onchange) => h('label', { class: 'setting' }, words(label),
    h('select', { onchange: e => onchange(options.map(o => (Array.isArray(o) ? o[0] : o)).find(v => String(v) === e.target.value)) },
      options.map(o => { const [v, t] = Array.isArray(o) ? o : [o, o]; return h('option', { value: v, selected: v === chosen }, t); })));
  const stepper = (label, value, o, onchange) => {
    const out = h('output', null, value), set = by => { const v = Math.min(o.max ?? Infinity, Math.max(o.min ?? 0, value + by)); if (v !== value) { value = v; out.textContent = v; onchange(v); } };
    return h('div', { class: 'setting' }, words(label), iconButton('back', 'Less: ' + label, () => set(-(o.step ?? 1))), out, iconButton('next', 'More: ' + label, () => set(o.step ?? 1)));
  };
  const settingsList = (...rows) => h('div', { class: 'list' }, ...rows);
  Object.assign(window, { toggle, slider, choice, stepper, settingsList });
})();
