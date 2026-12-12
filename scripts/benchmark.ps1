param(
    [Parameter(Mandatory = $true)]
    [ValidateSet("lively", "veil")]
    [string]$Target,

    [int]$DurationSec = 10,

    [string]$Label = "",

    [Parameter(Mandatory = $true)]
    [string]$OutJson
)

$ErrorActionPreference = "Stop"

if (-not $Label) {
    $Label = "${Target}_benchmark"
}

function Get-TargetProcesses {
    param([string]$TargetName)
    if ($TargetName -eq "lively") {
        Get-Process -ErrorAction SilentlyContinue | Where-Object {
            $_.ProcessName -match '^Lively(\.Watchdog)?$|^mpv$'
        }
    } else {
        Get-Process -ErrorAction SilentlyContinue | Where-Object {
            $_.ProcessName -eq 'veil'
        }
    }
}

$procsStart = @(Get-TargetProcesses -TargetName $Target)
if ($procsStart.Count -eq 0) {
    throw "No running processes found for target '$Target'."
}

$pids = @($procsStart | Select-Object -ExpandProperty Id)
$cores = [Environment]::ProcessorCount

# Initial CPU snapshot
$cpuStart = @{}
foreach ($p in $procsStart) {
    try {
        $cpuStart[$p.Id] = $p.TotalProcessorTime.TotalMilliseconds
    } catch {}
}

$sw = [System.Diagnostics.Stopwatch]::StartNew()

$gpu3dSamples = New-Object System.Collections.Generic.List[double]
$gpuDecodeSamples = New-Object System.Collections.Generic.List[double]
$gpuCopySamples = New-Object System.Collections.Generic.List[double]

for ($i = 0; $i -lt $DurationSec; $i++) {
    $sum3d = 0.0
    $sumDecode = 0.0
    $sumCopy = 0.0
    try {
        $counters = Get-Counter '\GPU Engine(*)\Utilization Percentage' -ErrorAction Stop
        foreach ($sample in $counters.CounterSamples) {
            $inst = $sample.InstanceName
            $matched = $false
            foreach ($pidVal in $pids) {
                if ($inst -like "pid_${pidVal}_*") {
                    $matched = $true
                    break
                }
            }
            if (-not $matched) { continue }

            if ($inst -match 'engtype_3D') {
                $sum3d += $sample.CookedValue
            } elseif ($inst -match 'engtype_VideoDecode') {
                $sumDecode += $sample.CookedValue
            } elseif ($inst -match 'engtype_Copy') {
                $sumCopy += $sample.CookedValue
            }
        }
    } catch {
        # Counter temporarily unavailable
    }
    $gpu3dSamples.Add($sum3d)
    $gpuDecodeSamples.Add($sumDecode)
    $gpuCopySamples.Add($sumCopy)
    if ($i -lt ($DurationSec - 1)) {
        Start-Sleep -Seconds 1
    }
}

$sw.Stop()
$elapsedMs = $sw.Elapsed.TotalMilliseconds

$procsEnd = @(Get-TargetProcesses -TargetName $Target)
$totalCpuDeltaMs = 0.0
$totalWsBytes = 0L
$totalPrivBytes = 0L
$totalThreads = 0
$totalHandles = 0
$procBreakdown = @()

foreach ($p in $procsEnd) {
    try {
        $p.Refresh()
        $dCpu = 0.0
        if ($cpuStart.ContainsKey($p.Id)) {
            $dCpu = [Math]::Max(0.0, $p.TotalProcessorTime.TotalMilliseconds - $cpuStart[$p.Id])
        }
        $totalCpuDeltaMs += $dCpu
        $procCpuPct = [Math]::Round(($dCpu / ($elapsedMs * $cores)) * 100.0, 3)

        $ws = $p.WorkingSet64
        $priv = $p.PrivateMemorySize64
        $threads = $p.Threads.Count
        $handles = $p.HandleCount

        $totalWsBytes += $ws
        $totalPrivBytes += $priv
        $totalThreads += $threads
        $totalHandles += $handles

        $procBreakdown += [PSCustomObject]@{
            pid = $p.Id
            name = $p.ProcessName
            working_set_mb = [Math]::Round($ws / 1MB, 2)
            private_bytes_mb = [Math]::Round($priv / 1MB, 2)
            cpu_percent = $procCpuPct
            threads = $threads
            handles = $handles
        }
    } catch {}
}

$cpuPct = [Math]::Round(($totalCpuDeltaMs / ($elapsedMs * $cores)) * 100.0, 3)

# GPU Process Memory
$dedVramBytes = 0.0
$sharedGpuBytes = 0.0
try {
    $memCounters = Get-Counter '\GPU Process Memory(*)\Dedicated Usage', '\GPU Process Memory(*)\Shared Usage' -ErrorAction Stop
    foreach ($sample in $memCounters.CounterSamples) {
        $inst = $sample.InstanceName
        $matched = $false
        foreach ($pidVal in $pids) {
            if ($inst -like "pid_${pidVal}_*") {
                $matched = $true
                break
            }
        }
        if (-not $matched) { continue }
        if ($sample.Path -like '*\Dedicated Usage') {
            $dedVramBytes += $sample.CookedValue
        } elseif ($sample.Path -like '*\Shared Usage') {
            $sharedGpuBytes += $sample.CookedValue
        }
    }
} catch {}

function Get-Average {
    param([System.Collections.Generic.List[double]]$List)
    if ($List.Count -eq 0) { return 0.0 }
    $sum = 0.0
    foreach ($v in $List) { $sum += $v }
    return [Math]::Round($sum / $List.Count, 3)
}

# Disk footprint
$diskMb = 0.0
if ($Target -eq "lively") {
    $pkg = Get-AppxPackage *LivelyWallpaper* -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($pkg -and $pkg.InstallLocation -and (Test-Path $pkg.InstallLocation)) {
        $sizeBytes = (Get-ChildItem $pkg.InstallLocation -Recurse -File -ErrorAction SilentlyContinue | Measure-Object -Property Length -Sum).Sum
        $diskMb = [Math]::Round($sizeBytes / 1MB, 2)
    }
} else {
    $exePath = Join-Path (Split-Path $PSScriptRoot -Parent) "target\release\veil.exe"
    if (Test-Path $exePath) {
        $diskMb = [Math]::Round((Get-Item $exePath).Length / 1MB, 3)
    }
}

$result = [PSCustomObject]@{
    label = $Label
    target = $Target
    timestamp = (Get-Date).ToString("o")
    duration_sec = [Math]::Round($elapsedMs / 1000.0, 2)
    logical_cores = $cores
    process_count = $procBreakdown.Count
    working_set_mb = [Math]::Round($totalWsBytes / 1MB, 2)
    private_bytes_mb = [Math]::Round($totalPrivBytes / 1MB, 2)
    dedicated_vram_mb = [Math]::Round($dedVramBytes / 1MB, 2)
    shared_gpu_mem_mb = [Math]::Round($sharedGpuBytes / 1MB, 2)
    cpu_percent = $cpuPct
    gpu_3d_percent = (Get-Average $gpu3dSamples)
    gpu_video_decode_percent = (Get-Average $gpuDecodeSamples)
    gpu_copy_percent = (Get-Average $gpuCopySamples)
    threads = $totalThreads
    handles = $totalHandles
    disk_footprint_mb = $diskMb
    processes = $procBreakdown
}

$outDir = Split-Path $OutJson -Parent
if ($outDir -and -not (Test-Path $outDir)) {
    New-Item -ItemType Directory -Path $outDir -Force | Out-Null
}

$result | ConvertTo-Json -Depth 5 | Set-Content -Path $OutJson -Encoding UTF8
$result | ConvertTo-Json -Depth 5
