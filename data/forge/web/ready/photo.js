'use strict';
// Photos made small before they are kept: phone photos are 5 to 15 MB each.
// const info = await addPhoto() asks for one, keeps it and gives {id, ...}, or null.
(() => {
  window.smallPhoto = async (file, most = 1600) => {
    const p = await createImageBitmap(file, { imageOrientation: 'from-image' }), s = Math.min(1, most / Math.max(p.width, p.height));
    const c = h('canvas', { width: Math.round(p.width * s), height: Math.round(p.height * s) });
    c.getContext('2d').drawImage(p, 0, 0, c.width, c.height); p.close();
    return await new Promise((yes, no) => c.toBlob(b => (b ? yes(b) : no(new Error('This picture could not be read.'))), 'image/jpeg', .85));
  };
  window.addPhoto = async info => {
    const [f] = await pickFiles('image/*');
    if (!f) return null;
    try { const b = await smallPhoto(f); return await keepFile(new File([b], f.name, { type: 'image/jpeg' }), info); }
    catch { toast('This picture could not be read.'); return null; }
  };
  // An <img> for a kept photo; it fills in by itself.
  window.photo = (id, alt, props) => { const e = h('img', { alt: alt || '', loading: 'lazy', style: { width: '100%', aspectRatio: '1', objectFit: 'cover', borderRadius: '14px', display: 'block', background: 'var(--fill)' }, ...(props || {}) }); fileUrl(id).then(u => { if (u) e.src = u; }); return e; };
  // The whole picture, large, with what goes under it.
  window.bigPhoto = (id, alt, ...under) => { const d = dialog(h('div', { class: 'in' }, photo(id, alt, { style: { width: '100%', maxHeight: '65vh', objectFit: 'contain', borderRadius: '14px' } }), ...under, buttons(button('Close', () => d.close(), 'quiet')))); return d; };
})();
