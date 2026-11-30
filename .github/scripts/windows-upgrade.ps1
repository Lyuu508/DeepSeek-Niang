param([Parameter(Mandatory)][string]$CandidateRoot)
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_ACTIONS -ne 'true') {
    throw 'The Windows upgrade test requires a disposable GitHub runner'
}
$Evidence = Join-Path $env:RUNNER_TEMP 'windows-upgrade-evidence'
$Install = Join-Path $env:RUNNER_TEMP 'DeepSeek娘 本机升级测试'
$Database = Join-Path $env:APPDATA 'io.local.deepseekcompanion\companion.sqlite3'
$Fixture = Join-Path $env:RUNNER_TEMP 'deepseek-upgrade-fixture.json'
New-Item -ItemType Directory -Force $Evidence | Out-Null
if (Test-Path -LiteralPath $Database) { throw 'Cannot seed an existing profile' }

$Build = Get-Content -Raw -LiteralPath (Join-Path $CandidateRoot 'windows-build.json') | ConvertFrom-Json
$Policy = Get-Content -Raw VERSION.json | ConvertFrom-Json
$History = Get-Content -Raw VERSION_HISTORY.json | ConvertFrom-Json
$Prior = @($History.releases | Where-Object { $_.distribution -eq 'upgrade' -and $_.androidVersionCode -lt $Policy.androidVersionCode })[-1]
if (-not $Prior -or -not $Prior.windowsSha256) { throw 'Missing published predecessor in release ledger' }
if ($Build.source_commit -ne (git rev-parse HEAD) -or $Build.version -ne $Policy.version) {
    throw 'Candidate uses a different source or version'
}
$Previous = Join-Path $env:RUNNER_TEMP "DeepSeek-Niang_$($Prior.version)_windows-x64-setup.exe"
$Next = Join-Path $CandidateRoot "DeepSeek-Niang_$($Policy.version)_windows-x64-setup.exe"
$Url = "https://github.com/Lyuu508/DeepSeek-Niang/releases/download/v$($Prior.version)/DeepSeek-Niang_$($Prior.version)_windows-x64-setup.exe"
curl.exe --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --retry 3 $Url --output $Previous
if ($LASTEXITCODE -ne 0 -or (Get-FileHash -LiteralPath $Previous).Hash.ToLowerInvariant() -ne $Prior.windowsSha256) {
    throw 'Published Windows predecessor did not match the release ledger'
}
if ((Get-FileHash -LiteralPath $Next).Hash.ToLowerInvariant() -ne $Build.sha256) {
    throw 'Candidate installer mismatch'
}

function Install-AndLaunch([string]$Package, [string]$Version) {
    $Setup = Start-Process -FilePath $Package -ArgumentList @('/S', "/D=$Install") -PassThru
    if (-not $Setup.WaitForExit(180000)) {
        Stop-Process -Id $Setup.Id -Force
        throw 'Installer timed out'
    }
    if ($Setup.ExitCode -notin @(0, 3010)) { throw "Installer failed with exit code $($Setup.ExitCode)" }
    $Program = Join-Path $Install 'companion-app.exe'
    $InstalledVersion = (Get-Item -LiteralPath $Program).VersionInfo.ProductVersion
    if ($InstalledVersion -notmatch ('^' + [regex]::Escape($Version) + '(?:\.0)?$')) {
        throw 'Installed application version differs'
    }
    $App = Start-Process -FilePath $Program -PassThru
    try {
        for ($Attempt = 0; $Attempt -lt 60; $Attempt++) {
            $App.Refresh()
            if ($App.HasExited) { throw 'Native client exited unexpectedly' }
            if ($App.MainWindowHandle -ne 0 -and (Test-Path -LiteralPath $Database)) {
                return
            }
            Start-Sleep -Milliseconds 600
        }
        throw 'The native window or database did not appear'
    } finally {
        if (-not $App.HasExited -and -not ($App.CloseMainWindow() -and $App.WaitForExit(5000))) {
            Stop-Process -Id $App.Id -Force
            $App.WaitForExit(5000) | Out-Null
        }
    }
}

Install-AndLaunch $Previous $Prior.version
python tests/upgrade_database.py seed $Database $Fixture
if ($LASTEXITCODE -ne 0) { throw 'Could not seed the stopped predecessor profile' }
Install-AndLaunch $Next $Policy.version
python tests/upgrade_database.py verify $Database $Fixture
if ($LASTEXITCODE -ne 0) { throw 'Existing records did not survive Windows upgrade' }
@{
    source_commit = $Build.source_commit
    windows_sha256 = $Build.sha256
    prior_version = $Prior.version
    version = $Policy.version
    hosted_windows = $true
    launched_after_upgrade = $true
    upgrade_installed = $true
    unicode_install_directory = $true
    saved_profile_chat_memory_diary_verified = $true
    schema_before = 12
    schema_after = 12
    authenticode_status = (Get-AuthenticodeSignature -LiteralPath $Next).Status.ToString()
} | ConvertTo-Json | Set-Content -Encoding utf8 (Join-Path $Evidence 'WINDOWS-UPGRADE.json')
