$ErrorActionPreference = "Stop"

$Repo = "MuaraAI/FluxCode"
$Version = if ($env:FLUXCODE_VERSION) { $env:FLUXCODE_VERSION } else { "latest" }
$InstallDir = if ($env:FLUXCODE_INSTALL_DIR) { $env:FLUXCODE_INSTALL_DIR } else { Join-Path $env:USERPROFILE ".fluxcode\app" }

function Resolve-LatestTag {
    try {
        $latest = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -UseBasicParsing
        if ($latest.tag_name) { return $latest.tag_name }
    } catch {}
    $releases = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases?per_page=1" -UseBasicParsing
    if ($releases -and $releases[0].tag_name) { return $releases[0].tag_name }
    throw "Could not determine latest release tag for $Repo"
}

if ($Version -eq "latest") {
    $Tag = Resolve-LatestTag
} elseif ($Version.StartsWith("v") -or $Version.StartsWith("BuildDev-")) {
    $Tag = $Version
} else {
    $Tag = "v$Version"
}

$Asset = "FluxCode-$Tag-windows-x64.zip"
$BaseUrl = "https://github.com/$Repo/releases/download/$Tag"

$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("fluxcode-install-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null

try {
    $ZipPath = Join-Path $TmpDir $Asset
    $SumPath = Join-Path $TmpDir "SHA256SUMS.txt"

    Write-Host "Downloading $Asset ($Tag)..."
    Invoke-WebRequest -Uri "$BaseUrl/$Asset" -OutFile $ZipPath -UseBasicParsing

    try {
        Invoke-WebRequest -Uri "$BaseUrl/SHA256SUMS.txt" -OutFile $SumPath -UseBasicParsing
        $ExpectedLine = Get-Content $SumPath | Where-Object { $_ -match ("\s\*?" + [regex]::Escape($Asset) + "$") } | Select-Object -First 1
        if ($ExpectedLine) {
            $Expected = ($ExpectedLine -split "\s+")[0].ToLowerInvariant()
            $Actual = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($Actual -ne $Expected) {
                throw "Checksum mismatch for $Asset (expected $Expected, got $Actual)"
            }
            Write-Host "SHA256 verified."
        }
    } catch [System.Net.WebException] {
        # Older releases before SHA256SUMS.txt was added
    }

    $UnzipDir = Join-Path $TmpDir "unzip"
    Expand-Archive -Path $ZipPath -DestinationPath $UnzipDir -Force

    $InnerInstall = Join-Path $UnzipDir "install.ps1"
    $InnerExe = Join-Path $UnzipDir "FluxCode.exe"
    if (-not (Test-Path $InnerInstall) -or -not (Test-Path $InnerExe)) {
        throw "install.ps1 or FluxCode.exe missing inside $Asset"
    }

    & $InnerInstall -Exe $InnerExe -Dir $InstallDir
} finally {
    Remove-Item -Recurse -Force $TmpDir -ErrorAction SilentlyContinue
}
