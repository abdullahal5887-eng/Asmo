# Asmo helper: reports now-playing media, system volume and full-screen state as JSON lines on stdout,
# and takes commands (one per line) on stdin.
$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;

[ComImport, Guid("5CDF2C82-841E-4546-9722-0CF74078229A"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioEndpointVolume {
  int f(); int g(); int h(); int i();
  int SetMasterVolumeLevelScalar(float fLevel, Guid pguidEventContext);
  int j();
  int GetMasterVolumeLevelScalar(out float pfLevel);
  int k(); int l(); int m(); int n();
  int SetMute([MarshalAs(UnmanagedType.Bool)] bool bMute, Guid pguidEventContext);
  int GetMute(out bool pbMute);
}
[ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IMMDevice { int Activate(ref Guid id, int clsCtx, IntPtr activationParams, out IAudioEndpointVolume aev); }
[ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IMMDeviceEnumerator { int f(); int GetDefaultAudioEndpoint(int dataFlow, int role, out IMMDevice endpoint); }
[ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class MMDeviceEnumeratorComObject { }

public static class AsmoAudio {
  static IAudioEndpointVolume Vol() {
    var en = (IMMDeviceEnumerator)(new MMDeviceEnumeratorComObject());
    IMMDevice dev;
    Marshal.ThrowExceptionForHR(en.GetDefaultAudioEndpoint(0, 1, out dev));
    IAudioEndpointVolume epv;
    var id = typeof(IAudioEndpointVolume).GUID;
    Marshal.ThrowExceptionForHR(dev.Activate(ref id, 23, IntPtr.Zero, out epv));
    return epv;
  }
  public static float GetVolume() { float v; Marshal.ThrowExceptionForHR(Vol().GetMasterVolumeLevelScalar(out v)); return v; }
  public static void SetVolume(float v) { Marshal.ThrowExceptionForHR(Vol().SetMasterVolumeLevelScalar(Math.Max(0f, Math.Min(1f, v)), Guid.Empty)); }
  public static bool GetMute() { bool m; Marshal.ThrowExceptionForHR(Vol().GetMute(out m)); return m; }
  public static void SetMute(bool m) { Marshal.ThrowExceptionForHR(Vol().SetMute(m, Guid.Empty)); }
}

public static class AsmoWin {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)] public struct MONITORINFO { public int cbSize; public RECT rcMonitor; public RECT rcWork; public uint dwFlags; }
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr h, uint flags);
  [DllImport("user32.dll")] static extern bool GetMonitorInfo(IntPtr m, ref MONITORINFO mi);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);

  public static bool ForegroundIsFullscreen(int ownPid) {
    IntPtr h = GetForegroundWindow();
    if (h == IntPtr.Zero) return false;
    uint pid; GetWindowThreadProcessId(h, out pid);
    if (pid == (uint)ownPid) return false;
    var sb = new System.Text.StringBuilder(256);
    GetClassName(h, sb, 256);
    string c = sb.ToString();
    if (c == "Progman" || c == "WorkerW" || c == "Shell_TrayWnd") return false;
    RECT r; if (!GetWindowRect(h, out r)) return false;
    var mi = new MONITORINFO(); mi.cbSize = Marshal.SizeOf(typeof(MONITORINFO));
    if (!GetMonitorInfo(MonitorFromWindow(h, 2), ref mi)) return false;
    return r.Left <= mi.rcMonitor.Left && r.Top <= mi.rcMonitor.Top && r.Right >= mi.rcMonitor.Right && r.Bottom >= mi.rcMonitor.Bottom;
  }
}

// ---- dock: open windows, switching, Windows taskbar auto-hide ----
public static class AsmoDock {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)] public struct APPBARDATA { public int cbSize; public IntPtr hWnd; public uint uCallbackMessage; public uint uEdge; public RECT rc; public IntPtr lParam; }
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint cmd);
  [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr h, int idx);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
  [DllImport("user32.dll")] static extern int GetWindowTextLength(IntPtr h);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int attr, out int val, int size);
  [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, uint pid);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern bool QueryFullProcessImageName(IntPtr h, int flags, System.Text.StringBuilder s, ref int size);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int cmd);
  [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string cls, string name);
  [DllImport("shell32.dll")] static extern IntPtr SHAppBarMessage(uint msg, ref APPBARDATA d);

  static System.Collections.Generic.Dictionary<uint, string> exeCache = new System.Collections.Generic.Dictionary<uint, string>();
  static string ExeOf(uint pid) {
    string p;
    if (exeCache.TryGetValue(pid, out p)) return p;
    p = "";
    IntPtr h = OpenProcess(0x1000, false, pid);
    if (h != IntPtr.Zero) {
      var sb = new System.Text.StringBuilder(1024); int n = 1024;
      if (QueryFullProcessImageName(h, 0, sb, ref n)) p = sb.ToString();
      CloseHandle(h);
    }
    if (exeCache.Count > 500) exeCache.Clear();
    exeCache[pid] = p;
    return p;
  }
  static string J(string s) {
    var b = new System.Text.StringBuilder("\"");
    foreach (char c in s) {
      if (c == '"') b.Append("\\\""); else if (c == '\\') b.Append("\\\\");
      else if (c < 0x20) b.AppendFormat("\\u{0:x4}", (int)c); else b.Append(c);
    }
    return b.Append('"').ToString();
  }

  public static string ListWindows(int ownPid) {
    var items = new System.Collections.Generic.List<string>();
    EnumWindows((h, l) => {
      if (!IsWindowVisible(h)) return true;
      if (GetWindow(h, 4) != IntPtr.Zero) return true;                 // owned popups
      int ex = GetWindowLong(h, -20);
      if ((ex & 0x80) != 0 && (ex & 0x40000) == 0) return true;      // tool windows
      int cloaked; if (DwmGetWindowAttribute(h, 14, out cloaked, 4) == 0 && cloaked != 0) return true; // hidden UWP / other desktops
      int len = GetWindowTextLength(h); if (len == 0) return true;
      var cls = new System.Text.StringBuilder(256); GetClassName(h, cls, 256);
      string c = cls.ToString();
      if (c == "Progman" || c == "WorkerW" || c == "Shell_TrayWnd" || c == "Shell_SecondaryTrayWnd") return true;
      uint pid; GetWindowThreadProcessId(h, out pid);
      if (pid == (uint)ownPid) return true;
      var t = new System.Text.StringBuilder(len + 1); GetWindowText(h, t, len + 1);
      items.Add("{\"h\":" + h.ToInt64() + ",\"t\":" + J(t.ToString()) + ",\"p\":" + pid + ",\"e\":" + J(ExeOf(pid)) + ",\"c\":" + J(c) + ",\"min\":" + (IsIconic(h) ? "true" : "false") + "}");
      return true;
    }, IntPtr.Zero);
    IntPtr fg = GetForegroundWindow(); uint fpid; GetWindowThreadProcessId(fg, out fpid);
    long fgv = fpid == (uint)ownPid ? -1 : fg.ToInt64();
    return "{\"type\":\"windows\",\"fg\":" + fgv + ",\"list\":[" + string.Join(",", items) + "]}";
  }

  public static void Activate(long hv) {
    IntPtr h = new IntPtr(hv);
    if (IsIconic(h)) ShowWindow(h, 9);
    keybd_event(0x12, 0, 0, UIntPtr.Zero);       // tapping Alt lets another process take the foreground
    SetForegroundWindow(h);
    keybd_event(0x12, 0, 2, UIntPtr.Zero);
  }
  public static void Minimize(long hv) { ShowWindow(new IntPtr(hv), 6); }
  public static void Close(long hv) { PostMessage(new IntPtr(hv), 0x0010, IntPtr.Zero, IntPtr.Zero); }
  public static void PressStart() { keybd_event(0x5B, 0, 0, UIntPtr.Zero); keybd_event(0x5B, 0, 2, UIntPtr.Zero); }
  public static void ShowDesktop() { keybd_event(0x5B, 0, 0, UIntPtr.Zero); keybd_event(0x44, 0, 0, UIntPtr.Zero); keybd_event(0x44, 0, 2, UIntPtr.Zero); keybd_event(0x5B, 0, 2, UIntPtr.Zero); }

  static int originalState = -1;
  static APPBARDATA Bar() { var d = new APPBARDATA(); d.cbSize = Marshal.SizeOf(typeof(APPBARDATA)); d.hWnd = FindWindow("Shell_TrayWnd", null); return d; }
  public static void HideTaskbar() {
    var d = Bar();
    if (originalState < 0) originalState = (int)SHAppBarMessage(0x4, ref d);   // ABM_GETSTATE
    d.lParam = new IntPtr(1);                                                  // ABS_AUTOHIDE
    SHAppBarMessage(0xA, ref d);                                               // ABM_SETSTATE
  }
  public static void RestoreTaskbar() {
    if (originalState < 0) return;
    var d = Bar(); d.lParam = new IntPtr(originalState);
    SHAppBarMessage(0xA, ref d);
    originalState = -1;
  }
}
"@

$ownPid = 0
if ($args.Count -gt 0) { $ownPid = [int]$args[0] }

# --- WinRT media session plumbing ---
$mgr = $null
try {
  Add-Type -AssemblyName System.Runtime.WindowsRuntime
  $asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
      $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
  function Await($op, [Type]$t) {
    $task = $asTaskGeneric.MakeGenericMethod($t).Invoke($null, @($op))
    if ($task.Wait(3000)) { return $task.Result }
    return $null
  }
  [void][Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager, Windows.Media.Control, ContentType = WindowsRuntime]
  [void][Windows.Storage.Streams.IRandomAccessStreamWithContentType, Windows.Storage.Streams, ContentType = WindowsRuntime]
  $mgr = Await ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager]::RequestAsync()) ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager])
} catch { $mgr = $null }

function Get-ArtBase64($props) {
  try {
    if ($null -eq $props.Thumbnail) { return $null }
    $ras = Await ($props.Thumbnail.OpenReadAsync()) ([Windows.Storage.Streams.IRandomAccessStreamWithContentType])
    if ($null -eq $ras) { return $null }
    $stream = [System.IO.WindowsRuntimeStreamExtensions]::AsStreamForRead($ras)
    $ms = New-Object System.IO.MemoryStream
    $stream.CopyTo($ms)
    $b = $ms.ToArray()
    $stream.Dispose(); $ms.Dispose()
    if ($b.Length -eq 0) { return $null }
    return [Convert]::ToBase64String($b)
  } catch { return $null }
}

$dockOn = $false
$lastWin = ''
$lastKey = ''
$lastArt = $null
$pending = [Console]::In.ReadLineAsync()
$tick = 0

while ($true) {
  # ---- commands from Asmo ----
  while ($pending.IsCompleted) {
    $cmd = $pending.Result
    if ($null -eq $cmd) { try { [AsmoDock]::RestoreTaskbar() } catch {}; exit }
    $pending = [Console]::In.ReadLineAsync()
    try {
      $s = $null
      if ($mgr) { $s = $mgr.GetCurrentSession() }
      $parts = $cmd.Trim().Split(' ')
      switch ($parts[0]) {
        'toggle' { if ($s) { [void]$s.TryTogglePlayPauseAsync() } }
        'next'   { if ($s) { [void]$s.TrySkipNextAsync() } }
        'prev'   { if ($s) { [void]$s.TrySkipPreviousAsync() } }
        'seek'   { if ($s) { [void]$s.TryChangePlaybackPositionAsync([long]([double]$parts[1] * 10000000)) } }
        'vol'    { [AsmoAudio]::SetVolume([float]$parts[1]); $tick = 3 }
        'mute'   { [AsmoAudio]::SetMute(-not [AsmoAudio]::GetMute()); $tick = 3 }
        'dock'   { $dockOn = ($parts[1] -eq '1'); $lastWin = '' }
        'activate' { [AsmoDock]::Activate([long]$parts[1]); $lastWin = '' }
        'minimize' { [AsmoDock]::Minimize([long]$parts[1]); $lastWin = '' }
        'close'  { [AsmoDock]::Close([long]$parts[1]) }
        'start'  { [AsmoDock]::PressStart() }
        'desktop' { [AsmoDock]::ShowDesktop() }
        'taskbar' { if ($parts[1] -eq 'hide') { [AsmoDock]::HideTaskbar() } else { [AsmoDock]::RestoreTaskbar() } }
        'emptybin' { Clear-RecycleBin -Force -ErrorAction SilentlyContinue }
      }
    } catch {}
  }

  # ---- report state about every 750 ms ----
  if ($tick -ge 3) {
    $tick = 0
    $out = @{ type = 'state'; fullscreen = $false; volume = $null; muted = $null; media = $null }
    try { $out.fullscreen = [AsmoWin]::ForegroundIsFullscreen($ownPid) } catch {}
    try { $out.volume = [Math]::Round([AsmoAudio]::GetVolume(), 3); $out.muted = [AsmoAudio]::GetMute() } catch {}
    try {
      if ($mgr) {
        $s = $mgr.GetCurrentSession()
        if ($s) {
          $p = Await ($s.TryGetMediaPropertiesAsync()) ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionMediaProperties])
          $info = $s.GetPlaybackInfo()
          $tl = $s.GetTimelineProperties()
          if ($p -and ($p.Title -or $p.Artist)) {
            $key = "$($p.Title)|$($p.Artist)|$($p.AlbumTitle)"
            $artChanged = $false
            if ($key -ne $lastKey) { $lastKey = $key; $lastArt = Get-ArtBase64 $p; $artChanged = $true }
            $out.media = @{
              title    = "$($p.Title)"
              artist   = "$($p.Artist)"
              album    = "$($p.AlbumTitle)"
              app      = "$($s.SourceAppUserModelId)"
              playing  = ($info.PlaybackStatus.ToString() -eq 'Playing')
              position = $tl.Position.TotalSeconds
              duration = ($tl.EndTime - $tl.StartTime).TotalSeconds
              updated  = $tl.LastUpdatedTime.ToUnixTimeMilliseconds()
              key      = $key
            }
            if ($artChanged) { $out.media.art = $lastArt; $out.media.artChanged = $true }
          }
        }
      }
    } catch {}
    try { [Console]::Out.WriteLine(($out | ConvertTo-Json -Compress -Depth 4)); [Console]::Out.Flush() } catch {}
  }
  # ---- open windows for the dock, sent only when something changed ----
  if ($dockOn -and ($tick % 2 -eq 0)) {
    try {
      $w = [AsmoDock]::ListWindows($ownPid)
      if ($w -ne $lastWin) { $lastWin = $w; [Console]::Out.WriteLine($w); [Console]::Out.Flush() }
    } catch {}
  }
  $tick++
  Start-Sleep -Milliseconds 250
}
