# Build the portable package and, with -Installer, a per-user Windows installer.
[CmdletBinding()]
param(
    [switch]$Offline,
    [switch]$Installer,
    [string]$MakeNsis
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path

function Get-NsisCompiler {
    if ($MakeNsis) { return (Resolve-Path -LiteralPath $MakeNsis).Path }
    $compiler = Get-Command makensis.exe -CommandType Application -ErrorAction SilentlyContinue
    if ($compiler) { return $compiler.Source }
    $installed = "${env:ProgramFiles(x86)}\NSIS\makensis.exe"
    if (Test-Path -LiteralPath $installed) { return $installed }

    # Cache the official portable compiler locally without a machine-wide install.
    $tools = Join-Path $root 'target/installer-tools'
    $archive = Join-Path $tools 'nsis-3.13.zip'
    $checksum = 'BA63DFFC4410EE89193E1CB5A41989991BD77C61068DA17E3156D136B7B0B3D8'
    if (-not (Test-Path -LiteralPath $archive) -or (Get-FileHash -LiteralPath $archive).Hash -ne $checksum) {
        if ($Offline) { throw 'Missing or invalid NSIS cache. Specify -MakeNsis or run once without -Offline.' }
        New-Item -ItemType Directory -Force -Path $tools | Out-Null
        $url = 'https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13.zip'
        curl.exe --fail --location --silent --show-error --retry 2 --max-time 120 --output $archive $url
        if ($LASTEXITCODE -or (Get-FileHash -Algorithm SHA256 -LiteralPath $archive).Hash -ne $checksum) {
            throw 'Could not verify the NSIS download. Specify a local compiler with -MakeNsis.'
        }
    }
    Expand-Archive -LiteralPath $archive -DestinationPath $tools -Force
    return (Join-Path $tools 'nsis-3.13/makensis.exe')
}

if ($Installer) { $compiler = Get-NsisCompiler }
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
    Copy-Item -LiteralPath "$($metadata.target_directory)/release/LexoraPDF.exe","$pdf/pdfium.dll","$PSScriptRoot/NOTICE.md",'LICENSE' -Destination $out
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
    $pdfLicenses = Get-ChildItem -File -LiteralPath "$pdf/licenses" | Sort-Object Name
    $pdfLicenses | Copy-Item -Destination "$out/licenses/pdfium"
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

    # Use the same explicit file list for ZIP, installation and uninstallation.
    # Never distribute extra documents or old files left in the portable directory.
    $files = @(
        'LexoraPDF.exe', 'pdfium.dll', 'example.pdf', 'LICENSE', 'NOTICE.md',
        'licenses\LICENSE-LUCIDE', 'licenses\rust.txt', 'licenses\pdfium\version.json'
    )
    $files += $pdfLicenses | ForEach-Object { "licenses\pdfium\$($_.Name)" }
    $zip = Join-Path $root 'dist/LexoraPDF-x64.zip'
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipArchive]::new([IO.File]::Create($zip), [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($file in $files) {
            $entry = 'LexoraPDF-x64/' + $file.Replace('\', '/')
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, "$out/$file", $entry)
        }
    } finally {
        $archive.Dispose()
    }
    $outputs = @("$out/LexoraPDF.exe", $zip)
    if ($Installer) {
        $manifest = Join-Path $metadata.target_directory 'LexoraPDF-files.nsh'
        $lines = foreach ($file in $files) {
            if ($file -notmatch '^[a-zA-Z0-9_.\\-]+$') { throw "Unsupported package filename: $file" }
            '!insertmacro ${Action} "' + $file + '"'
        }
        [IO.File]::WriteAllLines($manifest, [string[]]$lines)
        $version = "$($info.ProductMajorPart).$($info.ProductMinorPart).$($info.ProductBuildPart).0"
        & $compiler /V2 /WX /INPUTCHARSET UTF8 "/DVERSION=$($info.ProductVersion)" "/DVERSION_NUM=$version" `
            "/DMANIFEST=$manifest" "$PSScriptRoot/installer.nsi"
        if ($LASTEXITCODE) { throw 'Installer build failed.' }
        $outputs += Join-Path $root 'dist/LexoraPDF-x64-Setup.exe'
    }
    Get-Item -LiteralPath $outputs | Select-Object FullName,Length
} finally {
    $env:CARGO_HOME = $oldCargo
    Pop-Location
}
