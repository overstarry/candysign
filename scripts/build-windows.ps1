param(
    [string]$Configuration = "Release",
    [switch]$SkipMsi,
    [string]$CertificatePath,
    [string]$CertificateStore = "",
    [string]$CertificateSubject,
    [string]$CertificatePassword,
    [string[]]$TimestampUrls = @("http://timestamp.digicert.com", "http://timestamp.sectigo.com"),
    [string]$TimestampUrl = "http://timestamp.digicert.com",
    [switch]$SkipSigning
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$manifest = Join-Path $root "desktop/Cargo.toml"
$version = Select-String -LiteralPath $manifest -Pattern '^version = "([^"]+)"' |
    Select-Object -First 1 |
    ForEach-Object { $_.Matches[0].Groups[1].Value }
if (-not $version -or (($version -split '\.').Count -ne 3)) {
    throw "desktop/Cargo.toml must define a three-part semantic version."
}

Push-Location $root
try {
    rustup toolchain install --no-self-update
    $buildMode = if ($Configuration -eq "Release") { "--release" } else { "" }
    cargo build --locked --manifest-path $manifest $buildMode
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

    $targetDir = if ($env:CARGO_TARGET_DIR) {
        $env:CARGO_TARGET_DIR
    } else {
        Join-Path $root "desktop/target"
    }
    $binaryDir = if ($Configuration -eq "Release") {
        Join-Path $targetDir "release"
    } else {
        Join-Path $targetDir "debug"
    }
    $binary = Join-Path $binaryDir "candysign-desktop.exe"
    if (-not (Test-Path -LiteralPath $binary)) { throw "Windows executable not found: $binary" }

    $windowsKits = Join-Path ${env:ProgramFiles(x86)} "Windows Kits\10\bin"
    $signTool = if (Test-Path -LiteralPath $windowsKits) {
        Get-ChildItem -LiteralPath $windowsKits `
        -Filter signtool.exe -Recurse -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName.Contains("\x64\") } |
        Sort-Object FullName -Descending |
        Select-Object -First 1
    }
    if (-not $signTool) { throw "Windows SDK signtool.exe is required to package releases." }

    function Invoke-Sign([string]$Path) {
        if ($SkipSigning) {
            Write-Host "Skipping signing: $Path"
            return
        }
        if ($CertificatePath) {
            if (-not $CertificatePassword) { throw "CertificatePassword is required for CertificatePath." }
            & $signTool.FullName sign /q /fd SHA256 /td SHA256 /tr $TimestampUrl /f $CertificatePath /p $CertificatePassword $Path
        } elseif ($CertificateStore -or $CertificateSubject) {
            $store = if ($CertificateStore) { $CertificateStore } else { "MY" }
            $subject = if ($CertificateSubject) { $CertificateSubject } else { "CandySign" }
            & $signTool.FullName sign /q /fd SHA256 /td SHA256 /tr $TimestampUrl /n $subject /s $store $Path
        } else {
            throw "Signing is enabled. Provide CertificatePath and CertificatePassword, or CertificateSubject/CertificateStore. Use SkipSigning for a portable-only local build."
        }
        if ($LASTEXITCODE -ne 0) {
            foreach ($fallbackTimestamp in $TimestampUrls) {
                if ($fallbackTimestamp -eq $TimestampUrl) { continue }
                Write-Host "Primary timestamp service failed; retrying with $fallbackTimestamp"
                if ($CertificatePath) {
                    & $signTool.FullName sign /q /fd SHA256 /td SHA256 /tr $fallbackTimestamp /f $CertificatePath /p $CertificatePassword $Path
                } else {
                    & $signTool.FullName sign /q /fd SHA256 /td SHA256 /tr $fallbackTimestamp /n $subject /s $store $Path
                }
                if ($LASTEXITCODE -eq 0) { break }
            }
        }
        if ($LASTEXITCODE -ne 0) { throw "signtool failed for $Path" }
        & $signTool.FullName verify /pa /all $Path
        if ($LASTEXITCODE -ne 0) { throw "signature verification failed for $Path" }
    }

    & $binary --help | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "CLI smoke test failed" }
    Invoke-Sign $binary

    $dist = Join-Path $root "dist"
    New-Item -ItemType Directory -Force -Path $dist | Out-Null
    $package = Join-Path $dist "CandySign-$version-x64"
    $archive = "$package.zip"
    if (Test-Path -LiteralPath $package) {
        Remove-Item -LiteralPath $package -Recurse -Force
    }
    New-Item -ItemType Directory -Path $package | Out-Null
    Copy-Item -LiteralPath $binary -Destination (Join-Path $package "CandySign.exe")
    Copy-Item -LiteralPath (Join-Path $root "README.md") -Destination $package

    Compress-Archive -Path (Join-Path $package "*") -DestinationPath $archive -Force
    $artifacts = @($archive)
    if (-not $SkipMsi) {
        if (-not (Get-Command cargo-wix -ErrorAction SilentlyContinue)) {
            throw "cargo-wix is required. Install it with: cargo install cargo-wix --locked"
        }
        $wixBin = Join-Path ${env:ProgramFiles(x86)} "WiX Toolset v3.11\bin"
        if (-not (Test-Path -LiteralPath (Join-Path $wixBin "candle.exe"))) {
            throw "WiX Toolset v3.11 is required to build the MSI."
        }
        Push-Location (Join-Path $root "desktop")
        try {
            cargo wix --no-build --bin-path $wixBin --nocapture
            if ($LASTEXITCODE -ne 0) { throw "cargo wix failed" }
        } finally {
            Pop-Location
        }
        $msi = Join-Path $targetDir "wix/candysign-desktop-$version-x86_64.msi"
        if (-not (Test-Path -LiteralPath $msi)) { throw "MSI not found: $msi" }
        $publishedMsi = Join-Path $dist "CandySign-$version-x64.msi"
        Copy-Item -LiteralPath $msi -Destination $publishedMsi -Force
        Invoke-Sign $publishedMsi
        $artifacts += $publishedMsi
    }
    foreach ($artifact in $artifacts) {
        $hash = Get-FileHash -LiteralPath $artifact -Algorithm SHA256
        "$($hash.Hash.ToLower())  $((Get-Item -LiteralPath $artifact).Name)" |
            Set-Content -LiteralPath "$artifact.sha256" -Encoding ascii
        Write-Host $artifact
    }
    $manifest = Join-Path $dist "windows-signing-manifest.json"
    $artifactManifest = @($artifacts | ForEach-Object {
        $item = Get-FileHash -LiteralPath $_ -Algorithm SHA256
        [ordered]@{
            path = (Get-Item -LiteralPath $_).Name
            sha256 = $item.Hash.ToLower()
            signature_verified = -not $SkipSigning
        }
    })
    $manifestData = @{
        version = $version
        timestamp_url = $TimestampUrl
        signed = -not $SkipSigning
        artifacts = $artifactManifest
    }
    $manifestData | ConvertTo-Json -Depth 3 |
        Set-Content -LiteralPath $manifest -Encoding utf8
    Write-Host $manifest
} finally {
    Pop-Location
}
