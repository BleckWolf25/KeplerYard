$ErrorActionPreference = "Stop"

if ($env:OS -ne "Windows_NT") {
    throw "Run this packaging script on Windows with the x86_64-pc-windows-msvc Rust target installed."
}

$repositoryRoot = Split-Path -Parent $PSScriptRoot
$target = "x86_64-pc-windows-msvc"
Push-Location $repositoryRoot
try {
    $metadataJson = & cargo metadata --format-version 1 --no-deps --locked
    if ($LASTEXITCODE -ne 0) {
        throw "cargo metadata failed."
    }
    $appPackage = ($metadataJson | ConvertFrom-Json).packages | Where-Object name -eq "app" | Select-Object -First 1
    if ($null -eq $appPackage) {
        throw "Could not find the app package in Cargo metadata."
    }

    & cargo build --locked --release --target $target -p app
    if ($LASTEXITCODE -ne 0) {
        throw "The Windows release build failed."
    }
} finally {
    Pop-Location
}

$executable = Join-Path $repositoryRoot "target\$target\release\KeplerYard.exe"
if (-not (Test-Path -LiteralPath $executable -PathType Leaf)) {
    throw "The release executable was not created: $executable"
}

$stagingRoot = Join-Path ([System.IO.Path]::GetTempPath()) "KeplerYard-package-$([guid]::NewGuid().ToString('N'))"
$stagingAssets = Join-Path $stagingRoot "assets"
$outputDirectory = Join-Path $repositoryRoot "dist"
$archive = Join-Path $outputDirectory "KeplerYard-$($appPackage.version)-windows-x86_64.zip"

try {
    New-Item -ItemType Directory -Path $stagingAssets -Force | Out-Null
    Copy-Item -LiteralPath $executable -Destination $stagingRoot
    Copy-Item -Path (Join-Path $repositoryRoot "crates\app\assets\*") -Destination $stagingAssets -Recurse
    Copy-Item -LiteralPath (Join-Path $repositoryRoot "README.md") -Destination $stagingRoot
    Copy-Item -LiteralPath (Join-Path $repositoryRoot "LICENSE") -Destination $stagingRoot
    New-Item -ItemType Directory -Path $outputDirectory -Force | Out-Null
    if (Test-Path -LiteralPath $archive) {
        Remove-Item -LiteralPath $archive -Force
    }
    Compress-Archive -Path (Join-Path $stagingRoot "*") -DestinationPath $archive
} finally {
    if (Test-Path -LiteralPath $stagingRoot) {
        Remove-Item -LiteralPath $stagingRoot -Recurse -Force
    }
}

Write-Output "Created $archive"
