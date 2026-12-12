& {
    $ErrorActionPreference = 'Stop'
    $stage = $env:RMS_UPDATE_STAGING
    $studio = $env:RMS_UPDATE_STUDIO_EXE
    $sdk = [IO.Path]::GetDirectoryName($studio)
    $ready = $false
    $changed = @()
    $lock = $null

    function Get-ReleaseAsset($repository, $tag, $name, $destination) {
        if ($tag -notmatch '^\d+\.\d+\.\d+$') { throw "Invalid release version: $tag" }
        $headers = @{ Accept = 'application/vnd.github+json' }
        $api = "https://api.github.com/repos/rxzz0/$repository/releases/tags/v$tag"
        $release = Invoke-RestMethod -Uri $api -Headers $headers -TimeoutSec 20
        $asset = @($release.assets | Where-Object { $_.name -ceq $name })
        $url = "https://github.com/rxzz0/$repository/releases/download/v$tag/$name"
        if ($asset.Count -ne 1 -or $asset[0].browser_download_url -cne $url -or
            $asset[0].digest -notmatch '^sha256:([a-fA-F0-9]{64})$') {
            throw "Release v$tag is missing a verifiable $name."
        }
        $expectedHash = $Matches[1]
        Invoke-WebRequest -Uri $url -UseBasicParsing -OutFile $destination -TimeoutSec 180
        $file = Get-Item -LiteralPath $destination
        $sha256 = [Security.Cryptography.SHA256]::Create()
        $stream = [IO.File]::OpenRead($destination)
        try {
            $digest = [BitConverter]::ToString($sha256.ComputeHash($stream)).Replace('-', '')
        } finally {
            $stream.Dispose()
            $sha256.Dispose()
        }
        if ($file.Length -ne $asset[0].size -or $digest -ne $expectedHash) {
            throw "The download for $name did not match its release checksum."
        }
    }

    try {
        $lock = [IO.FileStream]::new(
            (Join-Path $sdk '.rust-update.lock'), [IO.FileMode]::OpenOrCreate,
            [IO.FileAccess]::Write, [IO.FileShare]::None, 1, [IO.FileOptions]::DeleteOnClose
        )
        $parentProcess = Get-Process -Id ([int]$env:RMS_UPDATE_PARENT)
        $files = @(
            @{ Repo = 'RustModStudio'; Tag = $env:RMS_UPDATE_STUDIO_TAG; Name = 'RustModStudio.exe'; Target = $studio }
            @{ Repo = 'BinaryAssetBuilder-Red-Alert-3'; Tag = $env:RMS_UPDATE_COMPILER_TAG; Name = 'BinaryAssetBuilderRA3.exe'; Target = (Join-Path $sdk 'Tools\BinaryAssetBuilderRA3.exe') }
        ) | Where-Object { $_.Tag }
        foreach ($file in $files) {
            $file.Download = Join-Path $stage $file.Name
            $file.Backup = Join-Path $stage ($file.Name + '.previous')
            Get-ReleaseAsset $file.Repo $file.Tag $file.Name $file.Download
        }
        [IO.File]::WriteAllText((Join-Path $stage 'ready'), '')
        $ready = $true
        $parentProcess.WaitForExit()

        foreach ($file in $files) {
            [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($file.Target)) | Out-Null
            if ([IO.File]::Exists($file.Target)) {
                [IO.File]::Move($file.Target, $file.Backup)
            }
            $changed += $file
            [IO.File]::Move($file.Download, $file.Target)
            $file.Installed = $true
        }
        Start-Process -FilePath $studio -WorkingDirectory $sdk
    } catch {
        $message = $_.Exception.Message
        if (!$ready) {
            [Console]::Error.WriteLine($message)
            exit 1
        }
        [array]::Reverse($changed)
        $restoreFailed = $false
        foreach ($file in $changed) {
            try {
                if ($file.Installed) { [IO.File]::Delete($file.Target) }
                if ([IO.File]::Exists($file.Backup)) {
                    [IO.File]::Move($file.Backup, $file.Target)
                }
            } catch {
                $restoreFailed = $true
                $message += "`nRecovery files: $stage`n$($_.Exception.Message)"
            }
        }
        $shell = New-Object -ComObject WScript.Shell
        $shell.Popup($message, 0, 'Rust Mod Studio update failed', 16) | Out-Null
        if ($restoreFailed) { exit 1 }
    } finally {
        if ($lock) { $lock.Dispose() }
    }

    foreach ($file in $files) {
        [IO.File]::Delete($file.Backup)
        [IO.File]::Delete($file.Download)
    }
    [IO.File]::Delete((Join-Path $stage 'ready'))
    # The stderr handle remains open until the host exits.
    Remove-Item -LiteralPath (Join-Path $stage 'error.txt') -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $stage -ErrorAction SilentlyContinue
    exit 0
}
