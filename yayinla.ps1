# Builds rustview and publishes a GitHub release.  Usage: .\yayinla.ps1 0.1.0 "what changed"
# Uses the gh CLI login; if .env has GH_TOKEN / GH_REPO they are used instead.
param([Parameter(Mandatory)][string]$Version, [string]$Notes = "")
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Sürüm 1.2.3 biçiminde olmalı" }
if (Test-Path .env) { Get-Content .env | Where-Object { $_ -match '^\s*(GH_TOKEN|GH_REPO)=(.+)$' } | ForEach-Object { Set-Item "env:$($Matches[1])" $Matches[2].Trim() } }
if ((Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value -ne $Version) { throw "Cargo.toml'daki sürüm $Version değil; önce onu güncelle" }
if (git status --porcelain) { throw "Commit edilmemiş değişiklik var" }

cmd /c '"C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul 2>nul && cargo test --release && cargo build --release'
if ($LASTEXITCODE) { throw "Derleme ya da testler başarısız" }

$dist = "dist\rustview-$Version"
Remove-Item dist -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory $dist | Out-Null
Copy-Item target\release\rustview.exe, target\release\libmpv-2.dll, LICENSE, README.md $dist
Compress-Archive "$dist\*" "dist\rustview-$Version.zip"
# The exe alone is a separate asset so the daily update does not re-download the 123 MB mpv DLL.
Copy-Item target\release\rustview.exe dist\rustview.exe
(Get-FileHash dist\rustview.exe, "dist\rustview-$Version.zip" -Algorithm SHA256 | ForEach-Object { "$($_.Hash.ToLower())  $(Split-Path $_.Path -Leaf)" }) | Set-Content dist\SHA256SUMS.txt

git tag "v$Version"
git push origin HEAD "v$Version"
gh release create "v$Version" "dist\rustview-$Version.zip" dist\rustview.exe dist\SHA256SUMS.txt --title "rustview $Version" --notes $Notes
