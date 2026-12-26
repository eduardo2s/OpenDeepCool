# Builds OpenDeepCool for Windows (MSYS2 UCRT64 + Rust GNU target),
# bundles GTK4 runtime DLLs into dist\windows\, creates a portable .zip,
# and builds OpenDeepCool-Setup-x86_64.exe if Inno Setup (ISCC.exe) is installed.

$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
$MsysRoot = if ($env:MSYS2_ROOT) { $env:MSYS2_ROOT } else { "C:\msys64" }
$UcrtBin = Join-Path $MsysRoot "ucrt64\bin"
$UcrtLib = Join-Path $MsysRoot "ucrt64\lib"
$UcrtShare = Join-Path $MsysRoot "ucrt64\share"

if (-not (Test-Path $UcrtBin)) {
    throw "MSYS2 UCRT64 not found at $UcrtBin. Install MSYS2 and run: pacman -S --needed mingw-w64-ucrt-x86_64-gtk4 mingw-w64-ucrt-x86_64-pkgconf mingw-w64-ucrt-x86_64-gcc mingw-w64-ucrt-x86_64-librsvg"
}

$env:PATH = "$UcrtBin;$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:PKG_CONFIG_PATH = "$UcrtLib\pkgconfig;$UcrtShare\pkgconfig"
$env:PKG_CONFIG_ALLOW_CROSS = "1"
$env:GTK_CSD = "0"

Push-Location $Root
try {
    Write-Host "==> Building OpenDeepCool (release, x86_64-pc-windows-gnu)..." -ForegroundColor Cyan
    cargo build --release --target x86_64-pc-windows-gnu
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $ExePath = Join-Path $Root "target\x86_64-pc-windows-gnu\release\opendeepcool.exe"
    $DistDir = Join-Path $Root "dist\windows"
    if (Test-Path $DistDir) { Remove-Item -Recurse -Force $DistDir }
    New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

    Copy-Item $ExePath (Join-Path $DistDir "opendeepcool.exe")

    Write-Host "==> Bundling required MSYS2 / GTK4 DLLs (static PE scan via objdump)..." -ForegroundColor Cyan
    $Objdump = Join-Path $UcrtBin "objdump.exe"
    $Visited = New-Object 'System.Collections.Generic.HashSet[string]' ([System.StringComparer]::OrdinalIgnoreCase)
    $Queue = New-Object 'System.Collections.Generic.Queue[string]'
    $Queue.Enqueue($ExePath)

    function Collect-DllDeps([string]$StartBinary) {
        $Queue.Enqueue($StartBinary)
        while ($Queue.Count -gt 0) {
            $curr = $Queue.Dequeue()
            $out = & $Objdump -p $curr 2>$null
            foreach ($line in $out) {
                if ($line -match "DLL Name:\s+([^\s]+\.dll)") {
                    $dllName = $Matches[1]
                    if ($Visited.Add($dllName)) {
                        $srcDll = Join-Path $UcrtBin $dllName
                        if (Test-Path $srcDll) {
                            Copy-Item $srcDll $DistDir -Force
                            $Queue.Enqueue($srcDll)
                        }
                    }
                }
            }
        }
    }

    Collect-DllDeps $ExePath

    # Extra runtime helpers & image loaders needed by GTK4 on Windows
    foreach ($helper in @("gspawn-win64-helper.exe", "gspawn-win64-helper-console.exe", "gdbus.exe")) {
        $src = Join-Path $UcrtBin $helper
        if (Test-Path $src) {
            Copy-Item $src $DistDir -Force
            Collect-DllDeps $src
        }
    }

    # Bundle PawnIOLib.dll if installed on the build machine
    $PawnDll = "C:\Program Files\PawnIO\PawnIOLib.dll"
    if (Test-Path $PawnDll) {
        Copy-Item $PawnDll $DistDir -Force
    }

    # GLib compiled schemas
    $SchemasDst = Join-Path $DistDir "share\glib-2.0\schemas"
    New-Item -ItemType Directory -Force -Path $SchemasDst | Out-Null
    Copy-Item (Join-Path $UcrtShare "glib-2.0\schemas\gschemas.compiled") $SchemasDst -Force

    # GdkPixbuf loaders (PNG/SVG/etc.)
    $PixbufSrc = Join-Path $UcrtLib "gdk-pixbuf-2.0"
    if (Test-Path $PixbufSrc) {
        Copy-Item -Recurse -Force $PixbufSrc (Join-Path $DistDir "lib\gdk-pixbuf-2.0")
        Get-ChildItem (Join-Path $DistDir "lib\gdk-pixbuf-2.0") -Recurse -Filter "*.dll" | ForEach-Object {
            Collect-DllDeps $_.FullName
        }
    }

    # Minimal Adwaita symbolic icons for GTK4 standard controls
    $IconsSrc = Join-Path $UcrtShare "icons\Adwaita"
    if (Test-Path $IconsSrc) {
        $IconsDst = Join-Path $DistDir "share\icons\Adwaita"
        New-Item -ItemType Directory -Force -Path $IconsDst | Out-Null
        if (Test-Path (Join-Path $IconsSrc "index.theme")) {
            Copy-Item (Join-Path $IconsSrc "index.theme") $IconsDst -Force
        }
        if (Test-Path (Join-Path $IconsSrc "symbolic")) {
            Copy-Item -Recurse -Force (Join-Path $IconsSrc "symbolic") (Join-Path $IconsDst "symbolic")
        }
    }

    # GTK4 settings.ini (prefer dark theme & clean font rendering on Windows)
    $GtkCfgDir = Join-Path $DistDir "etc\gtk-4.0"
    New-Item -ItemType Directory -Force -Path $GtkCfgDir | Out-Null
    Set-Content -Path (Join-Path $GtkCfgDir "settings.ini") -Value @"
[Settings]
gtk-application-prefer-dark-theme=1
gtk-font-name=Segoe UI 10
"@

    Write-Host "==> Creating portable ZIP archive..." -ForegroundColor Cyan
    $ZipPath = Join-Path $Root "dist\OpenDeepCool-windows-x86_64-portable.zip"
    if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
    Compress-Archive -Path "$DistDir\*" -DestinationPath $ZipPath

    # Build Inno Setup installer if ISCC.exe is available
    $IsccCandidates = @(
        "iscc",
        "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
        "C:\Program Files\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    )
    $Iscc = $null
    foreach ($c in $IsccCandidates) {
        if (Get-Command $c -ErrorAction SilentlyContinue) {
            $Iscc = (Get-Command $c).Source
            break
        }
    }

    if ($Iscc) {
        $CargoToml = Get-Content (Join-Path $Root "Cargo.toml") -Raw
        $AppVersion = if ($CargoToml -match '(?m)^version\s*=\s*"([^"]+)"') { $Matches[1] } else { "0.3.0" }
        Write-Host "==> Building Windows Installer v$AppVersion via Inno Setup..." -ForegroundColor Cyan
        & $Iscc "/DMyAppVersion=$AppVersion" (Join-Path $Root "installer\OpenDeepCool.iss")
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        Write-Host "==> Installer ready: dist\OpenDeepCool-Setup-x86_64.exe" -ForegroundColor Green
    } else {
        Write-Host "==> Inno Setup (ISCC.exe) not found; skipped .exe installer. Portable ZIP is ready at $ZipPath" -ForegroundColor Yellow
    }
}
finally {
    Pop-Location
}
