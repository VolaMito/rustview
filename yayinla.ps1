# Builds rustview and publishes a GitHub release.  Usage: .\yayinla.ps1 0.1.0 "what changed"
#   -Deneme        everything except the tag, the push and the release: only dist\ is written, .env is not read.
#   -SetupOlmadan  no setup exe (Inno Setup not needed).
# Uses the gh CLI login; if .env has GH_TOKEN / GH_REPO they are used instead. Without notes GitHub writes them.
# Assets: the setup, the portable zip, rustview.exe alone (the in-app updater downloads it) and SHA256SUMS.txt.
param([Parameter(Mandatory)][string]$Version, [string]$Notes = "", [switch]$Deneme, [switch]$SetupOlmadan)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Sürüm 1.2.3 biçiminde olmalı" }
$cargo = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if ($cargo -ne $Version) { throw "Cargo.toml'daki sürüm $cargo, $Version değil; önce onu güncelle" }
if (git status --porcelain) {
    if (-not $Deneme) { throw "Commit edilmemiş değişiklik var" }
    Write-Warning "Commit edilmemiş değişiklik var (deneme olduğu için devam)"
}

# Before the long build: the setup needs Inno Setup's compiler.
$iscc = $null
if (-not $SetupOlmadan) {
    $found = @((Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source, "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe")
    $iscc = $found | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
    if (-not $iscc) { throw "Inno Setup bulunamadı (ISCC.exe). Kurmak için: winget install JRSoftware.InnoSetup   Kurulum dosyası olmadan yayınlamak için: -SetupOlmadan" }
}

cmd /c '"C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul 2>nul && (cargo test --release && cargo build --release) 2>&1'
if ($LASTEXITCODE) { throw "Derleme ya da testler başarısız" }
if (-not (Test-Path target\release\libmpv-2.dll)) { throw "target\release\libmpv-2.dll yok: vendor\libmpv-2.dll'i koyup yeniden derle" }
# A version bump changes Cargo.lock during the build; the tag must point at a commit that has it.
if (-not $Deneme -and (git status --porcelain)) { throw "Derleme sırasında dosya değişti (Cargo.lock?); commit edip yeniden çalıştır" }

$dist = "dist\rustview-$Version"
Remove-Item dist -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory $dist | Out-Null
Copy-Item target\release\rustview.exe, target\release\libmpv-2.dll, LICENSE, README.md $dist
Compress-Archive "$dist\*" "dist\rustview-$Version.zip"
# The exe alone is a separate asset so the daily update does not re-download the 123 MB mpv DLL.
Copy-Item target\release\rustview.exe dist\rustview.exe
$assets = @("dist\rustview-$Version.zip", "dist\rustview.exe")
if ($iscc) {
    & $iscc /Q "/DAppVersion=$Version" installer\rustview.iss
    if ($LASTEXITCODE) { throw "Kurulum dosyası derlenemedi" }
    $assets = @("dist\rustview-setup-$Version.exe") + $assets
}
# `<sha256>  <name>`, what the updater reads (src/update.rs `sum_for`).
Get-FileHash $assets -Algorithm SHA256 | ForEach-Object { "$($_.Hash.ToLower())  $(Split-Path $_.Path -Leaf)" } | Set-Content dist\SHA256SUMS.txt -Encoding ascii
$assets += "dist\SHA256SUMS.txt"

if ($Deneme) {
    Write-Host "Deneme bitti: dosyalar dist\ içinde. Etiket, push ve GitHub sürümü yapılmadı."
    Get-ChildItem dist -File | Format-Table Name, Length -AutoSize
    return
}

if (Test-Path .env) {
    foreach ($line in Get-Content .env) {
        if ($line -match '^\s*(GH_TOKEN|GH_REPO)\s*=\s*(\S.*?)\s*$') { Set-Item "env:$($Matches[1])" $Matches[2].Trim('"', "'") }
    }
}
git tag "v$Version"
if ($LASTEXITCODE) { throw "v$Version etiketi oluşturulamadı (zaten var mı?)" }
# git has no stored GitHub credentials on this PC; borrow gh's login for this one push.
# git writes its progress to stderr, which 'Stop' would turn into an error; the exit code decides.
$ErrorActionPreference = 'Continue'
git -c credential.helper= -c "credential.helper=!gh auth git-credential" push origin HEAD "v$Version" 2>&1 | Out-Host
$pushed = $LASTEXITCODE
$ErrorActionPreference = 'Stop'
if ($pushed) { throw "Push başarısız" }
# A file, not an argument: Windows PowerShell mangles quotes inside native arguments.
$notesArgs = @('--generate-notes')
if ($Notes) {
    [IO.File]::WriteAllText("$PWD\dist\notlar.md", $Notes)
    $notesArgs = @('--notes-file', 'dist\notlar.md')
}
gh release create "v$Version" @assets --title "rustview $Version" @notesArgs
if ($LASTEXITCODE) { throw "GitHub sürümü oluşturulamadı; etiket gönderildi, 'gh release create v$Version ...' ile elle tamamla" }
