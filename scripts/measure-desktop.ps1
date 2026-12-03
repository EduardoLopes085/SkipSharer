param(
    [Parameter(Mandatory)]
    [string]$Executable,
    [ValidateRange(2, 15)]
    [int]$SampleSeconds = 5
)

$ErrorActionPreference = 'Stop'
$binary = Get-Item -LiteralPath $Executable
if ($binary.PSIsContainer -or $binary.Extension -ne '.exe') {
    throw 'Informe o caminho do executável Windows do SkipSharer.'
}
if (Get-Process -Name $binary.BaseName -ErrorAction SilentlyContinue) {
    throw 'Encerre as instâncias desse executável antes de medir, ou use uma build isolada com outro nome.'
}

if (-not ('SkipSharerMeasurement.Window' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;

namespace SkipSharerMeasurement {
    public static class Window {
        private delegate bool Enumerator(IntPtr window, IntPtr state);
        [DllImport("user32.dll")] private static extern bool EnumWindows(Enumerator callback, IntPtr state);
        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr window, StringBuilder title, int count);
        [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
        [DllImport("user32.dll")] private static extern bool PostMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);

        public static IntPtr Find(uint process) {
            IntPtr result = IntPtr.Zero;
            EnumWindows((window, state) => {
                uint owner;
                GetWindowThreadProcessId(window, out owner);
                if (owner != process) return true;
                var title = new StringBuilder(64);
                GetWindowText(window, title, title.Capacity);
                if (title.ToString() != "SkipSharer") return true;
                result = window;
                return false;
            }, IntPtr.Zero);
            return result;
        }

        public static bool Close(IntPtr window, uint process) {
            uint owner;
            GetWindowThreadProcessId(window, out owner);
            return owner == process && PostMessage(window, 0x0010, IntPtr.Zero, IntPtr.Zero);
        }
    }
}
'@
}

function Get-ProcessTreeSample {
    param([int]$Root)

    $children = @{}
    foreach ($entry in (Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId)) {
        $parent = [int]$entry.ParentProcessId
        if (-not $children.ContainsKey($parent)) {
            $children[$parent] = [System.Collections.Generic.List[int]]::new()
        }
        $children[$parent].Add([int]$entry.ProcessId)
    }
    $queue = [System.Collections.Generic.Queue[int]]::new()
    $queue.Enqueue($Root)
    $seen = [System.Collections.Generic.HashSet[int]]::new()
    while ($queue.Count -gt 0) {
        $child = $queue.Dequeue()
        if ($seen.Add($child) -and $children.ContainsKey($child)) {
            foreach ($descendant in $children[$child]) { $queue.Enqueue($descendant) }
        }
    }

    $tree = @(Get-Process -Id @($seen) -ErrorAction SilentlyContinue)
    $cpu = @{}
    foreach ($member in $tree) {
        $cpu[$member.Id] = [double]$member.CPU
    }
    [pscustomobject]@{
        At = [System.Diagnostics.Stopwatch]::GetTimestamp()
        Cpu = $cpu
        WorkingSet = ($tree | Measure-Object -Property WorkingSet64 -Sum).Sum
        PrivateBytes = ($tree | Measure-Object -Property PrivateMemorySize64 -Sum).Sum
    }
}

function Measure-Idle {
    param([int]$Root, [int]$Seconds)

    $before = Get-ProcessTreeSample $Root
    Start-Sleep -Seconds $Seconds
    $after = Get-ProcessTreeSample $Root
    if (-not $after.Cpu.ContainsKey($Root)) {
        throw 'O processo do SkipSharer encerrou durante a medição.'
    }
    $elapsed = ($after.At - $before.At) / [System.Diagnostics.Stopwatch]::Frequency
    $total = 0.0
    foreach ($memberId in $after.Cpu.Keys) {
        $total += [Math]::Max(0, $after.Cpu[$memberId] - $before.Cpu[$memberId])
    }
    [ordered]@{
        sample_seconds = [Math]::Round($elapsed, 2)
        processes = $after.Cpu.Count
        cpu_percent = [Math]::Round(100 * $total / $elapsed / [Environment]::ProcessorCount, 2)
        working_set_mib = [Math]::Round($after.WorkingSet / 1MB, 1)
        private_mib = [Math]::Round($after.PrivateBytes / 1MB, 1)
    }
}

function Wait-WindowState {
    param([System.Diagnostics.Process]$Process, [bool]$Open)

    $deadline = [System.Diagnostics.Stopwatch]::StartNew()
    do {
        $Process.Refresh()
        if ($Process.HasExited) { throw 'O SkipSharer encerrou antes de atingir o estado esperado.' }
        $handle = [SkipSharerMeasurement.Window]::Find($Process.Id)
        if (($handle -ne [IntPtr]::Zero) -eq $Open) { return $handle }
        Start-Sleep -Milliseconds 25
    } while ($deadline.Elapsed.TotalSeconds -lt 12)
    throw "O estado esperado da janela (aberta=$Open) não foi detectado em 12 segundos."
}

$process = $null
try {
    $startup = [System.Diagnostics.Stopwatch]::StartNew()
    $process = Start-Process -FilePath $binary.FullName -WindowStyle Hidden -PassThru
    $windowHandle = Wait-WindowState $process $true
    $windowMs = $startup.ElapsedMilliseconds
    Start-Sleep -Seconds 1
    $windowVisible = [SkipSharerMeasurement.Window]::IsWindowVisible($windowHandle)
    $windowIdle = Measure-Idle $process.Id $SampleSeconds
    if (-not [SkipSharerMeasurement.Window]::Close($windowHandle, $process.Id)) {
        throw 'Não foi possível fechar a janela para medir o modo bandeja.'
    }
    [void](Wait-WindowState $process $false)
    Start-Sleep -Seconds 1
    $trayIdle = Measure-Idle $process.Id $SampleSeconds

    [ordered]@{
        executable = $binary.Name
        logical_processors = [Environment]::ProcessorCount
        window_detected_ms = $windowMs
        window_visible = $windowVisible
        window_idle = $windowIdle
        tray_idle = $trayIdle
    } | ConvertTo-Json -Depth 4
} finally {
    if ($process -and -not $process.HasExited) {
        $process.Kill()
        [void]$process.WaitForExit(3000)
    }
}
