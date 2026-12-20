/* Asmo renderer */
const $ = (s, el = document) => el.querySelector(s);
const $$ = (s, el = document) => [...el.querySelectorAll(s)];
const api = window.asmo;
const esc = s => String(s ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const pad = n => String(n).padStart(2, '0');
const fmtDur = s => { s = Math.max(0, Math.floor(s || 0)); return `${Math.floor(s / 60)}:${pad(s % 60)}`; };

let db = { settings: {}, reminders: [], clipboard: [], shelf: [] };
let sys = { media: null, volume: null, muted: null };
let isOpen = false;
let tab = 'home';
let alert = null;
const island = $('#island');

/* ============================================================ open / close + click-through shape */
function sendShape() {
  const r = island.getBoundingClientRect();
  api.shape({ x: r.left - 2, y: 0, width: r.width + 4, height: r.height + 2 });
}
function shapeFor(w, h) { api.shape({ x: (window.innerWidth - w) / 2 - 2, y: 0, width: w + 4, height: h + 2 }); }

let closeTimer = null;
function open(tabName) {
  clearTimeout(closeTimer);
  if (tabName) showTab(tabName);
  if (isOpen) return;
  isOpen = true;
  shapeFor(720, 420);                     // grow the clickable area first, then animate
  island.classList.add('open');
  onTabShown(tab);
}
function close() {
  if (!isOpen) return;
  if (document.activeElement && document.activeElement.tagName === 'INPUT' && document.activeElement.value) return; // typing
  isOpen = false;
  island.classList.remove('open');
  document.activeElement && document.activeElement.blur && document.activeElement.blur();
  api.blur();
  setTimeout(() => { if (!isOpen) { renderPill(); sendShape(); } }, 430);
}
island.addEventListener('mouseenter', () => { clearTimeout(closeTimer); open(); });
island.addEventListener('mouseleave', () => { clearTimeout(closeTimer); closeTimer = setTimeout(close, 350); });
island.addEventListener('mousedown', () => api.focus());
document.addEventListener('keydown', e => { if (e.key === 'Escape') { $$('input').forEach(i => i.blur()); isOpen = true; close(); } });
island.addEventListener('transitionend', e => { if (e.target === island && !isOpen) sendShape(); });

// dragging files onto the closed pill opens the shelf
island.addEventListener('dragenter', e => { e.preventDefault(); island.classList.add('dragover'); open('shelf'); });
island.addEventListener('dragover', e => e.preventDefault());
island.addEventListener('dragleave', e => { if (!island.contains(e.relatedTarget)) island.classList.remove('dragover'); });
island.addEventListener('drop', e => { e.preventDefault(); island.classList.remove('dragover'); if (e.dataTransfer.files.length) api.shelfAddFiles(e.dataTransfer.files); });

/* ============================================================ tabs */
$$('#rail button').forEach(b => b.addEventListener('click', () => showTab(b.dataset.tab)));
function showTab(t) {
  tab = t;
  $$('#rail button').forEach(b => b.classList.toggle('on', b.dataset.tab === t));
  $$('.view').forEach(v => v.classList.toggle('on', v.id === 'view-' + t));
  onTabShown(t);
}
function onTabShown(t) {
  if (t === 'calendar') renderCalendar();
  if (t === 'shelf') renderPhone();
  if (t === 'settings') renderSettings();
  if (t === 'music') { renderMusic(true); }
}
api.onOpenTab(t => open(t));

/* ============================================================ collapsed pill */
function clockText(d = new Date(), withAmPm = true) {
  if (db.settings.use24h) return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
  const h = d.getHours() % 12 || 12;
  return `${h}:${pad(d.getMinutes())}${withAmPm ? (d.getHours() < 12 ? ' AM' : ' PM') : ''}`;
}
const barsHtml = playing => `<div class="bars ${playing ? '' : 'paused'}"><i></i><i></i><i></i><i></i></div>`;
function renderPill() {
  const L = $('#pillLeft'), M = $('#pillMid'), R = $('#pillRight');
  let wide = false, alerting = false;
  if (alert) {
    alerting = true;
    L.innerHTML = '<div class="dot"></div>';
    M.innerHTML = `<span class="alert-text">${esc(alert.text)}</span>`;
    R.innerHTML = '';
  } else if (timer.running) {
    wide = true;
    L.innerHTML = `<svg viewBox="0 0 24 24" style="color:var(--accent)"><circle cx="12" cy="13" r="8"/><path d="M12 9v4l3 2"/></svg>`;
    M.textContent = `${timer.mode} · ${fmtDur(timer.left)}`;
    R.innerHTML = '';
  } else if (sys.media && sys.media.title) {
    wide = true;
    L.innerHTML = `<div class="mini-art" style="${sys.media.art ? `background-image:url('${sys.media.art}')` : ''}"></div>`;
    M.textContent = [sys.media.title, sys.media.artist].filter(Boolean).join(' — ');
    R.innerHTML = barsHtml(sys.media.playing);
  } else {
    L.innerHTML = '';
    M.textContent = clockText();
    R.innerHTML = '';
  }
  island.classList.toggle('wide', wide && !alerting);
  island.classList.toggle('alerting', alerting);
}
api.onAlert(a => {
  alert = a;
  renderPill();
  if (!isOpen) setTimeout(sendShape, 450);
  clearTimeout(api._alertT);
  api._alertT = setTimeout(() => { alert = null; renderPill(); if (!isOpen) setTimeout(sendShape, 450); }, 6000);
});

/* ============================================================ home */
function renderHome() {
  const d = new Date();
  const t = clockText(d, false);
  $('#homeTime').innerHTML = esc(t) + (db.settings.use24h ? '' : `<small>${d.getHours() < 12 ? 'AM' : 'PM'}</small>`);
  $('#homeDate').textContent = d.toLocaleDateString(undefined, { weekday: 'long', month: 'long', day: 'numeric' });
  const m = sys.media;
  $('#homeNow').innerHTML = m && m.title ? `
    <div class="art" style="${m.art ? `background-image:url('${m.art}')` : ''}">${m.art ? '' : '♪'}</div>
    <div class="now-info"><div class="t">${esc(m.title)}</div><div class="a">${esc(m.artist)}</div>
      <div class="now-ctl"><button data-m="prev">⏮</button><button data-m="toggle">${m.playing ? '⏸' : '▶'}</button><button data-m="next">⏭</button></div></div>`
    : `<div class="art" style="width:64px;height:64px">♪</div><div class="now-info"><div class="t">Nothing playing</div><div class="a">Music from any app shows here</div></div>`;
  const up = db.reminders.filter(r => !r.done && r.when >= Date.now() - 60000).slice(0, 4);
  $('#homeNext').innerHTML = up.length ? up.map(r => `<div class="item"><span class="time">${esc(relDay(r.when))}</span><span class="txt">${esc(r.text)}</span></div>`).join('')
    : '<div class="empty">Nothing coming up. Add reminders in the calendar.</div>';
}
$('#homeNow').addEventListener('click', e => { const b = e.target.closest('[data-m]'); if (b) mediaCmd(b.dataset.m); });
$('#searchForm').addEventListener('submit', e => {
  e.preventDefault(); const q = $('#searchInput').value.trim(); if (!q) return;
  api.openUrl(/^https?:\/\//.test(q) ? q : 'https://www.google.com/search?q=' + encodeURIComponent(q));
  $('#searchInput').value = '';
});
function relDay(ms) {
  const d = new Date(ms), now = new Date();
  const sameDay = (a, b) => a.toDateString() === b.toDateString();
  const tmr = new Date(now); tmr.setDate(now.getDate() + 1);
  const time = clockText(d);
  if (sameDay(d, now)) return time;
  if (sameDay(d, tmr)) return 'Tomorrow ' + time;
  return d.toLocaleDateString(undefined, { month: 'short', day: 'numeric' }) + ' ' + time;
}

/* ============================================================ weather (Open-Meteo, no key needed) */
const WMO = { 0: ['☀️', 'Clear'], 1: ['🌤️', 'Mostly clear'], 2: ['⛅', 'Partly cloudy'], 3: ['☁️', 'Cloudy'], 45: ['🌫️', 'Fog'], 48: ['🌫️', 'Fog'],
  51: ['🌦️', 'Drizzle'], 53: ['🌦️', 'Drizzle'], 55: ['🌦️', 'Drizzle'], 61: ['🌧️', 'Rain'], 63: ['🌧️', 'Rain'], 65: ['🌧️', 'Heavy rain'],
  66: ['🌧️', 'Freezing rain'], 67: ['🌧️', 'Freezing rain'], 71: ['🌨️', 'Snow'], 73: ['🌨️', 'Snow'], 75: ['❄️', 'Heavy snow'], 77: ['🌨️', 'Snow'],
  80: ['🌦️', 'Showers'], 81: ['🌧️', 'Showers'], 82: ['⛈️', 'Heavy showers'], 85: ['🌨️', 'Snow showers'], 86: ['🌨️', 'Snow showers'],
  95: ['⛈️', 'Thunderstorm'], 96: ['⛈️', 'Thunderstorm'], 99: ['⛈️', 'Thunderstorm'] };
async function loadWeather() {
  const s = db.settings;
  if (s.lat == null) return;
  try {
    const u = `https://api.open-meteo.com/v1/forecast?latitude=${s.lat}&longitude=${s.lon}&current=temperature_2m,weather_code,apparent_temperature&hourly=temperature_2m,weather_code&daily=temperature_2m_max,temperature_2m_min&forecast_days=2&timezone=auto`;
    const w = await (await fetch(u)).json();
    const [ic, label] = WMO[w.current.weather_code] || ['🌡️', ''];
    const nowH = new Date(w.current.time).getHours();
    const startIdx = w.hourly.time.findIndex(t => new Date(t) > new Date(w.current.time));
    const hours = [];
    for (let i = startIdx; i < startIdx + 15 && i < w.hourly.time.length; i += 3) {
      const h = new Date(w.hourly.time[i]).getHours();
      hours.push(`<div>${db.settings.use24h ? pad(h) : ((h % 12 || 12) + (h < 12 ? 'a' : 'p'))}<b>${(WMO[w.hourly.weather_code[i]] || ['·'])[0]}</b>${Math.round(w.hourly.temperature_2m[i])}°</div>`);
    }
    $('#weatherCard').innerHTML = `
      <div class="sub">${esc(s.city)}</div>
      <div class="w-top"><div class="w-icon">${ic}</div><div><div class="w-temp">${Math.round(w.current.temperature_2m)}°</div>
      <div class="muted small">${label} · H ${Math.round(w.daily.temperature_2m_max[0])}° L ${Math.round(w.daily.temperature_2m_min[0])}°</div></div></div>
      <div class="w-hours">${hours.join('')}</div>`;
    void nowH;
  } catch { $('#weatherCard').innerHTML = `<div class="sub">${esc(s.city)}</div><div class="muted small">Weather unavailable (offline?)</div>`; }
}
setInterval(loadWeather, 20 * 60 * 1000);

/* ============================================================ music + lyrics */
let lyr = { key: null, lines: [], plain: null, state: 'none' };
let lastSysAt = Date.now();
function mediaPos() {
  const m = sys.media; if (!m) return 0;
  let p = m.position || 0;
  // most players only report position now and then; count forward while playing
  if (m.playing && m.updated) p += (Date.now() - m.updated) / 1000;
  else if (m.playing) p += (Date.now() - lastSysAt) / 1000;
  return Math.min(p, m.duration || p);
}
function mediaCmd(c) { api.media(c); if (sys.media && c === 'toggle') { sys.media.playing = !sys.media.playing; renderMusic(); renderHome(); renderPill(); } }
$('#mPrev').onclick = () => mediaCmd('prev');
$('#mNext').onclick = () => mediaCmd('next');
$('#mPlay').onclick = () => mediaCmd('toggle');
$('#mBar').addEventListener('click', e => {
  const m = sys.media; if (!m || !m.duration) return;
  const r = e.currentTarget.getBoundingClientRect();
  api.media('seek ' + (((e.clientX - r.left) / r.width) * m.duration).toFixed(1));
});
function renderMusic(force) {
  const m = sys.media;
  if (!m || !m.title) {
    $('#mTitle').textContent = 'Nothing playing';
    $('#mArtist').textContent = 'Play something in Spotify, a browser or any player';
    $('#mArt').style.backgroundImage = ''; $('#mArt').textContent = '♪';
    $('#mFill').style.width = '0'; $('#mPos').textContent = $('#mDur').textContent = '0:00';
    return;
  }
  $('#mTitle').textContent = m.title; $('#mArtist').textContent = [m.artist, m.album].filter(Boolean).join(' · ');
  $('#mArt').style.backgroundImage = m.art ? `url('${m.art}')` : ''; $('#mArt').textContent = m.art ? '' : '♪';
  $('#mPlayIcon').innerHTML = m.playing ? '<path d="M8 5v14M16 5v14" stroke-width="3.2"/>' : '<path d="M7 5v14l12-7z"/>';
  const pos = mediaPos();
  $('#mPos').textContent = fmtDur(pos); $('#mDur').textContent = fmtDur(m.duration);
  $('#mFill').style.width = m.duration ? (pos / m.duration * 100).toFixed(2) + '%' : '0';
  if (db.settings.lyrics !== false) { loadLyrics(m); syncLyrics(pos, force); }
  else $('#lyrics').innerHTML = '<div class="muted">Lyrics are turned off in Settings.</div>';
}
async function loadLyrics(m) {
  const key = m.title + '|' + m.artist;
  if (lyr.key === key) return;
  lyr = { key, lines: [], plain: null, state: 'loading', cur: -1 };
  $('#lyrics').className = 'lyrics'; $('#lyrics').innerHTML = '<div class="muted">Looking for lyrics…</div>';
  try {
    const artist = (m.artist || '').split(/,|&| feat\.? | ft\.? /i)[0].trim();
    const title = (m.title || '').replace(/\s*[\(\[](official|lyric|audio|video|music video|hd|4k)[^\)\]]*[\)\]]/ig, '').replace(/\s*-\s*topic$/i, '').trim();
    let data = null;
    const q = new URLSearchParams({ track_name: title, artist_name: artist });
    if (m.duration) q.set('duration', Math.round(m.duration));
    let res = await fetch('https://lrclib.net/api/get?' + q);
    if (res.ok) data = await res.json();
    if (!data || (!data.syncedLyrics && !data.plainLyrics)) {
      res = await fetch('https://lrclib.net/api/search?' + new URLSearchParams({ q: `${title} ${artist}`.trim() }));
      const list = res.ok ? await res.json() : [];
      data = list.find(x => x.syncedLyrics) || list[0] || null;
    }
    if (lyr.key !== key) return;
    if (data && data.syncedLyrics) {
      lyr.lines = data.syncedLyrics.split('\n').map(l => {
        const mm = /^\[(\d+):(\d+(?:\.\d+)?)\]\s*(.*)$/.exec(l.trim());
        return mm ? { t: +mm[1] * 60 + +mm[2], text: mm[3] || '♪' } : null;
      }).filter(Boolean);
      lyr.state = 'synced';
      $('#lyrics').innerHTML = lyr.lines.map((l, i) => `<p data-i="${i}">${esc(l.text)}</p>`).join('');
    } else if (data && data.plainLyrics) {
      lyr.state = 'plain'; $('#lyrics').className = 'lyrics plain';
      $('#lyrics').innerHTML = data.plainLyrics.split('\n').map(l => `<p>${esc(l) || '&nbsp;'}</p>`).join('');
    } else if (data && data.instrumental) {
      lyr.state = 'none'; $('#lyrics').innerHTML = '<div class="muted">♪ Instrumental</div>';
    } else { lyr.state = 'none'; $('#lyrics').innerHTML = '<div class="muted">No lyrics found for this song.</div>'; }
  } catch { if (lyr.key === key) { lyr.state = 'none'; $('#lyrics').innerHTML = '<div class="muted">Lyrics unavailable (offline?)</div>'; } }
}
function syncLyrics(pos, force) {
  if (lyr.state !== 'synced' || !lyr.lines.length) return;
  let i = -1; for (let k = 0; k < lyr.lines.length; k++) { if (lyr.lines[k].t <= pos + 0.3) i = k; else break; }
  if (i === lyr.cur && !force) return;
  lyr.cur = i;
  const box = $('#lyrics');
  $$('p', box).forEach((p, k) => { p.classList.toggle('cur', k === i); p.classList.toggle('past', k < i); });
  const el = box.querySelector(`p[data-i="${Math.max(0, i)}"]`);
  if (el && tab === 'music' && isOpen) box.scrollTop = el.offsetTop - box.clientHeight / 2 + el.offsetHeight / 2;
}

/* ============================================================ calendar + reminders */
let calMonth = new Date(); calMonth.setDate(1);
let selDay = new Date();
$('#calPrev').onclick = () => { calMonth.setMonth(calMonth.getMonth() - 1); renderCalendar(); };
$('#calNext').onclick = () => { calMonth.setMonth(calMonth.getMonth() + 1); renderCalendar(); };
function renderCalendar() {
  $('#calLabel').textContent = calMonth.toLocaleDateString(undefined, { month: 'long', year: 'numeric' });
  const first = new Date(calMonth); const start = new Date(first); start.setDate(1 - ((first.getDay() + 6) % 7)); // weeks start Monday
  const today = new Date().toDateString();
  const withRem = new Set(db.reminders.map(r => new Date(r.when).toDateString()));
  let html = ['Mo', 'Tu', 'We', 'Th', 'Fr', 'Sa', 'Su'].map(d => `<div class="dow">${d}</div>`).join('');
  for (let i = 0; i < 42; i++) {
    const d = new Date(start); d.setDate(start.getDate() + i);
    const cls = [d.getMonth() !== calMonth.getMonth() && 'other', d.toDateString() === today && 'today', d.toDateString() === selDay.toDateString() && 'sel', withRem.has(d.toDateString()) && 'has'].filter(Boolean).join(' ');
    html += `<button class="${cls}" data-d="${d.toISOString()}">${d.getDate()}</button>`;
  }
  $('#calGrid').innerHTML = html;
  renderDay();
}
$('#calGrid').addEventListener('click', e => { const b = e.target.closest('[data-d]'); if (!b) return; selDay = new Date(b.dataset.d); if (selDay.getMonth() !== calMonth.getMonth()) { calMonth = new Date(selDay); calMonth.setDate(1); } renderCalendar(); });
function renderDay() {
  const isToday = selDay.toDateString() === new Date().toDateString();
  $('#dayLabel').textContent = isToday ? 'Today' : selDay.toLocaleDateString(undefined, { weekday: 'long', month: 'long', day: 'numeric' });
  const items = db.reminders.filter(r => new Date(r.when).toDateString() === selDay.toDateString());
  $('#dayList').innerHTML = items.length ? items.map(r => `<div class="item ${r.done ? 'done' : ''}" data-id="${r.id}"><button class="tick" data-act="toggle"></button><span class="time">${esc(clockText(new Date(r.when)))}</span><span class="txt">${esc(r.text)}</span><button class="x" data-act="del">✕</button></div>`).join('')
    : '<div class="empty">No reminders on this day.</div>';
  if (!$('#remTime').value) { const n = new Date(Date.now() + 3600e3); $('#remTime').value = `${pad(n.getHours())}:00`; }
}
$('#dayList').addEventListener('click', e => {
  const b = e.target.closest('[data-act]'); if (!b) return; const id = b.closest('.item').dataset.id;
  b.dataset.act === 'toggle' ? api.reminderToggle(id) : api.reminderDelete(id);
});
$('#remForm').addEventListener('submit', e => {
  e.preventDefault();
  const [h, m] = $('#remTime').value.split(':').map(Number);
  const d = new Date(selDay); d.setHours(h, m, 0, 0);
  api.reminderAdd({ text: $('#remText').value.trim(), when: d.getTime() });
  $('#remText').value = '';
});

/* ============================================================ focus timer */
const timer = { total: 25 * 60, left: 25 * 60, running: false, mode: 'Focus', endAt: 0, sessions: 0 };
const CIRC = 2 * Math.PI * 52;
$('#ringFg').style.strokeDasharray = CIRC;
function renderTimer() {
  $('#tLeft').textContent = fmtDur(timer.left);
  $('#tMode').textContent = timer.mode + (timer.running ? '' : ' · paused');
  $('#ringFg').style.strokeDashoffset = CIRC * (1 - timer.left / timer.total);
  $('#tStart').textContent = timer.running ? 'Pause' : (timer.left < timer.total ? 'Resume' : 'Start');
  $('#tStats').textContent = timer.sessions ? `${timer.sessions} focus session${timer.sessions > 1 ? 's' : ''} done today` : '';
}
function setTimer(min, mode) { timer.running = false; timer.total = timer.left = Math.round(min * 60); timer.mode = mode; renderTimer(); renderPill(); sendShapeSoon(); }
$('#tPresets').addEventListener('click', e => { const b = e.target.closest('.chip'); if (!b) return; $$('.chip').forEach(c => c.classList.toggle('on', c === b)); setTimer(+b.dataset.min, b.dataset.mode); });
$('#tSet').onclick = () => { const v = +$('#tCustom').value; if (v > 0) { $$('.chip').forEach(c => c.classList.remove('on')); setTimer(v, 'Timer'); $('#tCustom').value = ''; } };
$('#tStart').onclick = () => {
  if (timer.running) { timer.running = false; } else { if (timer.left <= 0) timer.left = timer.total; timer.running = true; timer.endAt = Date.now() + timer.left * 1000; }
  renderTimer(); renderPill(); sendShapeSoon();
};
$('#tReset').onclick = () => setTimer(timer.total / 60, timer.mode);
function tickTimer() {
  if (!timer.running) return;
  timer.left = Math.max(0, Math.round((timer.endAt - Date.now()) / 1000));
  if (timer.left === 0) {
    timer.running = false;
    if (timer.mode === 'Focus') timer.sessions++;
    api.notify(timer.mode === 'Focus' ? 'Focus session done' : 'Time is up', timer.mode === 'Focus' ? 'Nice work. Take a short break.' : `${timer.mode} finished`, 'timer');
    timer.left = timer.total;
    sendShapeSoon();
  }
  renderTimer();
}
function sendShapeSoon() { if (!isOpen) setTimeout(sendShape, 450); }

/* ============================================================ clipboard history */
function renderClipboard() {
  const q = $('#clipSearch').value.toLowerCase();
  const items = db.clipboard.filter(c => !q || c.text.toLowerCase().includes(q));
  $('#clipList').innerHTML = items.length ? items.map(c => `<div class="clip" data-id="${c.id}"><div class="body">${esc(c.text.slice(0, 400))}</div><span class="when">${ago(c.time)}</span><button class="x muted" data-del="1">✕</button></div>`).join('')
    : '<div class="empty">Copy some text and it shows up here. Click an item to copy it again.</div>';
}
function ago(t) { const s = (Date.now() - t) / 1000; if (s < 60) return 'now'; if (s < 3600) return Math.floor(s / 60) + 'm'; if (s < 86400) return Math.floor(s / 3600) + 'h'; return Math.floor(s / 86400) + 'd'; }
$('#clipSearch').addEventListener('input', renderClipboard);
$('#clipClear').onclick = () => api.clipClear();
$('#clipList').addEventListener('click', e => {
  const row = e.target.closest('.clip'); if (!row) return;
  if (e.target.closest('[data-del]')) return api.clipDelete(row.dataset.id);
  api.clipCopy(row.dataset.id); row.classList.add('copied'); setTimeout(() => row.classList.remove('copied'), 600);
});

/* ============================================================ shelf + phone */
const iconCache = {};
async function renderShelf() {
  $('#shelfBadge').textContent = db.shelf.length; $('#shelfBadge').classList.toggle('show', db.shelf.length > 0);
  $('#dropHint').style.display = db.shelf.length ? 'none' : 'grid';
  $('#shelfList').innerHTML = db.shelf.map(f => `<div class="file" draggable="true" data-id="${f.id}" title="${esc(f.path)}"><img data-p="${esc(f.path)}" alt=""><div class="n">${esc(f.name)}</div><div class="s">${f.dir ? 'Folder' : fmtSize(f.size)}</div><button class="rm" data-rm="1">✕</button></div>`).join('');
  for (const img of $$('#shelfList img')) {
    const p = img.dataset.p;
    if (!(p in iconCache)) iconCache[p] = await api.fileIcon(p);
    if (iconCache[p]) img.src = iconCache[p]; else img.replaceWith(Object.assign(document.createElement('div'), { textContent: '📄', style: 'font-size:26px' }));
  }
}
function fmtSize(n) { if (n == null) return ''; const u = ['B', 'KB', 'MB', 'GB']; let i = 0; while (n >= 1024 && i < 3) { n /= 1024; i++; } return n.toFixed(i ? 1 : 0) + ' ' + u[i]; }
$('#shelfList').addEventListener('dragstart', e => { const f = e.target.closest('.file'); if (!f) return; e.preventDefault(); api.shelfDrag(f.dataset.id); });
$('#shelfList').addEventListener('click', e => { const f = e.target.closest('.file'); if (!f) return; if (e.target.closest('[data-rm]')) api.shelfRemove(f.dataset.id); else api.shelfReveal(f.dataset.id); });
$('#shelfList').addEventListener('dblclick', e => { const f = e.target.closest('.file'); if (f) api.shelfOpen(f.dataset.id); });
$('#shelfAdd').onclick = () => api.shelfPick();
$('#shelfClear').onclick = () => api.shelfClear();
const drop = $('#drop');
drop.addEventListener('dragover', e => { e.preventDefault(); drop.classList.add('over'); });
drop.addEventListener('dragleave', () => drop.classList.remove('over'));
drop.addEventListener('drop', () => drop.classList.remove('over'));
async function renderPhone() {
  const p = await api.phoneInfo();
  if (!p.enabled) { $('#phoneBox').innerHTML = 'Phone transfer is off. Turn it on in Settings.'; return; }
  $('#phoneBox').innerHTML = `<img src="${p.qr}" alt="QR code"><div>Scan with your phone's camera. Phone and PC must be on the <b>same Wi-Fi</b>.</div><div class="url">${esc(p.url)}</div><button class="btn ghost sm" id="openRecv">Open received files</button>`;
  $('#openRecv').onclick = () => api.openReceived();
}

/* ============================================================ quick settings */
let volDragging = false;
$('#volSlider').addEventListener('input', e => { volDragging = true; $('#volVal').textContent = e.target.value + '%'; api.media('vol ' + (e.target.value / 100)); });
$('#volSlider').addEventListener('change', () => setTimeout(() => volDragging = false, 1200));
$('#muteBtn').onclick = () => api.media('mute');
function renderVolume() {
  if (sys.volume == null) { $('#volVal').textContent = api.platform === 'win32' ? '…' : '--'; return; }
  if (!volDragging) { $('#volSlider').value = Math.round(sys.volume * 100); $('#volVal').textContent = sys.muted ? 'Muted' : Math.round(sys.volume * 100) + '%'; }
  $('#volIcon').innerHTML = sys.muted ? '<path d="M4 9h4l5-4v14l-5-4H4z"/><path d="m17 9 5 6M22 9l-5 6"/>' : '<path d="M4 9h4l5-4v14l-5-4H4z"/><path d="M16 9a4 4 0 0 1 0 6M18.5 6.5a8 8 0 0 1 0 11"/>';
}
$$('.tile').forEach(t => t.addEventListener('click', async () => {
  const r = await api.action(t.dataset.act);
  if (t.dataset.act === 'darkmode' && typeof r === 'string') api.notify('Asmo', `Windows is now in ${r} mode`, 'info');
}));

/* ============================================================ settings */
const ACCENTS = ['#ff7a59', '#4ade80', '#38bdf8', '#a78bfa', '#f472b6', '#facc15', '#f5f5f5'];
function applyAccent() { document.documentElement.style.setProperty('--accent', db.settings.accent || ACCENTS[0]); }
async function renderSettings() {
  const s = db.settings;
  $('#setCity').value = s.city || '';
  $('#set24').checked = !!s.use24h; $('#setLyrics').checked = s.lyrics !== false; $('#setFs').checked = s.hideInFullscreen !== false; $('#setPhone').checked = s.phoneTransfer !== false;
  $('#setLogin').checked = await api.getLogin();
  $('#setDock').checked = s.dock !== false; $('#setHideTb').checked = s.hideTaskbar !== false; $('#setMag').checked = s.dockMagnify !== false;
  $('#setHideTb').disabled = $('#setMag').disabled = !$('#setDock').checked;
  $$('#setSize .chip').forEach(c => c.classList.toggle('on', +c.dataset.s === (s.dockSize || 48)));
  $('#swatches').innerHTML = ACCENTS.map(c => `<button type="button" data-c="${c}" style="background:${c}" class="${c === s.accent ? 'on' : ''}"></button>`).join('');
}
$('#swatches').addEventListener('click', e => { const b = e.target.closest('[data-c]'); if (b) api.saveSettings({ accent: b.dataset.c }).then(renderSettings); });
$('#set24').onchange = e => api.saveSettings({ use24h: e.target.checked });
$('#setLyrics').onchange = e => api.saveSettings({ lyrics: e.target.checked });
$('#setFs').onchange = e => api.saveSettings({ hideInFullscreen: e.target.checked });
$('#setPhone').onchange = e => api.saveSettings({ phoneTransfer: e.target.checked });
$('#setLogin').onchange = e => api.setLogin(e.target.checked);
$('#setDock').onchange = e => api.saveSettings({ dock: e.target.checked }).then(renderSettings);
$('#setHideTb').onchange = e => api.saveSettings({ hideTaskbar: e.target.checked });
$('#setMag').onchange = e => api.saveSettings({ dockMagnify: e.target.checked });
$('#setSize').addEventListener('click', e => { const c = e.target.closest('[data-s]'); if (c) api.saveSettings({ dockSize: +c.dataset.s }).then(renderSettings); });
api.onLogin(v => { $('#setLogin').checked = v; });
async function findCity() {
  const name = $('#setCity').value.trim(); if (!name) return;
  $('#cityMsg').textContent = 'Searching…';
  try {
    const r = await (await fetch('https://geocoding-api.open-meteo.com/v1/search?count=1&name=' + encodeURIComponent(name))).json();
    const c = r.results && r.results[0];
    if (!c) { $('#cityMsg').textContent = 'City not found.'; return; }
    await api.saveSettings({ city: c.name + (c.country ? ', ' + c.country : ''), lat: c.latitude, lon: c.longitude });
    $('#cityMsg').textContent = 'Saved: ' + c.name + (c.country ? ', ' + c.country : '');
    $('#setCity').value = db.settings.city; loadWeather();
  } catch { $('#cityMsg').textContent = 'Could not reach the weather service.'; }
}
$('#setCityBtn').onclick = findCity;
$('#setForm').addEventListener('submit', e => { e.preventDefault(); findCity(); });

/* ============================================================ data flow */
function renderAll() { applyAccent(); renderHome(); renderClipboard(); renderShelf(); if (tab === 'calendar') renderCalendar(); if (!isOpen) renderPill(); }
api.onDb(d => { const prevAccent = db.settings.accent; db = d; renderAll(); if (d.settings.accent !== prevAccent) applyAccent(); });
api.onSystem(s => {
  const prevKey = sys.media && sys.media.key; const wasPlaying = sys.media && sys.media.playing;
  sys = s; lastSysAt = Date.now();
  renderVolume();
  const changed = (s.media && s.media.key) !== prevKey || (s.media && s.media.playing) !== wasPlaying;
  if (changed) { renderHome(); if (!isOpen) { renderPill(); sendShapeSoon(); } }
});

setInterval(() => {
  tickTimer();
  if (!isOpen) renderPill(); else { renderHome(); }
  if (isOpen && tab === 'music') renderMusic();
}, 1000);
// smoother lyric + progress updates while the music tab is open
setInterval(() => { if (isOpen && tab === 'music' && sys.media && sys.media.playing) { const p = mediaPos(); syncLyrics(p); if (sys.media.duration) $('#mFill').style.width = (p / sys.media.duration * 100).toFixed(2) + '%'; } }, 250);

(async function init() {
  db = await api.getDb();
  sys = await api.getSystem();
  renderAll(); renderTimer(); renderVolume();
  loadWeather();
  setTimeout(sendShape, 50);
})();
