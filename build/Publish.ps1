#requires -Version 7.0
# Build and verify packages only. No installation, updates, or publication.
[CmdletBinding()]
param(
    [switch]$SkipTests,
    [switch]$SkipBuild,
    [switch]$SkipMsi,
    [string]$BinaryPath,
    [string]$WixPath = 'wix.exe',
    [string]$OutputDir = (Join-Path $PSScriptRoot '..\dist')
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or ![Environment]::Is64BitProcess) { throw 'Run the packager from 64-bit PowerShell 7 on Windows.' }

function Assert-PortableZip([string]$Path, [string]$Payload, [string[]]$Names) {
    $zip = [IO.Compression.ZipFile]::OpenRead($Path)
    try {
        if ($zip.Entries.Count -ne ($Names.Count + 1) -or !$zip.GetEntry('data/')) {
            throw 'Unexpected portable archive contents.'
        }
        foreach ($name in $Names) {
            $entry = $zip.GetEntry($name)
            if (!$entry -or !$entry.Length) { throw "Empty or missing ZIP entry $name" }
            $stream = $entry.Open()
            try {
                $expected = (Get-FileHash -LiteralPath (Join-Path $Payload $name) -Algorithm SHA256).Hash
                if ((Get-FileHash -InputStream $stream -Algorithm SHA256).Hash -ne $expected) {
                    throw "ZIP hash mismatch for $name"
                }
            } finally { $stream.Dispose() }
        }
    } finally { $zip.Dispose() }
}

# OpenDatabase with mode zero only reads the MSI tables. It never runs the package.
function Assert-RedGitMsi([string]$Path, [string]$Version, [long]$ExeSize) {
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $db = $installer.GetType().InvokeMember('OpenDatabase', 'InvokeMethod', $null, $installer, @($Path, 0))
    try {
        $checks = @{
            "SELECT Value FROM Property WHERE Property='ProductName'" = 'RedGit Rust'
            "SELECT Value FROM Property WHERE Property='ProductVersion'" = $Version
            "SELECT Value FROM Property WHERE Property='UpgradeCode'" = '{E69D458D-41C4-4E12-A881-96CBFE874C09}'
            "SELECT Value FROM Property WHERE Property='ALLUSERS'" = ''
            "SELECT UpgradeCode FROM Upgrade WHERE ActionProperty='WIX_UPGRADE_DETECTED'" = '{E69D458D-41C4-4E12-A881-96CBFE874C09}'
            "SELECT DefaultDir FROM Directory WHERE Directory='INSTALLFOLDER'" = 'RedGit Rust'
            "SELECT Name FROM Shortcut WHERE Shortcut='RedGitRustStart'" = 'RedGit Rust'
            "SELECT Target FROM Shortcut WHERE Shortcut='RedGitRustStart'" = '[#RedGitExe]'
            "SELECT Root FROM Registry WHERE Name='InstallDir'" = '1'
            "SELECT Value FROM Registry WHERE Name='InstallDir'" = '[INSTALLFOLDER]'
            "SELECT FileSize FROM File WHERE File='RedGitExe'" = [string]$ExeSize
        }
        foreach ($sql in $checks.Keys) {
            $view = $db.GetType().InvokeMember('OpenView', 'InvokeMethod', $null, $db, @($sql))
            try {
                $null = $view.GetType().InvokeMember('Execute', 'InvokeMethod', $null, $view, $null)
                $record = $view.GetType().InvokeMember('Fetch', 'InvokeMethod', $null, $view, $null)
                $value = ''
                if ($record) {
                    $value = $record.GetType().InvokeMember('StringData', 'GetProperty', $null, $record, @(1))
                    $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($record)
                }
                # MSI stores directory and shortcut names as short|long.
                if ($value -like '*|*') { $value = ($value -split '\|', 2)[1] }
                if ($value -ne $checks[$sql]) { throw "Unexpected MSI value '$value' for $sql" }
            } finally {
                $null = $view.GetType().InvokeMember('Close', 'InvokeMethod', $null, $view, $null)
                $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($view)
            }
        }
    } finally {
        $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($db)
        $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($installer)
    }
}

$destination = [IO.Path]::GetFullPath($OutputDir, $PWD.Path)
if (!$SkipMsi) {
    $wix = (Get-Command $WixPath -CommandType Application -ErrorAction SilentlyContinue).Source
    if (!$wix) { throw 'Specify -WixPath pointing to WiX 5, or use -SkipMsi for the portable ZIP only.' }
}
Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    git.exe --version
    if ($LASTEXITCODE) { throw 'Git for Windows is required.' }
    if (!$SkipTests) {
        cargo test --locked --release --target x86_64-pc-windows-msvc
        if ($LASTEXITCODE) { throw 'Rust tests failed.' }
    }
    if ($BinaryPath -and !$SkipBuild) { throw 'Use -SkipBuild with -BinaryPath to package an existing build.' }
    if (!$BinaryPath) { $BinaryPath = 'target\x86_64-pc-windows-msvc\release\RedGit.exe' }
    if (!$SkipBuild) {
        cargo build --locked --release --target x86_64-pc-windows-msvc --bin RedGit
        if ($LASTEXITCODE) { throw 'Release build failed.' }
    }
    $manifest = Get-Content -LiteralPath Cargo.toml -Raw
    if ($manifest -notmatch '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)(?:-[^"]+)?"') {
        throw 'Expected a numeric Cargo package version.'
    }
    $version = $Matches[1]
    $release = (Get-Content -LiteralPath VERSION -Raw).Trim()
    if ($release -cnotmatch '^(\d+\.\d+\.\d+)(?:-[A-Za-z0-9]+(?:[.-][A-Za-z0-9]+)*)?$' -or $Matches[1] -ne $version) {
        throw 'VERSION must match the numeric Cargo version, optionally followed by a prerelease suffix.'
    }
    $outputFolder = New-Item -ItemType Directory -Path $destination -Force
    if ($outputFolder.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Choose a regular directory for packages.' }
    $stage = Join-Path $destination ('.stage-' + [Guid]::NewGuid().ToString('N'))
    $null = New-Item -ItemType Directory -Path $stage
    $names = @('RedGit.exe', 'LICENSE', 'README.md', 'THIRD-PARTY-NOTICES.txt')
    $zipName = 'RedGit-Rust-win-x64.zip'
    $msiName = 'RedGit-Rust-Setup-x64.msi'
    $hashName = 'SHA256SUMS.txt'
    try {
        Copy-Item -LiteralPath $BinaryPath,'LICENSE','README.md','THIRD-PARTY-NOTICES.txt' -Destination $stage
        $exe = Get-Item -LiteralPath (Join-Path $stage 'RedGit.exe')
        if ($exe.VersionInfo.ProductVersion -ne $version) { throw 'Cargo and executable versions differ. Rebuild before packaging.' }
        $reader = [IO.BinaryReader]::new($exe.OpenRead())
        try {
            $reader.BaseStream.Position = 0x3c
            $pe = $reader.ReadInt32()
            $reader.BaseStream.Position = $pe
            if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) {
                throw 'Expected a Windows x64 executable.'
            }
        } finally { $reader.Dispose() }
        $zipPath = Join-Path $stage $zipName
        $zip = [IO.Compression.ZipFile]::Open($zipPath, [IO.Compression.ZipArchiveMode]::Create)
        try {
            foreach ($name in $names) {
                $null = [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, (Join-Path $stage $name), $name)
            }
            # Portable profiles live beside the executable. Never copy actual user data.
            $null = $zip.CreateEntry('data/')
        } finally { $zip.Dispose() }
        Assert-PortableZip $zipPath $stage $names
        $packages = @($zipName)
        if (!$SkipMsi) {
            $msi = Join-Path $stage $msiName
            & $wix build build/RedGit.wxs -arch x64 -d "ProductVersion=$version" -d "Payload=$stage" -pdbtype none -o $msi
            if ($LASTEXITCODE -or !(Test-Path -LiteralPath $msi)) { throw 'WiX MSI build failed.' }
            Assert-RedGitMsi $msi $version $exe.Length
            $packages += $msiName
        }
        # Emit UTF-8 with LF so the release job and downloaded files can be
        # checked with sha256sum on other platforms without any conversion.
        $checksums = foreach ($name in ($packages | Sort-Object)) {
            $hash = (Get-FileHash -LiteralPath (Join-Path $stage $name) -Algorithm SHA256).Hash
            "$($hash.ToLowerInvariant())  $name"
        }
        [IO.File]::WriteAllText((Join-Path $stage $hashName), ($checksums -join [char]10) + [char]10)
        $packages += $hashName
        foreach ($name in $packages) {
            $final = Join-Path $destination $name
            [IO.File]::Move((Join-Path $stage $name), $final, $true)
            Get-FileHash -LiteralPath $final -Algorithm SHA256
        }
    } finally {
        # Only clean the files this invocation created in its private staging directory.
        foreach ($name in ($names + $zipName + $msiName + $hashName)) {
            $path = Join-Path $stage $name
            if (Test-Path -LiteralPath $path -PathType Leaf) { Remove-Item -LiteralPath $path -Force }
        }
        [IO.Directory]::Delete($stage, $false)
    }
} finally {
    Pop-Location
}
