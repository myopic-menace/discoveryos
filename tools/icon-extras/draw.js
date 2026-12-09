// Draws Discovery's closed folders and file-type icons as SVG (256 box) and
// renders them with Chromium into tools/icon-extras/pictures, named as
// tools/icon-map.txt uses them. tools/make-icon-theme.py then puts them in the theme.
//   node tools/icon-extras/draw.js [a|b]      (folder style; default STYLE below)
//   With demo output instead:  node draw.js --demo OUTDIR [size]
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');
const DEMO = process.argv[2] === '--demo';
const out = DEMO ? process.argv[3] : path.join(__dirname, 'pictures');
const SIZE = DEMO ? +(process.argv[4] || 1024) : 256;
// Folder style: 'a' = one colour for all (teal to lavender), 'b' = colour per folder.
const STYLE = (!DEMO && process.argv[2]) || 'a';
const PIC = {
  'folder': 'plain-folder', 'user-home': 'home-folder', 'user-desktop': 'desktop-folder', 'folder-documents': 'documents-folder',
  'folder-download': 'downloads-folder', 'folder-music': 'music-folder', 'folder-pictures': 'pictures-folder', 'folder-videos': 'videos-folder',
  'folder-publicshare': 'shared-folder', 'folder-templates': 'templates-folder', 'folder-recent': 'recent-folder', 'folder-remote': 'network-folder',
  'application-epub+zip': 'ebook-file', 'image-x-generic': 'image-file', 'x-office-presentation': 'presentation-file', 'text-html': 'web-file',
  'text-x-script': 'script-file', 'text-x-generic-code': 'code-file', 'application-json': 'data-file', 'text-x-markdown': 'markdown-file',
  'font-x-generic': 'font-file', 'application-x-cd-image': 'disk-image-file', 'application-x-executable': 'program-file',
  'application-vnd.flatpak': 'app-package-file', 'text-calendar': 'calendar-file', 'text-x-vcard': 'contact-file',
  'x-office-database': 'database-file', 'image-svg+xml': 'drawing-file', 'message-rfc822': 'email-file', 'application-pgp-keys': 'key-file',
  'application-x-bittorrent': 'torrent-file', 'application-octet-stream': 'other-file',
};

// Glyphs drawn in a 100x100 box, white strokes (class g) or fills (class f).
const G = {
  page: '<path class="g" d="M30 12h28l18 18v54a6 6 0 0 1-6 6H30a6 6 0 0 1-6-6V18a6 6 0 0 1 6-6z"/><path class="g" d="M58 12v18h18M36 52h28M36 66h28"/>',
  download: '<path class="g" d="M50 12v48M30 42l20 20 20-20M18 72v8a8 8 0 0 0 8 8h48a8 8 0 0 0 8-8v-8"/>',
  note: '<path class="g" d="M38 74V22l44-10v52"/><circle class="f" cx="28" cy="74" r="13"/><circle class="f" cx="72" cy="64" r="13"/>',
  picture: '<rect class="g" x="12" y="18" width="76" height="64" rx="10"/><circle class="f" cx="66" cy="38" r="8"/><path class="g" d="M14 74l24-24 18 18 10-10 20 20"/>',
  play: '<rect class="g" x="10" y="20" width="80" height="60" rx="12"/><path class="f" d="M42 36v28l24-14z"/>',
  people: '<circle class="g" cx="38" cy="34" r="13"/><path class="g" d="M14 84c0-14 11-24 24-24s24 10 24 24"/><circle class="g" cx="70" cy="38" r="10"/><path class="g" d="M68 60c11 0 20 9 20 22"/>',
  desktop: '<rect class="g" x="10" y="16" width="80" height="54" rx="8"/><path class="g" d="M38 86h24M50 70v16"/>',
  template: '<rect class="g" x="16" y="12" width="68" height="76" rx="8" stroke-dasharray="12 9"/><path class="g" d="M32 36h36M32 52h36M32 68h20"/>',
  home: '<path class="g" d="M14 48 50 16l36 32"/><path class="g" d="M24 40v42h18V62h16v20h18V40"/>',
  clock: '<circle class="g" cx="50" cy="50" r="36"/><path class="g" d="M50 28v24l16 10"/>',
  globe: '<circle class="g" cx="50" cy="50" r="36"/><path class="g" d="M14 50h72M50 14c-20 20-20 52 0 72M50 14c20 20 20 52 0 72"/>',
  book: '<path class="g" d="M50 28c-10-8-24-10-38-8v58c14-2 28 0 38 8 10-8 24-10 38-8V20c-14-2-28 0-38 8z"/><path class="g" d="M50 28v58"/>',
  slides: '<rect class="g" x="10" y="16" width="80" height="54" rx="8"/><path class="g" d="M50 70v14M34 88l16-6 16 6"/><path class="g" d="M28 56l14-14 10 8 18-18"/>',
  code: '<path class="g" d="M34 26 12 50l22 24M66 26l22 24-22 24M56 18 44 82"/>',
  terminal: '<rect class="g" x="10" y="16" width="80" height="68" rx="10"/><path class="g" d="M26 40l14 12-14 12M48 66h24"/>',
  braces: '<path class="g" d="M36 14c-12 0-14 6-14 16v8c0 8-4 12-10 12 6 0 10 4 10 12v8c0 10 2 16 14 16M64 14c12 0 14 6 14 16v8c0 8 4 12 10 12-6 0-10 4-10 12v8c0 10-2 16-14 16"/>',
  mark: '<rect class="g" x="8" y="22" width="84" height="56" rx="10"/><path class="g" d="M22 64V36l12 14 12-14v28M72 36v28M62 54l10 10 10-10"/>',
  font: '<path class="g" d="M10 80 32 20l22 60M18 60h28"/><circle class="g" cx="74" cy="66" r="13"/><path class="g" d="M87 52v28"/>',
  disc: '<circle class="g" cx="50" cy="50" r="36"/><circle class="g" cx="50" cy="50" r="10"/><path class="g" d="M50 22a28 28 0 0 1 28 28"/>',
  gear: '<circle class="g" cx="50" cy="50" r="13"/><path class="g" d="M50 12v12M50 76v12M12 50h12M76 50h12M23 23l9 9M68 68l9 9M77 23l-9 9M32 68l-9 9"/><circle class="g" cx="50" cy="50" r="27"/>',
  box: '<path class="g" d="M50 10 86 28v44L50 90 14 72V28z"/><path class="g" d="M14 28l36 18 36-18M50 46v44"/>',
  calendar: '<rect class="g" x="12" y="20" width="76" height="66" rx="10"/><path class="g" d="M12 40h76M32 12v16M68 12v16"/><circle class="f" cx="34" cy="58" r="5"/><circle class="f" cx="50" cy="58" r="5"/><circle class="f" cx="66" cy="58" r="5"/><circle class="f" cx="34" cy="72" r="5"/><circle class="f" cx="50" cy="72" r="5"/>',
  contact: '<rect class="g" x="10" y="18" width="80" height="64" rx="10"/><circle class="g" cx="36" cy="44" r="9"/><path class="g" d="M22 70c2-8 8-12 14-12s12 4 14 12M60 40h18M60 56h18"/>',
  database: '<ellipse class="g" cx="50" cy="22" rx="32" ry="10"/><path class="g" d="M18 22v56c0 6 14 10 32 10s32-4 32-10V22M18 50c0 6 14 10 32 10s32-4 32-10"/>',
  pen: '<path class="g" d="M20 80 30 50 64 16l20 20-34 34z"/><path class="g" d="M56 24l20 20M20 80l18-6"/>',
  mail: '<rect class="g" x="10" y="20" width="80" height="60" rx="10"/><path class="g" d="M12 26l38 28 38-28"/>',
  dots: '<circle class="f" cx="26" cy="50" r="8"/><circle class="f" cx="50" cy="50" r="8"/><circle class="f" cx="74" cy="50" r="8"/>',
  table: '<rect class="g" x="12" y="16" width="76" height="68" rx="8"/><path class="g" d="M12 38h76M12 60h76M40 16v68"/>',
  key: '<circle class="g" cx="32" cy="50" r="16"/><path class="g" d="M48 50h40M76 50v14M64 50v10"/>',
  torrent: '<path class="g" d="M50 12v52M32 46l18 18 18-18"/><path class="g" d="M20 76h60M28 88h44"/>',
};

const STROKE = 10;
function mix(a, b, t) {
  const h = x => [1, 3, 5].map(i => parseInt(x.slice(i, i + 2), 16));
  const A = h(a), B = h(b);
  return '#' + A.map((v, i) => Math.round(v * (1 - t) + B[i] * t).toString(16).padStart(2, '0')).join('');
}
// The picture on the front: a deep shade of the icon's own colour, pressed in, with a light lower edge.
function glyph(name, cx, cy, size, colour) {
  const s = size / 100;
  const c = colour, t = `translate(${cx - size / 2} ${cy - size / 2}) scale(${s})`;
  const body = G[name].replace(/class="g"/g, 'class="g" style="stroke:CC"').replace(/class="f"/g, 'class="f" style="fill:CC"');
  return `<g transform="translate(0 2.2)" opacity=".7"><g transform="${t}">${body.replace(/CC/g, '#ffffff')}</g></g>
    <g transform="${t}">${body.replace(/CC/g, c)}</g>`;
}

const defsCommon = (id, c1, c2, c3) => `
  <linearGradient id="fill${id}" x1="0" y1="0" x2="0.7" y2="1"><stop offset="0" stop-color="${c1}"/><stop offset=".55" stop-color="${c2}"/><stop offset="1" stop-color="${c3}"/></linearGradient>
  <linearGradient id="gloss${id}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".55"/><stop offset=".35" stop-color="#fff" stop-opacity=".08"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></linearGradient>
  <radialGradient id="shine${id}" cx=".25" cy=".15" r=".8"><stop offset="0" stop-color="#fff" stop-opacity=".35"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient>
  <filter id="sh" x="-20%" y="-20%" width="140%" height="150%"><feDropShadow dx="0" dy="6" stdDeviation="7" flood-color="#060b1c" flood-opacity=".35"/></filter>
  <filter id="gs" x="-30%" y="-30%" width="160%" height="160%"><feDropShadow dx="0" dy="2.5" stdDeviation="3" flood-color="#1b2458" flood-opacity=".45"/><feDropShadow dx="0" dy="0" stdDeviation="4" flood-color="#ffffff" flood-opacity=".35"/></filter>`;

const style = `<style>.g{fill:none;stroke:#fff;stroke-width:${STROKE};stroke-linecap:round;stroke-linejoin:round}.f{fill:#fff}</style>`;

function folder(id, [c1, c2, c3], back, glyphName) {
  // Closed folder: back panel with tab, front panel covers it.
  const backPath = 'M44 34h46c6 0 10 2 14 7l9 11h99c12 0 20 8 20 20v120H24V54c0-12 8-20 20-20z';
  const front = 'M38 74h180c13 0 21 8 20 21l-6 106c-1 13-9 21-22 21H46c-13 0-21-8-22-21L18 95c-1-13 7-21 20-21z';
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="${SIZE}" height="${SIZE}">${style}<defs>${defsCommon(id, c1, c2, c3)}
    <linearGradient id="back${id}" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${back[0]}"/><stop offset="1" stop-color="${back[1]}"/></linearGradient></defs>
    <g filter="url(#sh)">
      <path d="${backPath}" fill="url(#back${id})"/>
      <path d="${backPath}" fill="none" stroke="#fff" stroke-opacity=".35" stroke-width="2.5"/>
      <path d="M40 66h176" stroke="#fff" stroke-opacity=".45" stroke-width="3" stroke-linecap="round"/>
      <path d="${front}" fill="url(#fill${id})"/>
      <path d="${front}" fill="url(#shine${id})"/>
      <path d="${front}" fill="url(#gloss${id})" opacity=".9"/>
      <path d="${front}" fill="none" stroke="#fff" stroke-opacity=".6" stroke-width="3"/>
    </g>
    ${glyphName ? glyph(glyphName, 128, 150, 92, mix(c3, '#1a1f4a', .55)) : ''}
  </svg>`;
}

function file(id, [c1, c2, c3], glyphName, ear = '#ffffff') {
  const page = 'M66 16h98l52 52v148c0 13-9 22-22 22H66c-13 0-22-9-22-22V38c0-13 9-22 22-22z';
  const earP = 'M164 16v34c0 11 7 18 18 18h34z';
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="${SIZE}" height="${SIZE}">${style}<defs>${defsCommon(id, c1, c2, c3)}</defs>
    <g filter="url(#sh)">
      <path d="${page}" fill="url(#fill${id})"/>
      <path d="${page}" fill="url(#shine${id})"/>
      <path d="${page}" fill="url(#gloss${id})" opacity=".8"/>
      <path d="${page}" fill="none" stroke="#fff" stroke-opacity=".6" stroke-width="3"/>
      <path d="${earP}" fill="${ear}" fill-opacity=".55"/>
      <path d="${earP}" fill="none" stroke="#fff" stroke-opacity=".7" stroke-width="2.5" stroke-linejoin="round"/>
    </g>
    ${glyph(glyphName, 130, 154, 100, mix(c3, '#1a1f4a', .55))}
  </svg>`;
}

// Folder colours. "one" = the matching set (teal to lavender, like today); others colour-coded.
const ONE = ['#a6f0ee', '#8fc8f4', '#a596f2'];
const ONEBACK = ['#5fbcd6', '#6f6fd8'];
const folders = [
  // name, glyph, colour-coded front, back
  ['folder', null, ONE, ONEBACK],
  ['user-home', 'home', ['#b2f4e4', '#7cc9f0', '#7f9cf0'], ['#4cb0c4', '#5876d8']],
  ['user-desktop', 'desktop', ['#bfe0ff', '#93b2fb', '#8e88f0'], ['#6aa0e8', '#6a62d8']],
  ['folder-documents', 'page', ['#b8f0ff', '#7cc4f6', '#5f8cec'], ['#4aa6d8', '#4a68d0']],
  ['folder-download', 'download', ['#b6f8dc', '#72dcc0', '#4ab4b8'], ['#3aae9c', '#3a8cb0']],
  ['folder-music', 'note', ['#ffd0e6', '#f6a0cc', '#d87cc8'], ['#d470a8', '#a45cc0']],
  ['folder-pictures', 'picture', ['#ffe2b8', '#f9b48c', '#ee8c8c'], ['#e0906a', '#c86a80']],
  ['folder-videos', 'play', ['#e2d0ff', '#b89cf8', '#8e74ec'], ['#9a78e0', '#6c50c8']],
  ['folder-publicshare', 'people', ['#c4f2ff', '#8edcf2', '#6cb4ea'], ['#50b4d8', '#4a84d0']],
  ['folder-templates', 'template', ['#fff0bc', '#f8d08c', '#eaa878'], ['#d8a85c', '#c88060']],
  ['folder-recent', 'clock', ['#d4f0ff', '#a4c8f8', '#8ca0ee'], ['#6c9ce0', '#6676d0']],
  ['folder-remote', 'globe', ['#c8f6ee', '#8ed8e8', '#7aa8ec'], ['#4cb4c8', '#5a80d0']],
];

const files = [
  ['application-epub+zip', 'Book (epub)', 'book', ['#c4f8e0', '#7adcc4', '#4cb0b4']],
  ['image-x-generic', 'Picture', 'picture', ['#ffe2bc', '#f8b090', '#ec8a96']],
  ['x-office-presentation', 'Slides', 'slides', ['#ffe0b4', '#f8b47c', '#f08a64']],
  ['x-office-spreadsheet', 'Spreadsheet', 'table', ['#d0fcc8', '#88e0a4', '#4cbc94']],
  ['x-office-document', 'Document', 'page', ['#c8ecff', '#8cc4f8', '#6a8cec']],
  ['text-html', 'Web page', 'globe', ['#c4e4ff', '#8eb8fa', '#7a86ee']],
  ['text-x-script', 'Script', 'terminal', ['#c8f4ec', '#86d0d4', '#5c9cd0']],
  ['text-x-generic-code', 'Code', 'code', ['#d4ecff', '#98bcf6', '#8a8cec']],
  ['application-json', 'Data (json)', 'braces', ['#ead8ff', '#c0a4f6', '#9a7ce8']],
  ['text-x-markdown', 'Markdown', 'mark', ['#d8e8fc', '#a8bcf0', '#8a96e0']],
  ['font-x-generic', 'Font', 'font', ['#ffd4ea', '#f6a4cc', '#de84bc']],
  ['application-x-cd-image', 'Disk image (iso)', 'disc', ['#e0eaf8', '#b0c4ec', '#8c9ee0']],
  ['application-x-executable', 'Program', 'gear', ['#ccf6dc', '#8cdcb8', '#5cb8b0']],
  ['application-vnd.flatpak', 'App package', 'box', ['#d0dcff', '#9cb0fa', '#7a86ee']],
  ['text-calendar', 'Calendar event', 'calendar', ['#ffd6d0', '#f6a8a8', '#e4849c']],
  ['text-x-vcard', 'Contact', 'contact', ['#c8f0ff', '#90d0f4', '#6aa4ea']],
  ['x-office-database', 'Database', 'database', ['#e4dcff', '#b8acf4', '#9488e4']],
  ['image-svg+xml', 'Drawing (svg)', 'pen', ['#ffe8c4', '#f8c494', '#eaa080']],
  ['message-rfc822', 'Email', 'mail', ['#cce8ff', '#94c0f6', '#7a9cec']],
  ['application-pgp-keys', 'Key', 'key', ['#fff2c4', '#f6d498', '#e8b07c']],
  ['application-x-bittorrent', 'Torrent', 'torrent', ['#d4f4e8', '#98d8cc', '#6cb0c4']],
  ['application-octet-stream', 'Other file', 'dots', ['#e4ecf8', '#bccaE8', '#9aa8d8']],
];

(async () => {
  const b = await chromium.launch(); const p = await b.newPage({ viewport: { width: SIZE, height: SIZE } });
  const jobs = [];
  if (DEMO) {
    folders.forEach(([n, g, c, back], i) => {
      jobs.push([`folder-coded/${n}`, folder('c' + i, c, back, g)]);
      jobs.push([`folder-one/${n}`, folder('o' + i, ONE, ONEBACK, g)]);
    });
    files.forEach(([n, , g, c], i) => jobs.push([`files/${n}`, file('f' + i, c, g)]));
  } else {
    folders.forEach(([n, g, c, back], i) => jobs.push([PIC[n], STYLE === 'b' ? folder('c' + i, c, back, g) : folder('o' + i, ONE, ONEBACK, g)]));
    files.forEach(([n, , g, c], i) => { if (PIC[n]) jobs.push([PIC[n], file('f' + i, c, g)]); });
  }
  for (const [name, svg] of jobs) {
    const f = path.join(out, `${name}.png`);
    fs.mkdirSync(path.dirname(f), { recursive: true });
    await p.setContent(`<html><body style="margin:0;background:transparent">${svg}</body></html>`);
    await p.locator('svg').screenshot({ path: f, omitBackground: true });
  }
  if (DEMO) fs.writeFileSync(`${out}/labels.json`, JSON.stringify({ files: files.map(f => [f[0], f[1]]), folders: folders.map(f => f[0]) }));
  await b.close();
})();
