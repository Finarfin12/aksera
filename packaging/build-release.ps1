param(
    [string]$Version = "0.10.1"
)

$ErrorActionPreference = "Stop"

$AppRoot = Split-Path $PSScriptRoot -Parent
$MingwBin = "C:\vektora-tools\mingw64\bin"
if ($env:PATH -notlike "*$MingwBin*") {
    $env:PATH = "$MingwBin;$env:PATH"
}

Push-Location $AppRoot
try {
    Write-Host "[1/6] Running workspace tests..."
    cargo test --workspace --locked --offline
    if ($LASTEXITCODE -ne 0) { throw "cargo test failed" }

    Write-Host "[2/6] Building release binaries..."
    cargo build --workspace --release --locked --offline
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }

    $DistDir = Join-Path $AppRoot "target\dist"
    if (Test-Path $DistDir) {
        Remove-Item $DistDir -Recurse -Force
    }
    New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

    Write-Host "[3/6] Checking third-party licenses..."
    $LicensesOut = Join-Path $DistDir "LICENSES-THIRD-PARTY.txt"
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot "third_party_licenses.ps1") -ManifestPath (Join-Path $AppRoot "Cargo.toml") -OutputPath $LicensesOut
    if ($LASTEXITCODE -ne 0) { throw "third_party_licenses.ps1 failed" }

    Write-Host "[4/6] Staging 8 release files in TEMP..."
    $StageDir = Join-Path $env:TEMP ("aksera-stage-" + $PID)
    if (Test-Path $StageDir) { Remove-Item $StageDir -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $StageDir | Out-Null

    $ReleaseBinDir = Join-Path $AppRoot "target\x86_64-pc-windows-gnu\release"
    $FilesToStage = @(
        (Join-Path $ReleaseBinDir "aksera.exe"),
        (Join-Path $ReleaseBinDir "aksera-mcp.exe"),
        (Join-Path $AppRoot "ai-provider-presets.json"),
        (Join-Path $AppRoot "README.md"),
        (Join-Path $AppRoot "README.id.md"),
        (Join-Path $AppRoot "CHANGELOG.md"),
        (Join-Path $AppRoot "LICENSE"),
        $LicensesOut
    )
    foreach ($f in $FilesToStage) {
        if (-not (Test-Path $f)) { throw "Missing required stage file: $f" }
        Copy-Item $f -Destination $StageDir -Force
    }

    Write-Host "[5/6] Creating portable ZIP..."
    $ZipName = "Aksera_${Version}_x64-portable.zip"
    $ZipPath = Join-Path $DistDir $ZipName
    Compress-Archive -Path (Join-Path $StageDir "*") -DestinationPath $ZipPath -CompressionLevel Optimal -Force

    Write-Host "[6/6] Building Inno Setup installer..."
    $IsccCandidates = @(
        (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"),
        (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe")
    )
    $Iscc = $IsccCandidates | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
    if (-not $Iscc) { throw "ISCC.exe not found in LOCALAPPDATA or Program Files (x86)" }

    $IssPath = Join-Path $PSScriptRoot "aksera.iss"
    & $Iscc "/DAppVersion=$Version" "/DStageDir=$StageDir" "/DOutDir=$DistDir" $IssPath
    if ($LASTEXITCODE -ne 0) { throw "ISCC.exe failed" }

    $SetupName = "Aksera_${Version}_x64-setup.exe"
    $SetupPath = Join-Path $DistDir $SetupName
    if (-not (Test-Path $SetupPath)) { throw "Installer not created: $SetupPath" }

    # Remove standalone LICENSES-THIRD-PARTY.txt from dist root so only release artifacts + SHA256SUMS.txt remain
    Remove-Item $LicensesOut -Force -ErrorAction SilentlyContinue

    $HashTargets = @(
        @{ Name = $ZipName; Path = $ZipPath },
        @{ Name = $SetupName; Path = $SetupPath },
        @{ Name = "aksera.exe"; Path = (Join-Path $ReleaseBinDir "aksera.exe") },
        @{ Name = "aksera-mcp.exe"; Path = (Join-Path $ReleaseBinDir "aksera-mcp.exe") }
    )
    $SumLines = foreach ($t in $HashTargets) {
        $h = (Get-FileHash -Path $t.Path -Algorithm SHA256).Hash.ToLowerInvariant()
        "$h  $($t.Name)"
    }
    $SumsPath = Join-Path $DistDir "SHA256SUMS.txt"
    [System.IO.File]::WriteAllLines($SumsPath, $SumLines, [System.Text.UTF8Encoding]::new($false))

    if (Test-Path $StageDir) { Remove-Item $StageDir -Recurse -Force }
    Write-Host "Release artifacts ready in $DistDir"
    Get-ChildItem $DistDir | Select-Object Name, Length
} finally {
    Pop-Location
}