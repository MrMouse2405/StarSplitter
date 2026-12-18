param([string]$App = "$PSScriptRoot\..\cmake-build-msvc\rundir\RelWithDebInfo\starsplitter\app\StarSplitter.exe")
$ErrorActionPreference = 'Stop'
if (-not ('CompanionWindow' -as [type])) {
    Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class CompanionWindow {
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr hwnd);
    struct Rect { public int left, top, right, bottom; }
    public static void Toggle(IntPtr hwnd) {
        Rect r;
        if (!GetClientRect(hwnd, out r)) throw new Exception("No player window");
        int y = r.bottom - (int)(54 * GetDpiForWindow(hwnd) / 96);
        var point = new IntPtr((y << 16) | (r.right / 2));
        PostMessage(hwnd, 0x200, IntPtr.Zero, point);
        PostMessage(hwnd, 0x201, new IntPtr(1), point);
        PostMessage(hwnd, 0x202, IntPtr.Zero, point);
    }
}
'@
}
$name = 'StarSplitter-' + [guid]::NewGuid()
$server = [IO.Pipes.NamedPipeServerStream]::new($name, 'InOut', 1, 'Byte', 'Asynchronous')
try {
    $process = Start-Process $App -ArgumentList $name -PassThru
    if (!$server.WaitForConnectionAsync().Wait(10000)) { throw "GPUI failed to connect. Exit: $($process.ExitCode)" }
    $writer = [IO.StreamWriter]::new($server, [Text.UTF8Encoding]::new($false))
    $writer.WriteLine('{"type":"library","devices":[{"id":"d","name":"Headphones"}],"lists":[{"id":"a","name":"My playlist","sets":[{"id":"one","name":"Opening set","line1":"a.wav","line2":"b.wav"}]}],"endpoint":"d"}')
    $state='{"type":"state","playing":true,"loading":false,"position":48000,"duration":144000,"activeList":"a","activeSet":"one","line1Peak":0.2,"line2Peak":0.5,"line1Frames":144000,"line2Frames":146006}'
    $writer.WriteLine($state)
    $writer.Flush()
    if (!$process.WaitForInputIdle(5000)) { throw 'Window did not initialize' }
    # GPUI draws its own controls. Target the centered transport in this test window only.
    Start-Sleep -Milliseconds 500
    $process.Refresh()
    [CompanionWindow]::Toggle($process.MainWindowHandle)
    $read = [IO.StreamReader]::new($server).ReadLineAsync()
    for ($i=0; $i -lt 30 -and !$read.Wait(100); $i++) {
        $writer.WriteLine($state)
        $writer.Flush()
    }
    if (!$read.IsCompleted -or ($read.Result | ConvertFrom-Json).op -ne 'pause') { throw 'Missing pause command' }
} finally {
    $server.Dispose()
}
if (!$process.WaitForExit(5000) -or $process.ExitCode -ne 0) { throw 'Companion did not exit cleanly' }
Write-Output 'GPUI state restore, Pause command and pipe shutdown passed.'
