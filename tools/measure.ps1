# Idle RAM and CPU of the agent, plus installed size of the release build.
param([string]$Dir = "$PSScriptRoot\..\target\release", [int]$Seconds = 20)
if (Get-Process nonet -ErrorAction SilentlyContinue) { Write-Host "Quit the running Nonet first: this test would clash with it."; exit 3 }
$work = Join-Path $env:TEMP "nonet-measure"; New-Item -ItemType Directory -Force $work | Out-Null
$env:NONET_CONFIG = Join-Path $work "config.toml"; $env:NONET_NO_AUTOSTART = "1"
$p = Start-Process (Join-Path $Dir "nonet.exe") -PassThru
Start-Sleep -Seconds 4
$p.Refresh(); $cpu0 = $p.TotalProcessorTime.TotalMilliseconds
Start-Sleep -Seconds $Seconds
$p.Refresh(); $cpu1 = $p.TotalProcessorTime.TotalMilliseconds
$ws = [math]::Round($p.WorkingSet64 / 1MB, 1); $priv = [math]::Round($p.PrivateMemorySize64 / 1MB, 1)
$cpuPct = [math]::Round(($cpu1 - $cpu0) / ($Seconds * 1000 * [Environment]::ProcessorCount) * 100, 3)
"Working set: $ws MB, private: $priv MB, idle CPU: $cpuPct % over $Seconds s, threads: $($p.Threads.Count)"
Stop-Process -Id $p.Id -Force
$size = (@("nonet.exe", "nonet-settings.exe") | ForEach-Object { Get-Item (Join-Path $Dir $_) } | Measure-Object Length -Sum).Sum
"Installed exe size: $([math]::Round($size / 1MB, 2)) MB"
