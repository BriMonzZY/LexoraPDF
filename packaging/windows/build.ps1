# Build the portable LexoraPDF package from the locked Rust graph.
[CmdletBinding()]
param([switch]$Offline)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$oldCargo = $env:CARGO_HOME
Push-Location -LiteralPath $root
try {
    if (Test-Path -LiteralPath '.cargo-cache/registry') {
        $env:CARGO_HOME = Join-Path $root '.cargo-cache'
    }
    $pdf = Join-Path $PSScriptRoot 'pdfium-x64'
    $hash = 'E66BD5AEFC2829F12EF41227F83A6EC6D60673EC77EF64153A05E7FFBAE9072E'
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath "$pdf/pdfium.dll").Hash -ne $hash) {
        throw 'Unexpected PDFium binary. Check the version and checksum in NOTICE.md.'
    }
    $flags = @('--locked')
    if ($Offline) { $flags += '--offline' }
    cargo build --release --bin LexoraPDF @flags
    if ($LASTEXITCODE) { throw 'Release build failed.' }

    $metadata = cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-msvc @flags | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Could not read Cargo metadata.' }

    $out = Join-Path $root 'dist/LexoraPDF-x64'
    New-Item -ItemType Directory -Force -Path "$out/licenses/pdfium" | Out-Null
    Copy-Item -LiteralPath "$($metadata.target_directory)/release/LexoraPDF.exe","$pdf/pdfium.dll","$PSScriptRoot/NOTICE.md" -Destination $out
    # Notify Windows Explorer to refresh the icon when overwriting LexoraPDF.exe in place.
    try {
        if (-not ('LexoraShellNotify' -as [type])) {
            Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class LexoraShellNotify { [DllImport("shell32.dll", CharSet = CharSet.Unicode)] public static extern void SHChangeNotify(int wEventId, uint uFlags, string dwItem1, IntPtr dwItem2); }'
        }
        $exeOut = (Resolve-Path -LiteralPath "$out/LexoraPDF.exe").Path
        [LexoraShellNotify]::SHChangeNotify(0x00002000, 0x0005, $exeOut, [IntPtr]::Zero)
        [LexoraShellNotify]::SHChangeNotify(0x08000000, 0x0000, $null, [IntPtr]::Zero)
    } catch {
        # Non-fatal in headless environments without a shell.
    }
    $info = (Get-Item -LiteralPath "$out/LexoraPDF.exe").VersionInfo
    if ($info.ProductName -cne 'LexoraPDF' -or $info.FileDescription -cne 'LexoraPDF' -or
        $info.InternalName -cne 'LexoraPDF' -or $info.OriginalFilename -cne 'LexoraPDF.exe') {
        throw 'Unexpected LexoraPDF executable metadata.'
    }
    Copy-Item -LiteralPath "$pdf/version.json" -Destination "$out/licenses/pdfium"
    Copy-Item -LiteralPath "$PSScriptRoot/LICENSE-LUCIDE" -Destination "$out/licenses"
    Get-ChildItem -File -LiteralPath "$pdf/licenses" | Copy-Item -Destination "$out/licenses/pdfium"
    Copy-Item -LiteralPath 'tests/fixtures/bookmarks.pdf' -Destination "$out/example.pdf"
    if ((Get-FileHash -LiteralPath "$out/pdfium.dll").Hash -ne $hash) { throw 'PDFium copy failed.' }

    # Include the dependency inventory, and license files shipped with the crates.
    $credits = [System.Text.StringBuilder]::new()
    $seen = @{}
    foreach ($pkg in ($metadata.packages | Sort-Object name,version)) {
        if (-not $pkg.source) { continue }
        [void]$credits.AppendLine("$($pkg.name) $($pkg.version)    $($pkg.license)    $($pkg.repository)")
        $crate = Split-Path -Parent $pkg.manifest_path
        $files = Get-ChildItem -LiteralPath $crate -File | Where-Object Name -Match '^(LICENSE|LICENCE|COPYING|NOTICE|COPYRIGHT)'
        foreach ($file in $files) {
            $key = (Get-FileHash -LiteralPath $file.FullName).Hash
            if ($seen.ContainsKey($key)) {
                [void]$credits.AppendLine("  $($file.Name) = $($seen[$key])")
            } else {
                $seen[$key] = "$($pkg.name) $($pkg.version) $($file.Name)"
                [void]$credits.AppendLine($file.Name)
                [void]$credits.AppendLine([IO.File]::ReadAllText($file.FullName))
            }
        }
        [void]$credits.AppendLine()
    }
    [IO.File]::WriteAllText("$out/licenses/rust.txt",$credits.ToString())
    $zip = Join-Path $root 'dist/LexoraPDF-x64.zip'
    Compress-Archive -LiteralPath $out -DestinationPath $zip -Force
    Get-Item -LiteralPath "$out/LexoraPDF.exe",$zip | Select-Object FullName,Length
} finally {
    $env:CARGO_HOME = $oldCargo
    Pop-Location
}
