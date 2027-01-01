# Runs steps against the demo started by demo-run.ps1 (the same -Dir), in one process so that waits are exact.
# Steps, separated by ';':  click X Y | rclick X Y | dclick X Y | mclick X Y | move X Y | wheel N X Y
#                           key VK | down VK | up VK | wait MS | shot NAME
param([Parameter(Mandatory)][string]$Steps, [Parameter(Mandatory)][string]$Dir, [int]$ProcId = 0)
$dir = $Dir
if ($ProcId -eq 0) { $ProcId = [int](Get-Content (Join-Path $dir 'pid.txt')) }
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System; using System.Collections.Generic; using System.Drawing; using System.Runtime.InteropServices; using System.Threading;
public static class Act {
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
  [DllImport("user32.dll")] static extern uint MapVirtualKeyW(uint code, uint type);
  [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  static IntPtr hwnd; static RECT wr; static List<IntPtr> known = new List<IntPtr>(); static uint proc;
  [DllImport("user32.dll", EntryPoint="GetWindowLongPtrW")] static extern IntPtr Long(IntPtr h, int i);
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool on);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] static extern bool SetKeyboardState(byte[] s);
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, System.Text.StringBuilder s, int n);
  // The keys are held only for the thread of that window.
  static byte[] state = new byte[256];
  public static void Hold(int vk, bool on) {
    uint p, t = GetWindowThreadProcessId(hwnd, out p), me = GetCurrentThreadId();
    if (on) AttachThreadInput(me, t, true); if (!on) state = new byte[256]; else state[vk] = 0x80; SetKeyboardState(state); if (!on) AttachThreadInput(me, t, false);
  }
  public static void Type(string text) { foreach (var ch in text) { PostMessageW(hwnd, 0x0102, (IntPtr)ch, (IntPtr)1); Thread.Sleep(40); } }
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int t, uint flags);
  // The place is not changed, nor the order, and nothing is activated.
  public static void Size(int w, int h) { SetWindowPos(hwnd, IntPtr.Zero, 0, 0, w, h, 0x0002 | 0x0004 | 0x0010 | 0x0200); Thread.Sleep(300); GetWindowRect(hwnd, out wr); }
  public static void Close() { PostMessageW(hwnd, 0x0010, IntPtr.Zero, IntPtr.Zero); }
  // All windows with their places; the numbers stay the same during one run, the oldest handle that was seen first.
  public static string All() {
    var text = "";
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == proc && IsWindowVisible(h)) { RECT r; GetWindowRect(h, out r); if (r.R - r.L < 16) return true;
      if (!known.Contains(h)) known.Add(h);
      var title = new System.Text.StringBuilder(200); GetWindowTextW(h, title, 200);
      text += known.IndexOf(h) + ": hwnd " + h + " at " + r.L + "," + r.T + " " + (r.R-r.L) + "x" + (r.B-r.T) + " ex " + Long(h, -20).ToString("x") + " front " + (GetForegroundWindow() == h) + " title " + title + "\n"; } return true; }, IntPtr.Zero);
    return text;
  }
  public static void Win(string word) {
    All(); int n; if (int.TryParse(word, out n) && n < known.Count) hwnd = known[n];
    else foreach (var h in known) { var title = new System.Text.StringBuilder(200); GetWindowTextW(h, title, 200); if (title.ToString().Contains(word) && Long(h, -16) != IntPtr.Zero) hwnd = h; }
    GetWindowRect(hwnd, out wr);
  }
  static IntPtr L(int x, int y) { return (IntPtr)((y << 16) | (x & 0xFFFF)); }
  public static string Find(uint pid) {
    SetThreadDpiAwarenessContext((IntPtr)(-4)); proc = pid;
    var found = new List<IntPtr>();
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); RECT r; GetWindowRect(h, out r);
      if (p == pid && IsWindowVisible(h) && r.R - r.L >= 16 && r.B - r.T >= 16) found.Add(h); return true; }, IntPtr.Zero);
    if (found.Count == 0) return "no window";
    hwnd = found[0]; GetWindowRect(hwnd, out wr); return "window " + (wr.R - wr.L) + "x" + (wr.B - wr.T);
  }
  static IntPtr At(int x, int y) { var p = new POINT { X = wr.L + x, Y = wr.T + y }; ScreenToClient(hwnd, ref p); return L(p.X, p.Y); }
  public static void Move(int x, int y) { PostMessageW(hwnd, 0x0200, IntPtr.Zero, At(x, y)); Thread.Sleep(40); }
  public static void Button(int x, int y, uint down, uint up, int held, int times) {
    Move(x, y); var at = At(x, y);
    for (int i = 0; i < times; i++) { PostMessageW(hwnd, down, (IntPtr)held, at); Thread.Sleep(40); PostMessageW(hwnd, up, IntPtr.Zero, at); Thread.Sleep(50); }
  }
  public static void Press(int x, int y, bool down) { var at = At(x, y); if (down) { Move(x, y); PostMessageW(hwnd, 0x0201, (IntPtr)1, at); } else { PostMessageW(hwnd, 0x0202, IntPtr.Zero, at); } }
  public static void Drag(int x, int y) { PostMessageW(hwnd, 0x0200, (IntPtr)1, At(x, y)); Thread.Sleep(30); }
  public static void Wheel(int n, int x, int y) { Move(x, y); PostMessageW(hwnd, 0x020A, (IntPtr)((n * 120) << 16), L(wr.L + x, wr.T + y)); }
  public static void HWheel(int raw, int x, int y) { PostMessageW(hwnd, 0x020E, (IntPtr)(raw << 16), L(wr.L + x, wr.T + y)); Thread.Sleep(16); }
  public static void Key(int vk, bool down, bool up) {
    uint scan = MapVirtualKeyW((uint)vk, 0);
    if (down) PostMessageW(hwnd, 0x0100, (IntPtr)vk, (IntPtr)(1 | (scan << 16)));
    if (down && up) Thread.Sleep(30);
    if (up) PostMessageW(hwnd, 0x0101, (IntPtr)vk, (IntPtr)(1 | (scan << 16) | (1 << 30) | (1u << 31)));
  }
  public static string Shot(string path) {
    int w = wr.R - wr.L, h = wr.B - wr.T;
    using (var bmp = new Bitmap(w, h, System.Drawing.Imaging.PixelFormat.Format24bppRgb)) { using (var g = Graphics.FromImage(bmp)) { var dc = g.GetHdc(); PrintWindow(hwnd, dc, 2); g.ReleaseHdc(dc); } bmp.Save(path, System.Drawing.Imaging.ImageFormat.Png); }
    return path;
  }
}
'@
[Act]::Find([uint32]$ProcId) | Out-Null
foreach ($step in ($Steps -split ';')) {
  $w = ($step.Trim() -split '\s+'); if ($w[0] -eq '') { continue }
  switch ($w[0]) {
    'click'  { [Act]::Button([int]$w[1], [int]$w[2], 0x0201, 0x0202, 1, 1) }
    'dclick' { [Act]::Button([int]$w[1], [int]$w[2], 0x0201, 0x0202, 1, 2) }
    'rclick' { [Act]::Button([int]$w[1], [int]$w[2], 0x0204, 0x0205, 2, 1) }
    'mclick' { [Act]::Button([int]$w[1], [int]$w[2], 0x0207, 0x0208, 0x10, 1) }
    'press'  { [Act]::Press([int]$w[1], [int]$w[2], $true) }
    'release' { [Act]::Press([int]$w[1], [int]$w[2], $false) }
    'drag'   { [Act]::Drag([int]$w[1], [int]$w[2]) }
    'move'   { [Act]::Move([int]$w[1], [int]$w[2]) }
    'wheel'  { [Act]::Wheel([int]$w[1], [int]$w[2], [int]$w[3]) }
    'hwheel' { for ($i = 0; $i -lt [int]$w[4]; $i++) { [Act]::HWheel([int]$w[1], [int]$w[2], [int]$w[3]) } }
    'key'    { [Act]::Key([int]$w[1], $true, $true) }
    'down'   { [Act]::Key([int]$w[1], $true, $false) }
    'up'     { [Act]::Key([int]$w[1], $false, $true) }
    'win'    { [Act]::Win($w[1]) }
    'hold'   { [Act]::Hold([int]$w[1], $true) }
    'free'   { [Act]::Hold(0, $false) }
    'type'   { [Act]::Type($w[1]) }
    'size'   { [Act]::Size([int]$w[1], [int]$w[2]) }
    'close'  { [Act]::Close() }
    'list'   { [Act]::All() }
    'wait'   { Start-Sleep -Milliseconds ([int]$w[1]) }
    'shot'   { [Act]::Shot((Join-Path $dir ("shots\" + $w[1] + ".png"))) }
  }
}
