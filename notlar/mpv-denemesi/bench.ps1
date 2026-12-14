# Startup timing: runs each configuration N times (interleaved), prints the ms stamps of each run.
param([string]$File = "$PSScriptRoot\media\test1080.mp4", [int]$N = 5)
$exe = "$PSScriptRoot\target\release\mpv-spike.exe"
$configs = [ordered]@{
    'early'           = @()
    'late'            = @('--late')
    'early,interop=no' = @('--opt', 'gpu-hwdec-interop=no')
    'early,hwdec=no'  = @('--opt', 'hwdec=no')
    'early,prewarm'   = @('--prewarm-cuda')
    'early,sw'        = @('--opt', 'gpu-hwdec-interop=no', '--opt', 'hwdec=no')
    'early,d3d11copy' = @('--opt', 'gpu-hwdec-interop=no', '--opt', 'hwdec=d3d11va-copy')
}
if ($env:SPIKE_CONFIGS) { $keep = $env:SPIKE_CONFIGS -split ';'; foreach ($k in @($configs.Keys)) { if ($k -notin $keep) { $configs.Remove($k) } } }
New-Item -ItemType Directory -Force "$PSScriptRoot\out\bench" | Out-Null
for ($i = 0; $i -lt $N; $i++) {
    foreach ($name in $configs.Keys) {
        $log = "$PSScriptRoot\out\bench\$($name -replace '[,=]','_')-$i.txt"
        Remove-Item $log -ErrorAction SilentlyContinue
        $p = Start-Process $exe -ArgumentList (@('play', $File, '--log', $log) + $configs[$name]) -PassThru
        if (-not $p.WaitForExit(30000)) { $p.Kill(); "KILLED $name" }
        $t = Get-Content $log
        $get = { param($pat) (($t | Select-String -SimpleMatch $pat | Select-Object -First 1).Line -split '\s+' | Where-Object { $_ })[0] }
        $hw = ($t | Select-String 'mpv ready').Line -replace '.*mpv ready: ', ''
        '{0,-18} run {1}: gl {2,7} rctx {3,7} loaded {4,7} restart {5,7} FIRST {6,7} | {7} | {8}' -f $name, $i, (& $get 'window + GL'), (& $get 'render context +'), (& $get 'file-loaded'), (& $get 'playback-restart'), (& $get 'FIRST VIDEO'), $hw, (($t | Select-String 'hwdec-current|cuda prewarm').Line -join ' ')
    }
}
