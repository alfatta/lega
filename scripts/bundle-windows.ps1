# Builds dist\Lega.exe and dist\Lega-<version>-windows-<arch>.zip.
#
# Requires (on Windows):
# - Rust with the MSVC toolchain (the rustup default on Windows).
# - Visual Studio Build Tools with the "Desktop development with C++"
#   workload. It provides the MSVC linker plus the Windows SDK, whose rc.exe
#   embeds the icon and whose fxc.exe compiles GPUI's shaders. If fxc.exe is
#   not found automatically, set GPUI_FXC_PATH to its full path.
#
# Run from any folder:  powershell -ExecutionPolicy Bypass -File scripts\bundle-windows.ps1
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' |
    Select-Object -First 1).Matches[0].Groups[1].Value
$arch = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "arm64" } else { "x86_64" }
$dist = "dist"
$exe = Join-Path $dist "Lega.exe"
$zip = Join-Path $dist "Lega-$version-windows-$arch.zip"

Write-Host "==> Build release $version ($arch)"
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

Write-Host "==> Packaging $zip"
New-Item -ItemType Directory -Force -Path $dist | Out-Null
Copy-Item "target\release\lega.exe" $exe -Force
if (Test-Path $zip) { Remove-Item $zip }
# Apache-2.0 asks for the license and notice to travel with the binary.
Compress-Archive -Path $exe, "LICENSE", "NOTICE" -DestinationPath $zip

Write-Host "==> Done"
Get-Item $exe, $zip | Format-Table Name, @{ Label = "Size (MB)"; Expression = { "{0:N1}" -f ($_.Length / 1MB) } }
