'use strict';
// Tables as text, for spreadsheets. csvOf(rows, columns) and readCsv(text).
(() => {
  const cell = v => { v = v === null || v === undefined ? '' : String(v); return /[",\n\r;]/.test(v) || v !== v.trim() ? '"' + v.replace(/"/g, '""') + '"' : v; };
  // columns: [['date','Date'], ['kg','Weight']], a name in each row and its heading.
  window.csvOf = (rows, columns) => [columns.map(c => cell(c[1])), ...rows.map(r => columns.map(c => cell(r[c[0]])))].map(l => l.join(',')).join('\r\n') + '\r\n';
  // [{Date:'2026-01-02', Weight:'71'}, ...]: values are text, by heading.
  window.readCsv = text => {
    text = text.replace(/^\uFEFF/, '');
    const line = text.split('\n', 1)[0], split = [',', ';', '\t'].sort((a, b) => line.split(b).length - line.split(a).length)[0], rows = [[]];
    let now = '', inside = false;
    const end = () => { rows[rows.length - 1].push(now.trim()); now = ''; };
    for (let i = 0; i < text.length; i++) {
      const c = text[i];
      if (inside) { if (c !== '"') now += c; else if (text[i + 1] === '"') { now += c; i++; } else inside = false; }
      else if (c === '"' && !now.trim()) { now = ''; inside = true; }
      else if (c === split) end();
      else if (c === '\n') { end(); rows.push([]); }
      else if (c !== '\r') now += c;
    }
    end();
    const full = rows.filter(r => r.some(v => v !== '')), heads = full.shift() || [];
    return full.map(r => Object.fromEntries(heads.map((n, i) => [n, r[i] ?? ''])));
  };
})();
