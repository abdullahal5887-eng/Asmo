const { contextBridge, ipcRenderer, webUtils } = require('electron');

contextBridge.exposeInMainWorld('asmo', {
  platform: process.platform,
  getDb: () => ipcRenderer.invoke('get-db'),
  getSystem: () => ipcRenderer.invoke('get-system'),
  onDb: (fn) => ipcRenderer.on('db', (_e, d) => fn(d)),
  onSystem: (fn) => ipcRenderer.on('system', (_e, s) => fn(s)),
  onAlert: (fn) => ipcRenderer.on('alert', (_e, a) => fn(a)),
  onOpenTab: (fn) => ipcRenderer.on('open-tab', (_e, t) => fn(t)),
  onLogin: (fn) => ipcRenderer.on('login', (_e, v) => fn(v)),

  shape: (r) => ipcRenderer.send('shape', r),
  focus: () => ipcRenderer.send('focus-me'),
  blur: () => ipcRenderer.send('blur-me'),
  media: (cmd) => ipcRenderer.send('media', cmd),
  action: (name) => ipcRenderer.invoke('action', name),
  openUrl: (u) => ipcRenderer.invoke('open-url', u),
  notify: (title, body, kind) => ipcRenderer.send('notify', { title, body, kind }),

  saveSettings: (s) => ipcRenderer.invoke('save-settings', s),
  getLogin: () => ipcRenderer.invoke('get-login'),
  setLogin: (on) => ipcRenderer.invoke('set-login', on),

  reminderAdd: (r) => ipcRenderer.invoke('reminder-add', r),
  reminderToggle: (id) => ipcRenderer.invoke('reminder-toggle', id),
  reminderDelete: (id) => ipcRenderer.invoke('reminder-delete', id),

  clipCopy: (id) => ipcRenderer.invoke('clip-copy', id),
  clipDelete: (id) => ipcRenderer.invoke('clip-delete', id),
  clipClear: () => ipcRenderer.invoke('clip-clear'),

  shelfAddFiles: (files) => ipcRenderer.invoke('shelf-add', Array.from(files).map(f => webUtils.getPathForFile(f)).filter(Boolean)),
  shelfPick: () => ipcRenderer.invoke('shelf-pick'),
  shelfOpen: (id) => ipcRenderer.invoke('shelf-open', id),
  shelfReveal: (id) => ipcRenderer.invoke('shelf-reveal', id),
  shelfRemove: (id) => ipcRenderer.invoke('shelf-remove', id),
  shelfClear: () => ipcRenderer.invoke('shelf-clear'),
  shelfDrag: (id) => ipcRenderer.send('shelf-drag', id),
  fileIcon: (p) => ipcRenderer.invoke('file-icon', p),

  // dock
  onWindows: (fn) => ipcRenderer.on('windows', (_e, w) => fn(w)),
  dockState: () => ipcRenderer.invoke('dock-state'),
  dockShape: (rects) => ipcRenderer.send('dock-shape', rects),
  dockCmd: (cmd) => ipcRenderer.send('dock-cmd', cmd),
  dockTargets: () => ipcRenderer.invoke('dock-targets'),
  dockLaunch: (id) => ipcRenderer.invoke('dock-launch', id),
  dockLaunchExe: (exe) => ipcRenderer.invoke('dock-launch-exe', exe),
  dockOpenPath: (p) => ipcRenderer.invoke('dock-open-path', p),
  dockBin: () => ipcRenderer.invoke('dock-bin'),
  dockPinFiles: (files, at) => ipcRenderer.invoke('dock-pin-paths', Array.from(files).map(f => webUtils.getPathForFile(f)).filter(Boolean), at),
  dockMove: (id, to) => ipcRenderer.invoke('dock-move', id, to),
  dockIcon: (p) => ipcRenderer.invoke('dock-icon', p),
  dockThumbs: (hwnds) => ipcRenderer.invoke('dock-thumbs', hwnds),
  dockFolder: (dir) => ipcRenderer.invoke('dock-folder', dir),
  dockMenu: (info) => ipcRenderer.send('dock-menu', info),

  phoneInfo: () => ipcRenderer.invoke('phone-info'),
  openReceived: () => ipcRenderer.invoke('open-received')
});
