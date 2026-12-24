param(
    [string]$ManifestPath = (Join-Path (Split-Path $PSScriptRoot -Parent) "Cargo.toml"),
    [string]$OutputPath = (Join-Path (Split-Path $PSScriptRoot -Parent) "target\dist\LICENSES-THIRD-PARTY.txt"),
    [string]$MetadataJsonPath = ""
)

$ErrorActionPreference = "Stop"

$AllowedLicenses = @(
    "MIT",
    "Apache-2.0",
    "BSD",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "Zlib",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "OFL-1.1",
    "MPL-2.0",
    "Ubuntu-font-1.0",
    "CDLA-Permissive-2.0",
    "BSL-1.0"
)

function Test-SpdxExpression {
    param([string]$Expr)
    if ([string]::IsNullOrWhiteSpace($Expr)) { return $false }

    # Normalize slash-separated OR (legacy SPDX) and pad parens
    $norm = $Expr -replace '\(', ' ( ' -replace '\)', ' ) ' -replace '/', ' OR '
    $tokens = @($norm -split '\s+' | Where-Object { $_ -ne "" })
    if ($tokens.Count -eq 0) { return $false }

    $script:pos = 0
    $script:toks = $tokens

    function Parse-Or {
        $left = Parse-And
        while ($script:pos -lt $script:toks.Count -and $script:toks[$script:pos] -eq "OR") {
            $script:pos++
            $right = Parse-And
            $left = ($left -or $right)
        }
        return $left
    }

    function Parse-And {
        $left = Parse-Primary
        while ($script:pos -lt $script:toks.Count -and $script:toks[$script:pos] -eq "AND") {
            $script:pos++
            $right = Parse-Primary
            $left = ($left -and $right)
        }
        return $left
    }

    function Parse-Primary {
        if ($script:pos -ge $script:toks.Count) {
            throw "Unexpected end of SPDX expression: $Expr"
        }
        $tok = $script:toks[$script:pos]
        if ($tok -eq "(") {
            $script:pos++
            $val = Parse-Or
            if ($script:pos -ge $script:toks.Count -or $script:toks[$script:pos] -ne ")") {
                throw "Unmatched '(' in SPDX expression: $Expr"
            }
            $script:pos++
            return $val
        }
        $script:pos++
        return ($AllowedLicenses -contains $tok)
    }

    try {
        $ok = Parse-Or
        if ($script:pos -lt $script:toks.Count) { return $false }
        return $ok
    } catch {
        return $false
    }
}

if (-not [string]::IsNullOrWhiteSpace($MetadataJsonPath)) {
    $meta = Get-Content $MetadataJsonPath -Raw -Encoding UTF8 | ConvertFrom-Json
} else {
    $metaRaw = cargo metadata --manifest-path $ManifestPath --offline --locked --filter-platform x86_64-pc-windows-gnu --format-version 1
    if ($LASTEXITCODE -ne 0) {
        Write-Error "cargo metadata failed with exit code $LASTEXITCODE"
        exit 1
    }
    $meta = $metaRaw | ConvertFrom-Json
}

$wsIds = @($meta.workspace_members)
$thirdParty = @($meta.packages | Where-Object { $wsIds -notcontains $_.id } | Sort-Object name, version)

$failed = @()
foreach ($pkg in $thirdParty) {
    $lic = $pkg.license
    if (-not (Test-SpdxExpression $lic)) {
        $failed += "$($pkg.name) $($pkg.version): '$lic'"
    }
}

if ($failed.Count -gt 0) {
    [Console]::Error.WriteLine("Disallowed or unknown third-party license(s) detected:")
    foreach ($f in $failed) {
        [Console]::Error.WriteLine("  - $f")
    }
    exit 1
}

$outDir = Split-Path $OutputPath -Parent
if ($outDir -and -not (Test-Path $outDir)) {
    New-Item -ItemType Directory -Force -Path $outDir | Out-Null
}

$sb = [System.Text.StringBuilder]::new()
[void]$sb.AppendLine("Aksera Third-Party Licenses")
[void]$sb.AppendLine("Generated from Cargo.lock (target: x86_64-pc-windows-gnu)")
[void]$sb.AppendLine("Total third-party crates: $($thirdParty.Count)")
[void]$sb.AppendLine("")

foreach ($pkg in $thirdParty) {
    $repo = if ($pkg.repository) { $pkg.repository } elseif ($pkg.homepage) { $pkg.homepage } else { "(none)" }
    [void]$sb.AppendLine("================================================================================")
    [void]$sb.AppendLine("$($pkg.name) $($pkg.version)")
    [void]$sb.AppendLine("SPDX: $($pkg.license)")
    [void]$sb.AppendLine("Repository: $repo")

    $crateDir = Split-Path $pkg.manifest_path -Parent
    if ($crateDir -and (Test-Path $crateDir)) {
        $licFiles = @(Get-ChildItem -Path $crateDir -File -ErrorAction SilentlyContinue | Where-Object {
            $_.Name -match '^(LICENSE|LICENCE|COPYING|COPYRIGHT|OFL)' -and $_.Extension -notin @('.rs', '.toml', '.ttf', '.otf', '.woff2')
        })
        $fontsDir = Join-Path $crateDir "fonts"
        if (Test-Path $fontsDir) {
            $licFiles += @(Get-ChildItem -Path $fontsDir -File -ErrorAction SilentlyContinue | Where-Object {
                $_.Name -match '(LICENSE|LICENCE|OFL|Ubuntu)' -and $_.Extension -in @('', '.txt', '.md')
            })
        }
        $licFiles = $licFiles | Sort-Object FullName -Unique
        foreach ($lf in $licFiles) {
            [void]$sb.AppendLine("")
            [void]$sb.AppendLine("--- $($lf.Name) ---")
            $txt = Get-Content -Path $lf.FullName -Raw -Encoding UTF8 -ErrorAction SilentlyContinue
            if ($txt) {
                [void]$sb.AppendLine($txt.TrimEnd())
            }
        }
    }
    if ($pkg.license -match 'Ubuntu-font-1\.0') {
        $ubuntuLic = Join-Path $PSScriptRoot "Ubuntu-font-1.0.txt"
        if (Test-Path $ubuntuLic) {
            [void]$sb.AppendLine("")
            [void]$sb.AppendLine("--- Ubuntu-font-1.0.txt ---")
            $txt = Get-Content -Path $ubuntuLic -Raw -Encoding UTF8 -ErrorAction SilentlyContinue
            if ($txt) {
                [void]$sb.AppendLine($txt.TrimEnd())
            }
        }
    }
    [void]$sb.AppendLine("")
}

[System.IO.File]::WriteAllText($OutputPath, $sb.ToString(), [System.Text.UTF8Encoding]::new($false))
Write-Host "Generated $OutputPath ($($thirdParty.Count) crates)"