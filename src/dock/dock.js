/* Asmo dock */
const $ = (s, el = document) => el.querySelector(s);
const $$ = (s, el = document) => [...el.querySelectorAll(s)];
const api = window.asmo;
const esc = s => String(s ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));

let db = { settings: {}, pins: [] };
let wins = { fg: -1, list: [] };
let targets = {};            // pin id -> lower-case exe path it starts
const icons = {};            // path -> data URL (or null)
const bar = $('#bar'), pop = $('#pop'), tip = $('#tip');
let popFor = null;           // key of the tile the popup belongs to
let hoverTimer = null, popCloseTimer = null;
let launching = {};          // pin id -> time, for the bounce until a window appears

/* ============================================================ grouping */
const keyOf = w => {
  const e = (w.e || '').toLowerCase();
  if (!e || e.endsWith('\\applicationframehost.exe')) return 'title:' + w.t;   // Store apps share one host process
  return e;
};
const COLORS = ['#ff7a59', '#4ade80', '#38bdf8', '#a78bfa', '#f472b6', '#facc15'];
const colorFor = s => COLORS[[...s].reduce((a, c) => a + c.charCodeAt(0), 0) % COLORS.length];
function appName(w) {
  const e = w.e || '';
  const base = e.split('\\').pop().replace(/\.exe$/i, '');
  if (!base || /^applicationframehost$/i.test(base)) return w.t.split(' - ').pop();
  return base.charAt(0).toUpperCase() + base.slice(1);
}
function groups() {
  const g = new Map();
  for (const w of wins.list) {
    const k = keyOf(w);
    if (!g.has(k)) g.set(k, { key: k, exe: w.e, name: appName(w), windows: [] });
    g.get(k).windows.push(w);
  }
  return g;
}

/* ============================================================ icons */
async function iconFor(p) {
  if (!p) return null;
  if (p in icons) return icons[p];
  icons[p] = null;
  icons[p] = await api.dockIcon(p);
  return icons[p];
}
function iconHtml(src, name) {
  return src ? `<img src="${src}" alt="">` : `<span class="letter" style="background:${colorFor(name || '?')}">${esc((name || '?').trim().charAt(0).toUpperCase())}</span>`;
}
const URI_GLYPH = `<span class="letter" style="background:#2a2a31;color:#f2f2f4"><svg viewBox="0 0 24 24" style="width:60%;height:60%"><circle cx="12" cy="12" r="3"/><path d="M12 2v3M12 19v3M4.2 4.2l2.1 2.1M17.7 17.7l2.1 2.1M2 12h3M19 12h3M4.2 19.8l2.1-2.1M17.7 6.3l2.1-2.1"/></svg></span>`;

/* ============================================================ render */
function tileHtml(o) {
  const dots = o.count ? `<span class="dots">${'<i></i>'.repeat(Math.min(o.count, 3))}</span>` : '';
  return `<button class="tile ${o.cls || ''}" data-k="${esc(o.k)}" ${o.pin ? `data-pin="${o.pin}" draggable="true"` : ''}><span class="ic">${o.icon}</span>${dots}</button>`;
}
async function render() {
  const g = groups();
  const used = new Set();
  const pins = db.pins || [];
  const pinHtml = [];
  for (const p of pins) {
    let grp = null;
    const t = targets[p.id];
    if (t && g.has(t)) { grp = g.get(t); used.add(t); }
    if (grp && launching[p.id]) delete launching[p.id];
    const src = p.kind === 'uri' ? null : await iconFor(p.path);
    const icon = p.kind === 'uri' ? URI_GLYPH : iconHtml(src, p.name);
    const active = grp && grp.windows.some(w => w.h === wins.fg);
    pinHtml.push(tileHtml({ k: 'pin:' + p.id, pin: p.id, icon, count: grp ? grp.windows.length : 0, cls: [p.kind === 'folder' && 'folder', active && 'active', launching[p.id] && 'bounce'].filter(Boolean).join(' ') }));
  }
  $('#apps').innerHTML = pinHtml.join('');
  const runHtml = [];
  for (const [k, grp] of g) {
    if (used.has(k)) continue;
    const src = await iconFor(grp.exe);
    const active = grp.windows.some(w => w.h === wins.fg);
    runHtml.push(tileHtml({ k: 'run:' + k, icon: iconHtml(src, grp.name), count: grp.windows.length, cls: active ? 'active' : '' }));
  }
  $('#running').innerHTML = runHtml.join('');
  $('#runSep').classList.toggle('hide', !runHtml.length);
  if (popFor && popFor.startsWith('win:')) refreshPreviewTitles();
  sendShape();
}

/* ============================================================ what a tile stands for */
function infoFor(tile) {
  const k = tile.dataset.k;
  const g = groups();
  if (k.startsWith('pin:')) {
    const pin = (db.pins || []).find(p => p.id === k.slice(4));
    if (!pin) return null;
    const t = targets[pin.id];
    const grp = t && g.get(t);
    return { kind: 'pin', pin, name: pin.name, exe: pin.kind === 'file' && /\.exe$/i.test(pin.path) ? pin.path : (grp && grp.exe), windows: grp ? grp.windows : [] };
  }
  if (k.startsWith('run:')) {
    const grp = g.get(k.slice(4));
    if (!grp) return null;
    return { kind: 'run', name: grp.name, exe: grp.exe, windows: grp.windows };
  }
  return null;
}

/* ============================================================ clicks */
function focusOrMinimize(ws) {
  if (ws.length === 1) {
    const w = ws[0];
    if (w.h === wins.fg && !w.min) api.dockCmd('minimize ' + w.h); else api.dockCmd('activate ' + w.h);
    return true;
  }
  return false;
}
bar.addEventListener('click', e => {
  const tile = e.target.closest('.tile'); if (!tile) return;
  if (tile.id === 'startBtn') return api.dockCmd('start');
  if (tile.id === 'binBtn') return api.dockBin();
  const info = infoFor(tile); if (!info) return;
  hideTip();
  if (info.kind === 'pin' && info.pin.kind === 'folder') return popFor === tile.dataset.k ? closePop() : showStack(tile, info.pin);
  if (info.windows.length) {
    if (!focusOrMinimize(info.windows)) showPreviews(tile, info, true);
    return;
  }
  if (info.kind === 'pin') {
    api.dockLaunch(info.pin.id);
    if (info.pin.kind === 'file') { launching[info.pin.id] = Date.now(); tile.classList.add('bounce'); setTimeout(() => { delete launching[info.pin.id]; tile.classList.remove('bounce'); }, 1800); }
  }
});
bar.addEventListener('auxclick', e => {           // middle click opens a new window
  if (e.button !== 1) return;
  const tile = e.target.closest('.tile'); if (!tile) return;
  const info = infoFor(tile); if (!info) return;
  if (info.kind === 'pin') api.dockLaunch(info.pin.id); else if (info.exe) api.dockLaunchExe(info.exe);
});
bar.addEventListener('contextmenu', e => {
  e.preventDefault();
  const tile = e.target.closest('.tile'); if (!tile) return;
  closePop(); hideTip();
  if (tile.id === 'binBtn') return api.dockMenu({ kind: 'bin' });
  if (tile.id === 'startBtn') return api.dockMenu({ kind: 'start' });
  const info = infoFor(tile); if (!info) return;
  api.dockMenu({ pinId: info.pin && info.pin.id, exe: info.exe, name: info.name, windows: info.windows.map(w => ({ h: w.h, t: w.t })) });
});

/* ============================================================ hover: magnify, tooltip, previews */
const MAG = 0.32;   // how much the icon under the mouse grows
bar.addEventListener('mousemove', e => {
  if (db.settings.dockMagnify === false) return;
  const base = db.settings.dockSize || 48;
  for (const t of $$('.tile', bar)) {
    const r = t.getBoundingClientRect();                       // includes the current scale, so use its centre only
    const d = Math.abs(e.clientX - (r.left + r.width / 2)) / base;
    const s = 1 + MAG * Math.max(0, 1 - d / 2.2) ** 2;
    t.style.transform = `scale(${s.toFixed(3)})`;
    t.style.margin = `0 ${((s - 1) * base / 2).toFixed(1)}px`;
  }
});
bar.addEventListener('mouseenter', () => { bar.classList.add('hover'); sendShape(); });
bar.addEventListener('mouseleave', () => {
  bar.classList.remove('hover');
  $$('.tile', bar).forEach(t => { t.style.transform = ''; t.style.margin = ''; });
  clearTimeout(hoverTimer); hideTip();
  schedulePopClose();
  setTimeout(sendShape, 200);
});
bar.addEventListener('mouseover', e => {
  const tile = e.target.closest('.tile'); if (!tile) return;
  clearTimeout(hoverTimer);
  if (popFor && popFor !== tile.dataset.k && popFor.startsWith('win:')) closePop();
  if (popFor) { cancelPopClose(); return; }
  let label = tile.title || '';
  const info = tile.dataset.k ? infoFor(tile) : null;
  if (info) label = info.windows.length === 1 ? info.windows[0].t : info.name;
  if (label) showTip(tile, label);
  if (info && info.windows.length) hoverTimer = setTimeout(() => showPreviews(tile, info), 550);
});

function showTip(tile, text) {
  tip.textContent = text;
  tip.classList.add('show');
  const r = tile.getBoundingClientRect();
  const w = tip.offsetWidth;
  tip.style.left = Math.max(6, Math.min(innerWidth - w - 6, r.left + r.width / 2 - w / 2)) + 'px';
  tip.style.top = (bar.getBoundingClientRect().top - tip.offsetHeight - 18) + 'px';
  sendShape();
}
function hideTip() { tip.classList.remove('show'); sendShape(); }

function placePop(tile) {
  const r = tile.getBoundingClientRect();
  const w = pop.offsetWidth;
  pop.style.left = Math.max(8, Math.min(innerWidth - w - 8, r.left + r.width / 2 - w / 2)) + 'px';
  pop.style.top = (bar.getBoundingClientRect().top - pop.offsetHeight - 14) + 'px';
}
async function showPreviews(tile, info, fromClick) {
  hideTip();
  const key = 'win:' + tile.dataset.k;
  popFor = key;
  const icon = await iconFor(info.exe);
  pop.innerHTML = `<div class="pop-title"><span>${esc(info.name)}</span></div><div class="previews">${info.windows.slice(0, 6).map(w => `
    <div class="pv ${w.h === wins.fg ? 'fg' : ''}" data-h="${w.h}">
      <div class="pt">${icon ? `<img src="${icon}">` : ''}<span>${esc(w.t)}</span><button class="close" data-close="${w.h}" title="Close">✕</button></div>
      <div class="shot">${w.min ? 'Minimized' : ''}</div>
    </div>`).join('')}</div>`;
  pop.classList.add('show');
  placePop(tile); sendShape();
  const thumbs = await api.dockThumbs(info.windows.map(w => w.h));
  if (popFor !== key) return;
  for (const [h, url] of Object.entries(thumbs)) {
    const s = pop.querySelector(`.pv[data-h="${h}"] .shot`);
    if (s) { s.style.backgroundImage = `url('${url}')`; s.textContent = ''; }
  }
  void fromClick;
}
function refreshPreviewTitles() {
  const live = new Set(wins.list.map(w => w.h));
  $$('.pv', pop).forEach(pv => { if (!live.has(Number(pv.dataset.h))) pv.remove(); });
  if (!$$('.pv', pop).length) closePop();
}
pop.addEventListener('click', async e => {
  const c = e.target.closest('[data-close]');
  if (c) { e.stopPropagation(); api.dockCmd('close ' + c.dataset.close); c.closest('.pv').style.opacity = .4; return; }
  const pv = e.target.closest('.pv');
  if (pv) { api.dockCmd('activate ' + pv.dataset.h); closePop(); return; }
  const si = e.target.closest('.si');
  if (si) { api.dockOpenPath(si.dataset.p); closePop(); return; }
  const op = e.target.closest('[data-open]');
  if (op) { api.dockOpenPath(op.dataset.open); closePop(); }
});
pop.addEventListener('mouseenter', cancelPopClose);
pop.addEventListener('mouseleave', schedulePopClose);
function schedulePopClose() { clearTimeout(popCloseTimer); popCloseTimer = setTimeout(() => { if (popFor && popFor.startsWith('win:')) closePop(); }, 350); }
function cancelPopClose() { clearTimeout(popCloseTimer); }
function closePop() { popFor = null; pop.classList.remove('show'); pop.innerHTML = ''; sendShape(); }
document.addEventListener('mousedown', e => { if (popFor && !pop.contains(e.target) && !bar.contains(e.target)) closePop(); });
window.addEventListener('blur', () => { if (popFor && popFor.startsWith('stack:')) closePop(); });

/* ============================================================ folder stacks */
async function showStack(tile, pin) {
  hideTip();
  popFor = tile.dataset.k;
  pop.innerHTML = `<div class="pop-title"><span>${esc(pin.name)}</span><button data-open="${esc(pin.path)}">Open in Explorer ›</button></div><div class="stack"><div class="empty">Loading…</div></div>`;
  pop.classList.add('show'); placePop(tile); sendShape();
  const items = await api.dockFolder(pin.path);
  if (popFor !== tile.dataset.k) return;
  const box = $('.stack', pop);
  box.innerHTML = items.length ? items.map(i => `<div class="si" data-p="${esc(i.path)}" title="${esc(i.name)}"><span class="gl" data-icon="${esc(i.path)}">${i.dir ? '📁' : '📄'}</span><div>${esc(i.name)}</div></div>`).join('') : '<div class="empty">This folder is empty.</div>';
  placePop(tile); sendShape();
  for (const el of $$('[data-icon]', box)) {
    const src = await iconFor(el.dataset.icon);
    if (src && el.isConnected) el.outerHTML = `<img src="${src}" alt="">`;
  }
}

/* ============================================================ drag: pin files, reorder pins */
let dragPin = null;
bar.addEventListener('dragstart', e => {
  const t = e.target.closest('.tile[data-pin]'); if (!t) return;
  dragPin = t.dataset.pin; t.classList.add('dragging');
  e.dataTransfer.setData('text/asmo-pin', dragPin); e.dataTransfer.effectAllowed = 'move';
  closePop(); hideTip();
});
bar.addEventListener('dragend', () => { dragPin = null; $$('.tile').forEach(t => t.classList.remove('dragging', 'drop-before')); bar.classList.remove('drop-target'); });
function dropIndex(x) {
  const tiles = $$('#apps .tile');
  for (let i = 0; i < tiles.length; i++) { const r = tiles[i].getBoundingClientRect(); if (x < r.left + r.width / 2) return i; }
  return tiles.length;
}
bar.addEventListener('dragover', e => {
  e.preventDefault();
  bar.classList.toggle('drop-target', !dragPin);
  const i = dropIndex(e.clientX);
  $$('#apps .tile').forEach((t, k) => t.classList.toggle('drop-before', k === i));
});
bar.addEventListener('dragleave', e => { if (!bar.contains(e.relatedTarget)) { bar.classList.remove('drop-target'); $$('.tile').forEach(t => t.classList.remove('drop-before')); } });
bar.addEventListener('drop', e => {
  e.preventDefault();
  const i = dropIndex(e.clientX);
  bar.classList.remove('drop-target'); $$('.tile').forEach(t => t.classList.remove('drop-before'));
  if (dragPin) {
    const from = (db.pins || []).findIndex(p => p.id === dragPin);
    api.dockMove(dragPin, from < i ? i - 1 : i);
  } else if (e.dataTransfer.files.length) {
    api.dockPinFiles(e.dataTransfer.files, i);
  }
});

/* ============================================================ click-through shape */
function sendShape() {
  requestAnimationFrame(() => {
    const rects = [];
    const b = bar.getBoundingClientRect();
    const grow = bar.classList.contains('hover') && db.settings.dockMagnify !== false ? b.height * 0.45 : 0;
    rects.push({ x: b.left - 4, y: b.top - 4 - grow, width: b.width + 8, height: b.height + 8 + grow });
    if (pop.classList.contains('show')) { const p = pop.getBoundingClientRect(); rects.push({ x: p.left - 2, y: p.top - 2, width: p.width + 4, height: p.bottom - p.top + 18 }); }
    api.dockShape(rects);
  });
}
window.addEventListener('resize', sendShape);

/* ============================================================ data */
function applySettings() {
  const s = db.settings || {};
  document.documentElement.style.setProperty('--accent', s.accent || '#ff7a59');
  document.documentElement.style.setProperty('--s', (s.dockSize || 48) + 'px');
}
api.onDb(async d => { db = d; targets = await api.dockTargets(); applySettings(); render(); });
api.onWindows(w => { wins = w; render(); });

(async function init() {
  db = await api.getDb();
  targets = await api.dockTargets();
  const st = await api.dockState();
  if (st.windows && st.windows.list) wins = st.windows;
  applySettings();
  await render();
})();
