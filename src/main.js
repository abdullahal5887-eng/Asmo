// Asmo - a dynamic notch for Windows. Main process.
const { app, BrowserWindow, ipcMain, screen, Tray, Menu, nativeImage, clipboard, shell, Notification, dialog } = require('electron');
const path = require('path');
const fs = require('fs');
const os = require('os');
const http = require('http');
const crypto = require('crypto');
const { spawn, execFile } = require('child_process');

const IS_WIN = process.platform === 'win32';
const WIN_W = 760;   // the window is wide enough for the open panel; only the island itself is clickable
const WIN_H = 470;

if (!app.requestSingleInstanceLock()) { app.quit(); process.exit(0); }
app.setAppUserModelId('app.asmo.notch');

let win = null;
let tray = null;
let helper = null;
let lastState = { fullscreen: false, volume: null, muted: null, media: null };
let hiddenByUser = false;
let hiddenByFullscreen = false;

// ---------------------------------------------------------------- storage
const dataFile = () => path.join(app.getPath('userData'), 'asmo-data.json');
const defaults = {
  settings: { city: '', lat: null, lon: null, use24h: false, phoneTransfer: true, hideInFullscreen: true, lyrics: true, accent: '#ff7a59' },
  reminders: [],     // {id, text, when (ms), done, notified}
  clipboard: [],     // {id, text, time}
  shelf: []          // {id, path, name, size, time}
};
let db = JSON.parse(JSON.stringify(defaults));
function loadDb() {
  try {
    const raw = JSON.parse(fs.readFileSync(dataFile(), 'utf8'));
    db = { ...db, ...raw, settings: { ...defaults.settings, ...(raw.settings || {}) } };
  } catch { /* first run */ }
  db.shelf = (db.shelf || []).filter(f => fs.existsSync(f.path));
}
let saveTimer = null;
function saveDb() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    try { fs.mkdirSync(path.dirname(dataFile()), { recursive: true }); fs.writeFileSync(dataFile(), JSON.stringify(db, null, 2)); } catch (e) { console.error(e); }
  }, 200);
}
const uid = () => crypto.randomBytes(6).toString('hex');
function send(channel, payload) { if (win && !win.isDestroyed()) win.webContents.send(channel, payload); }
function pushDb() { send('db', db); }

// ---------------------------------------------------------------- window
function placeWindow() {
  const d = screen.getPrimaryDisplay();
  const x = Math.round(d.bounds.x + (d.bounds.width - WIN_W) / 2);
  win.setBounds({ x, y: d.bounds.y, width: WIN_W, height: WIN_H });
}

function createWindow() {
  win = new BrowserWindow({
    width: WIN_W, height: WIN_H, frame: false, transparent: true, resizable: false, movable: false,
    minimizable: false, maximizable: false, fullscreenable: false, skipTaskbar: true, hasShadow: false,
    alwaysOnTop: true, show: false, backgroundColor: '#00000000', title: 'Asmo',
    icon: path.join(__dirname, '..', 'assets', 'icon.png'),
    webPreferences: { preload: path.join(__dirname, 'preload.js'), contextIsolation: true, nodeIntegration: false, backgroundThrottling: false }
  });
  win.setAlwaysOnTop(true, 'screen-saver');
  win.setVisibleOnAllWorkspaces(true);
  placeWindow();
  win.loadFile(path.join(__dirname, 'renderer', 'index.html'));
  win.once('ready-to-show', () => { win.showInactive(); setShape({ x: (WIN_W - 200) / 2, y: 0, width: 200, height: 40 }); });
  screen.on('display-metrics-changed', placeWindow);
  screen.on('display-added', placeWindow);
  screen.on('display-removed', placeWindow);
}

// Only the island's own rectangle receives the mouse; the rest of the window lets clicks through.
let mouseFallback = false;
function setShape(r) {
  if (!win || win.isDestroyed()) return;
  const rect = { x: Math.max(0, Math.floor(r.x)), y: 0, width: Math.ceil(r.width), height: Math.ceil(r.height) };
  if (!mouseFallback) {
    try { win.setShape([rect]); return; } catch { mouseFallback = true; }
  }
}
ipcMain.on('shape', (_e, r) => setShape(r));
ipcMain.on('mouse-ignore', (_e, ignore) => { if (win) win.setIgnoreMouseEvents(!!ignore, { forward: true }); });
ipcMain.on('focus-me', () => { if (win) win.focus(); });
ipcMain.on('blur-me', () => { if (win) win.blur(); });

function updateVisibility() {
  if (!win) return;
  const shouldHide = hiddenByUser || hiddenByFullscreen;
  if (shouldHide && win.isVisible()) win.hide();
  if (!shouldHide && !win.isVisible()) { win.showInactive(); win.setAlwaysOnTop(true, 'screen-saver'); }
  buildTrayMenu();
}

// ---------------------------------------------------------------- tray
function trayIcon() {
  const img = nativeImage.createFromPath(path.join(__dirname, '..', 'assets', 'icon.png'));
  return img.isEmpty() ? img : img.resize({ width: 16, height: 16 });
}
function buildTrayMenu() {
  if (!tray) return;
  const login = IS_WIN ? app.getLoginItemSettings().openAtLogin : false;
  tray.setContextMenu(Menu.buildFromTemplate([
    { label: hiddenByUser ? 'Show Asmo' : 'Hide Asmo', click: () => { hiddenByUser = !hiddenByUser; updateVisibility(); } },
    { label: 'Settings…', click: () => { hiddenByUser = false; updateVisibility(); send('open-tab', 'settings'); } },
    { type: 'separator' },
    { label: 'Start with Windows', type: 'checkbox', checked: login, enabled: IS_WIN, click: (i) => setLogin(i.checked) },
    { label: 'Open received files folder', click: () => { fs.mkdirSync(receiveDir(), { recursive: true }); shell.openPath(receiveDir()); } },
    { type: 'separator' },
    { label: 'Quit Asmo', click: () => { app.isQuitting = true; app.quit(); } }
  ]));
}
function setLogin(on) {
  if (!IS_WIN) return;
  app.setLoginItemSettings({ openAtLogin: on, path: process.execPath, args: [] });
  buildTrayMenu();
  send('login', on);
}
function createTray() {
  tray = new Tray(trayIcon());
  tray.setToolTip('Asmo');
  tray.on('click', () => { hiddenByUser = !hiddenByUser; updateVisibility(); });
  buildTrayMenu();
}

// ---------------------------------------------------------------- Windows helper (media, volume, full screen)
function helperPath() {
  const packed = path.join(process.resourcesPath || '', 'helper.ps1');
  return fs.existsSync(packed) ? packed : path.join(__dirname, 'helper.ps1');
}
function startHelper() {
  if (!IS_WIN) return;
  try {
    helper = spawn('powershell.exe', ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', helperPath(), String(process.pid)], { windowsHide: true });
  } catch (e) { console.error('helper failed', e); return; }
  let buf = '';
  helper.stdout.setEncoding('utf8');
  helper.stdout.on('data', chunk => {
    buf += chunk;
    let i;
    while ((i = buf.indexOf('\n')) >= 0) {
      const line = buf.slice(0, i).trim(); buf = buf.slice(i + 1);
      if (!line.startsWith('{')) continue;
      try { handleHelperState(JSON.parse(line)); } catch { /* partial line */ }
    }
  });
  helper.on('exit', () => { helper = null; if (!app.isQuitting) setTimeout(startHelper, 3000); });
}
let lastArt = null;
function handleHelperState(s) {
  if (s.media) {
    if (s.media.artChanged) lastArt = s.media.art ? 'data:image/png;base64,' + s.media.art : null;
    delete s.media.art; s.media.art = lastArt;
  }
  lastState = s;
  send('system', s);
  const fsHide = db.settings.hideInFullscreen && !!s.fullscreen;
  if (fsHide !== hiddenByFullscreen) { hiddenByFullscreen = fsHide; updateVisibility(); }
}
function helperCmd(cmd) { if (helper && helper.stdin.writable) helper.stdin.write(cmd + '\n'); }
ipcMain.on('media', (_e, cmd) => helperCmd(cmd));

// ---------------------------------------------------------------- quick actions
const SETTINGS_URIS = {
  wifi: 'ms-settings:network-wifi', bluetooth: 'ms-settings:bluetooth', display: 'ms-settings:display',
  sound: 'ms-settings:sound', nightlight: 'ms-settings:nightlight', battery: 'ms-settings:batterysaver',
  notifications: 'ms-settings:notifications', settings: 'ms-settings:', focus: 'ms-settings:quiethours'
};
ipcMain.handle('action', async (_e, name) => {
  if (SETTINGS_URIS[name]) { if (IS_WIN) shell.openExternal(SETTINGS_URIS[name]); return true; }
  if (!IS_WIN) return false;
  switch (name) {
    case 'screenshot': shell.openExternal('ms-screenclip:'); return true;
    case 'lock': execFile('rundll32.exe', ['user32.dll,LockWorkStation']); return true;
    case 'taskmgr': spawn('taskmgr.exe', [], { detached: true, stdio: 'ignore' }).unref(); return true;
    case 'calc': spawn('calc.exe', [], { detached: true, stdio: 'ignore' }).unref(); return true;
    case 'explorer': spawn('explorer.exe', [], { detached: true, stdio: 'ignore' }).unref(); return true;
    case 'darkmode': return toggleDarkMode();
  }
  return false;
});
function regRead(name) {
  return new Promise(res => execFile('reg', ['query', 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize', '/v', name], (err, out) => {
    if (err) return res(null);
    const m = /0x([0-9a-f]+)/i.exec(out); res(m ? parseInt(m[1], 16) : null);
  }));
}
function regWrite(name, val) {
  return new Promise(res => execFile('reg', ['add', 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize', '/v', name, '/t', 'REG_DWORD', '/d', String(val), '/f'], () => res()));
}
async function toggleDarkMode() {
  const light = await regRead('AppsUseLightTheme');
  const next = light === 0 ? 1 : 0;
  await regWrite('AppsUseLightTheme', next);
  await regWrite('SystemUsesLightTheme', next);
  return next === 0 ? 'dark' : 'light';
}
ipcMain.handle('open-url', (_e, url) => { if (/^https?:\/\//.test(url)) shell.openExternal(url); });

// ---------------------------------------------------------------- data IPC
ipcMain.handle('get-db', () => db);
ipcMain.handle('get-system', () => lastState);
ipcMain.handle('get-login', () => IS_WIN ? app.getLoginItemSettings().openAtLogin : false);
ipcMain.handle('set-login', (_e, on) => { setLogin(on); return on; });
ipcMain.handle('save-settings', (_e, s) => {
  db.settings = { ...db.settings, ...s }; saveDb(); pushDb();
  if ('phoneTransfer' in s) { s.phoneTransfer ? startPhoneServer() : stopPhoneServer(); }
  return db.settings;
});

// reminders
ipcMain.handle('reminder-add', (_e, r) => { db.reminders.push({ id: uid(), text: String(r.text).slice(0, 200), when: Number(r.when), done: false, notified: false }); db.reminders.sort((a, b) => a.when - b.when); saveDb(); pushDb(); });
ipcMain.handle('reminder-toggle', (_e, id) => { const r = db.reminders.find(x => x.id === id); if (r) { r.done = !r.done; saveDb(); pushDb(); } });
ipcMain.handle('reminder-delete', (_e, id) => { db.reminders = db.reminders.filter(x => x.id !== id); saveDb(); pushDb(); });
function checkReminders() {
  const now = Date.now();
  for (const r of db.reminders) {
    if (!r.done && !r.notified && r.when <= now) {
      r.notified = true; saveDb();
      notify('Reminder', r.text);
      send('alert', { kind: 'reminder', text: r.text });
    }
  }
}
function notify(title, body) {
  if (Notification.isSupported()) new Notification({ title, body, icon: path.join(__dirname, '..', 'assets', 'icon.png'), silent: false }).show();
}
ipcMain.on('notify', (_e, n) => { notify(n.title, n.body); send('alert', { kind: n.kind || 'info', text: n.body }); });

// clipboard history
let lastClip = '';
function pollClipboard() {
  let t = '';
  try { t = clipboard.readText(); } catch { return; }
  if (!t || t === lastClip || t.length > 20000) { lastClip = t || lastClip; return; }
  lastClip = t;
  db.clipboard = [{ id: uid(), text: t, time: Date.now() }, ...db.clipboard.filter(c => c.text !== t)].slice(0, 40);
  saveDb(); pushDb();
}
ipcMain.handle('clip-copy', (_e, id) => { const c = db.clipboard.find(x => x.id === id); if (c) { lastClip = c.text; clipboard.writeText(c.text); } });
ipcMain.handle('clip-delete', (_e, id) => { db.clipboard = db.clipboard.filter(x => x.id !== id); saveDb(); pushDb(); });
ipcMain.handle('clip-clear', () => { db.clipboard = []; saveDb(); pushDb(); });

// file shelf
function addShelf(p) {
  try {
    const st = fs.statSync(p);
    if (db.shelf.some(f => f.path === p)) return;
    db.shelf.unshift({ id: uid(), path: p, name: path.basename(p), size: st.isDirectory() ? null : st.size, dir: st.isDirectory(), time: Date.now() });
    db.shelf = db.shelf.slice(0, 60);
  } catch { /* gone */ }
}
ipcMain.handle('shelf-add', (_e, paths) => { (paths || []).forEach(addShelf); saveDb(); pushDb(); });
ipcMain.handle('shelf-pick', async () => {
  const r = await dialog.showOpenDialog(win, { properties: ['openFile', 'multiSelections'] });
  if (!r.canceled) { r.filePaths.forEach(addShelf); saveDb(); pushDb(); }
});
ipcMain.handle('shelf-open', (_e, id) => { const f = db.shelf.find(x => x.id === id); if (f) shell.openPath(f.path); });
ipcMain.handle('shelf-reveal', (_e, id) => { const f = db.shelf.find(x => x.id === id); if (f) shell.showItemInFolder(f.path); });
ipcMain.handle('shelf-remove', (_e, id) => { db.shelf = db.shelf.filter(x => x.id !== id); saveDb(); pushDb(); });
ipcMain.handle('shelf-clear', () => { db.shelf = []; saveDb(); pushDb(); });
ipcMain.on('shelf-drag', async (e, id) => {
  const f = db.shelf.find(x => x.id === id); if (!f) return;
  let icon = await app.getFileIcon(f.path, { size: 'normal' }).catch(() => null);
  if (!icon || icon.isEmpty()) icon = nativeImage.createFromPath(path.join(__dirname, '..', 'assets', 'icon.png')).resize({ width: 32, height: 32 });
  e.sender.startDrag({ file: f.path, icon });
});
ipcMain.handle('file-icon', async (_e, p) => {
  try { const i = await app.getFileIcon(p, { size: 'normal' }); return i.toDataURL(); } catch { return null; }
});

// ---------------------------------------------------------------- phone transfer over Wi-Fi
const PORT = 47821;
const token = crypto.randomBytes(8).toString('hex');
let server = null;
const receiveDir = () => path.join(app.getPath('downloads'), 'Asmo');
function lanIp() {
  const nets = os.networkInterfaces(); const found = [];
  for (const [name, list] of Object.entries(nets)) for (const n of list || []) {
    if (n.family === 'IPv4' && !n.internal && !/vEthernet|VirtualBox|VMware|WSL|Hyper-V|docker/i.test(name)) found.push(n.address);
  }
  return found.find(a => a.startsWith('192.168.')) || found.find(a => a.startsWith('10.')) || found[0] || '127.0.0.1';
}
function phoneUrl() { return `http://${lanIp()}:${PORT}/?t=${token}`; }
ipcMain.handle('phone-info', async () => {
  if (!db.settings.phoneTransfer) return { enabled: false };
  const QR = require('qrcode');
  const url = phoneUrl();
  const qr = await QR.toDataURL(url, { margin: 1, width: 220, color: { dark: '#111111', light: '#ffffff' } });
  return { enabled: true, url, qr, folder: receiveDir() };
});
ipcMain.handle('open-received', () => { fs.mkdirSync(receiveDir(), { recursive: true }); shell.openPath(receiveDir()); });

const esc = s => String(s).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
function phonePage() {
  const files = db.shelf.filter(f => !f.dir).map(f => `<a class="f" href="/dl/${f.id}?t=${token}">${esc(f.name)}<span>${fmtSize(f.size)}</span></a>`).join('') || '<p class="m">Drop files on Asmo\'s Shelf on your PC and they appear here.</p>';
  const clip = db.clipboard[0] ? esc(db.clipboard[0].text.slice(0, 2000)) : '';
  return `<!doctype html><html><head><meta name="viewport" content="width=device-width,initial-scale=1"><title>Asmo</title>
<style>body{font-family:system-ui,sans-serif;background:#0c0c0e;color:#eee;margin:0;padding:20px;max-width:560px;margin:auto}
h1{font-size:20px;margin:0 0 4px}h2{font-size:14px;color:#ff7a59;text-transform:uppercase;letter-spacing:.08em;margin:26px 0 10px}
.m{color:#999;font-size:14px}.card{background:#18181b;border-radius:16px;padding:16px}
input[type=file]{width:100%;padding:16px;border:2px dashed #444;border-radius:12px;box-sizing:border-box;color:#ccc}
button{background:#ff7a59;color:#111;border:0;border-radius:12px;padding:12px 18px;font-weight:700;font-size:15px;margin-top:10px;width:100%}
.f{display:flex;justify-content:space-between;gap:10px;padding:14px;background:#18181b;border-radius:12px;margin-bottom:8px;color:#eee;text-decoration:none;word-break:break-all}
.f span{color:#999;white-space:nowrap}textarea{width:100%;box-sizing:border-box;min-height:80px;background:#111;color:#eee;border:1px solid #333;border-radius:12px;padding:10px;font:inherit}
pre{white-space:pre-wrap;word-break:break-word;background:#111;border-radius:12px;padding:10px;font:13px ui-monospace,monospace;color:#ccc;max-height:180px;overflow:auto}</style></head>
<body><h1>Asmo</h1><p class="m">Connected to your PC over Wi-Fi.</p>
<h2>Send to PC</h2><form class="card" method="post" action="/up?t=${token}" enctype="multipart/form-data"><input type="file" name="f" multiple><button>Send files</button></form>
<form class="card" style="margin-top:10px" method="post" action="/text?t=${token}" enctype="multipart/form-data"><textarea name="text" placeholder="Text or a link to put on the PC clipboard"></textarea><button>Send text</button></form>
<h2>Get from PC</h2>${files}
<h2>PC clipboard</h2>${clip ? `<pre>${clip}</pre>` : '<p class="m">Empty.</p>'}
</body></html>`;
}
function fmtSize(n) { if (n == null) return ''; const u = ['B', 'KB', 'MB', 'GB']; let i = 0; while (n >= 1024 && i < 3) { n /= 1024; i++; } return n.toFixed(i ? 1 : 0) + ' ' + u[i]; }
function safeName(n) { return path.basename(String(n || 'file')).replace(/[<>:"/\\|?*\x00-\x1f]/g, '_').slice(0, 180) || 'file'; }
function uniquePath(dir, name) {
  let p = path.join(dir, name); const ext = path.extname(name); const base = name.slice(0, name.length - ext.length); let i = 1;
  while (fs.existsSync(p)) p = path.join(dir, `${base} (${i++})${ext}`);
  return p;
}
function startPhoneServer() {
  if (server || !db.settings.phoneTransfer) return;
  const Busboy = require('busboy');
  server = http.createServer((req, res) => {
    const u = new URL(req.url, 'http://x');
    if (u.searchParams.get('t') !== token) { res.writeHead(403, { 'content-type': 'text/plain' }); return res.end('Scan the QR code in Asmo to connect.'); }
    if (req.method === 'GET' && u.pathname === '/') { res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' }); return res.end(phonePage()); }
    if (req.method === 'GET' && u.pathname.startsWith('/dl/')) {
      const f = db.shelf.find(x => x.id === u.pathname.slice(4));
      if (!f || f.dir || !fs.existsSync(f.path)) { res.writeHead(404); return res.end('Not found'); }
      res.writeHead(200, { 'content-type': 'application/octet-stream', 'content-disposition': `attachment; filename*=UTF-8''${encodeURIComponent(f.name)}`, 'content-length': fs.statSync(f.path).size });
      return fs.createReadStream(f.path).pipe(res);
    }
    if (req.method === 'POST' && (u.pathname === '/up' || u.pathname === '/text')) {
      fs.mkdirSync(receiveDir(), { recursive: true });
      const bb = Busboy({ headers: req.headers, limits: { fileSize: 4 * 1024 * 1024 * 1024, files: 50 } });
      const saved = [];
      bb.on('file', (_name, stream, info) => {
        if (!info.filename) { stream.resume(); return; }
        const dest = uniquePath(receiveDir(), safeName(info.filename));
        saved.push(dest); stream.pipe(fs.createWriteStream(dest));
      });
      bb.on('field', (name, val) => { if (name === 'text' && val.trim()) { clipboard.writeText(val); notify('Text from phone', 'Copied to your clipboard'); send('alert', { kind: 'phone', text: 'Text from phone copied' }); } });
      bb.on('close', () => {
        if (saved.length) {
          setTimeout(() => { saved.forEach(addShelf); saveDb(); pushDb(); }, 300);
          notify('Files from phone', `${saved.length} file(s) saved to Downloads\\Asmo`);
          send('alert', { kind: 'phone', text: `${saved.length} file(s) from phone` });
        }
        res.writeHead(303, { location: `/?t=${token}` }); res.end();
      });
      return req.pipe(bb);
    }
    res.writeHead(404); res.end();
  });
  server.on('error', e => { console.error('phone server', e.message); server = null; });
  server.listen(PORT, '0.0.0.0');
}
function stopPhoneServer() { if (server) { server.close(); server = null; } }

// ---------------------------------------------------------------- app lifecycle
app.on('second-instance', () => { hiddenByUser = false; updateVisibility(); });
app.whenReady().then(() => {
  loadDb();
  createWindow();
  createTray();
  startHelper();
  startPhoneServer();
  setInterval(checkReminders, 5000);
  setInterval(pollClipboard, 1000);
});
app.on('window-all-closed', (e) => { if (!app.isQuitting) e.preventDefault(); });
app.on('before-quit', () => { app.isQuitting = true; if (helper) try { helper.kill(); } catch { } stopPhoneServer(); });
