param([Parameter(Mandatory)][string]$Executable)
$ErrorActionPreference = 'Stop'

# WebView2 and the tray can own other top-level windows. Follow the same HWND
# through hide and restore, even if Process.MainWindowHandle switches windows.
if (-not ('HamsterTest.Window' -as [type])) {
    Add-Type -Name Window -Namespace HamsterTest -MemberDefinition @'
[DllImport("user32.dll", CharSet=CharSet.Unicode)]
private static extern IntPtr FindWindow(string className, string windowName);
public static IntPtr ForTitle(string title) => FindWindow(null, title);
[DllImport("user32.dll")]
public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint processId);
[DllImport("user32.dll")]
public static extern bool IsWindowVisible(IntPtr hWnd);
[DllImport("user32.dll", CharSet=CharSet.Unicode)]
public static extern bool PostMessage(IntPtr hWnd, uint message, IntPtr wParam, IntPtr lParam);
'@
}

$config = Get-Content -Raw "$PSScriptRoot/../src-tauri/tauri.conf.json" | ConvertFrom-Json
$title = ($config.app.windows | Where-Object label -eq 'main').title
$local = [Environment]::GetFolderPath('LocalApplicationData')
$directory = Join-Path $local $config.identifier
$db = Join-Path $directory 'library.sqlite3'
Write-Host "Testing $Executable with $db"

function Wait-HamsterWindow([bool]$Visible, [IntPtr]$Handle = [IntPtr]::Zero) {
    for ($attempt = 0; $attempt -lt 300; $attempt++) {
        Start-Sleep -Milliseconds 200
        $app.Refresh()
        if ($app.HasExited) { throw "App exited unexpectedly ($($app.ExitCode))" }
        $hwnd = $Handle
        if ($hwnd -eq [IntPtr]::Zero) {
            $hwnd = [HamsterTest.Window]::ForTitle($title)
        }
        [uint32]$owner = 0
        [void][HamsterTest.Window]::GetWindowThreadProcessId($hwnd, [ref]$owner)
        $shown = [HamsterTest.Window]::IsWindowVisible($hwnd)
        $ready = Test-Path -LiteralPath $db -PathType Leaf
        if ($attempt % 50 -eq 0) {
            Write-Host "Waiting for visible=$Visible. PID $owner/$($app.Id), window $hwnd, visible=$shown, database=$ready"
        }
        if ($owner -eq $app.Id -and $shown -eq $Visible -and $ready) {
            Write-Host "Verified $title window $hwnd, PID $owner, visible=$shown"
            return $hwnd
        }
    }
    if (Test-Path $directory) { Get-ChildItem $directory -Name | Write-Host }
    Write-Host "WebView2 process count: $(@(Get-Process msedgewebview2 -ErrorAction SilentlyContinue).Count)"
    throw "Expected visible=$Visible. Window $hwnd, PID $owner, visible=$shown, process $($app.Id), current main window $($app.MainWindowHandle) '$($app.MainWindowTitle)'"
}

$app = Start-Process -FilePath $Executable -PassThru
try {
    [void]$app.WaitForInputIdle(20000)
    $main = Wait-HamsterWindow $true
    # WM_CLOSE targets only the verified main window of the test process.
    if (-not [HamsterTest.Window]::PostMessage($main, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)) {
        throw 'Cannot request window close'
    }
    [void](Wait-HamsterWindow $false $main)
    $another = Start-Process -FilePath $Executable -PassThru
    if (-not $another.WaitForExit(20000) -or $another.ExitCode -ne 0) {
        throw 'Second instance did not exit cleanly'
    }
    [void](Wait-HamsterWindow $true $main)
} finally {
    if (-not $app.HasExited) {
        Stop-Process -InputObject $app
        [void]$app.WaitForExit(10000)
    }
}
