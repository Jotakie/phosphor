# Builds Phosphor for release, with no trace of the build machine inside.
#
# Rust embeds the source paths of dependencies (for error messages), and those
# live under your user folder, e.g. C:\Users\<you>\.cargo\registry\...
# This script remaps those paths at build time, checks the result, and
# packs a zip into dist\.
#
#   .\scripts\release.ps1

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME ".cargo" }
$rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $HOME ".rustup" }

# CARGO_ENCODED_RUSTFLAGS takes one flag per 0x1F separator, so paths with spaces work.
# When several prefixes match, rustc uses the LAST one, so go from general to specific.
$flags = @(
    "--remap-path-prefix=$HOME=~",
    "--remap-path-prefix=$rustupHome=rustup",
    "--remap-path-prefix=$cargoHome=cargo",
    "--remap-path-prefix=$root=phosphor"
)
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
Write-Host "Building (paths remapped)..."
cargo build --release --bins
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
Remove-Item Env:CARGO_ENCODED_RUSTFLAGS

# Make sure nothing about this machine slipped through.
$needles = @($HOME, $root, $env:USERNAME, $env:COMPUTERNAME) | Where-Object { $_ -and $_.Length -ge 3 }
$exes = "phosphor.exe", "phosphor-engine.exe"
foreach ($exe in $exes) {
    $text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$root\target\release\$exe"))
    foreach ($n in $needles) {
        if ($text.IndexOf($n, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            throw "$exe still contains '$n'. Not packaging."
        }
    }
    # A path that only got the generic "~" remap still reveals folder names (e.g. ~\Desktop\...).
    $leftover = [regex]::Match($text, '~\\[\w .-]{2,}\\[\w .-]{2,}')
    if ($leftover.Success) {
        throw "$exe still contains a home-folder path: $($leftover.Value)"
    }
}
Write-Host "Checked: no user name, user folder or computer name inside the programs."

# Package.
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches.Groups[1].Value
New-Item -ItemType Directory -Force -Path dist | Out-Null
$zip = "dist\phosphor-$version-windows-x64.zip"
$files = ($exes | ForEach-Object { "target\release\$_" }) + "README.md", "LICENSE", "CHANGELOG.md"
Compress-Archive -Path $files -DestinationPath $zip -Force
Write-Host "Done: $zip"
