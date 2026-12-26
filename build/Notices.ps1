# Rebuild after a Windows cargo build when changing dependencies.
$ErrorActionPreference='Stop'
$registry = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$src = Get-ChildItem -LiteralPath (Join-Path $registry 'registry\src') -Directory
$lines = cargo tree --offline --locked --target x86_64-pc-windows-msvc --prefix none --format '{p} {l}'
if ($LASTEXITCODE) {throw 'Build Windows dependencies first.'}
$notices = [ordered]@{}
$items = [System.Collections.Generic.List[string]]::new()
foreach($line in ($lines -replace ' \(\*\)$','' | Sort-Object -Unique)){
    if ($line -notmatch '^([A-Za-z0-9_-]+) v([^ ]+) (.+)$' -or $line.StartsWith('redgit ')){continue}
    $id = $Matches[1] + '-' + $Matches[2]
    $name = $Matches[1]
    $version = $Matches[2]
    $items.Add("$line  https://crates.io/crates/$name/$version")
    $dir = $src | ForEach-Object { Join-Path $_.FullName $id } | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (!$dir){throw "Missing manifest for $id"}
    $files = Get-ChildItem -LiteralPath $dir -File | Where-Object { $_.Name -match '^(LICEN[SC]E|NOTICE|COPYING|COPYRIGHT)' }
    if($name -eq 'epaint_default_fonts'){ $files = Get-ChildItem -Path $dir -File -Recurse -Filter '*.txt' }
    foreach($file in $files){
        $body = ((Get-Content -LiteralPath $file.FullName -Raw) -replace "[ \t]+\r?\n","`n").Trim()
        if($body.Length -lt 5){continue}
        if(!$notices.Contains($body)){$notices[$body] = [System.Collections.Generic.List[string]]::new()}
        $notices[$body].Add($id)
    }
}
$output = @(
    'RedGit Rust Preview / Windows x64'
    'Dependency versions and upstream license expressions'
    ''
    $items
    ''
    'The application icon is retained from RedGit 2026.26.2. See LICENSE.'
    'Bundled font notices and license files distributed with the crates follow.'
    'The Windows UI can read Segoe UI, Segoe MDL2 Assets and Consolas from the system.'
    'Be Vietnam Pro Regular and SemiBold from https://github.com/google/fonts/tree/main/ofl/bevietnampro'
    ((Get-Content -LiteralPath assets/fonts/OFL.txt -Raw) -replace "[ \t]+\r?\n","`n").Trim()
    ''
    foreach ($key in $notices.Keys) {
        '----------------------------------------------------------------'
        $notices[$key] -join ', '
        ''
        $key
        ''
    }
)
($output -join [Environment]::NewLine).TrimEnd() | Set-Content -Encoding utf8 -LiteralPath THIRD-PARTY-NOTICES.txt
