param(
    [string]$BinaryPath = "target\release\veil.exe",
    [string]$OutDir = "dist",
    [string]$Version = "",
    [string]$IdentityName = "MiguelPadrino.VeilLiveWallpaper",
    [string]$Publisher = "CN=CCE6967C-F9D4-4823-9D40-F3AA51C09A1D",
    [string]$PublisherDisplayName = "Miguel Padrino",
    [ValidateSet("x64", "x86", "arm64")]
    [string]$Arch = "x64",
    [switch]$SelfSign
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $repoRoot
try {
    $resolvedBin = if ([System.IO.Path]::IsPathRooted($BinaryPath)) {
        $BinaryPath
    } else {
        Join-Path $repoRoot $BinaryPath
    }
    if (-not (Test-Path $resolvedBin)) {
        throw "Binary not found at '$resolvedBin'. Run 'cargo build --release' first."
    }

    if ([string]::IsNullOrWhiteSpace($Version)) {
        $cargoToml = Get-Content (Join-Path $repoRoot "Cargo.toml") -Raw
        if ($cargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
            $core = $Matches[1].Split('-')[0]
            $parts = $core.Split('.')
            if ($parts.Count -eq 3) {
                $Version = "$core.0"
            } elseif ($parts.Count -eq 4) {
                $Version = $core
            } else {
                throw "Unsupported Cargo.toml version format: '$($Matches[1])'"
            }
        } else {
            throw "Could not parse package version from Cargo.toml"
        }
    }

    function Find-SdkTool([string]$ToolName) {
        $inPath = Get-Command $ToolName -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Source
        if ($inPath) { return $inPath }

        $kitsBin = "C:\Program Files (x86)\Windows Kits\10\bin"
        if (Test-Path $kitsBin) {
            $match = Get-ChildItem $kitsBin -Directory |
                ForEach-Object {
                    $ver = [version]::new(0, 0)
                    $parsed = [version]::TryParse($_.Name, [ref]$ver)
                    [pscustomobject]@{ Dir = $_; Parsed = $parsed; Ver = $ver }
                } |
                Where-Object { $_.Parsed } |
                Sort-Object Ver -Descending |
                ForEach-Object { Join-Path $_.Dir.FullName "x64\$ToolName" } |
                Where-Object { Test-Path $_ } |
                Select-Object -First 1
            if ($match) { return $match }
        }
        throw "Windows SDK tool '$ToolName' not found."
    }

    $makepri = Find-SdkTool "makepri.exe"
    $makeappx = Find-SdkTool "makeappx.exe"

    $resolvedOut = if ([System.IO.Path]::IsPathRooted($OutDir)) {
        $OutDir
    } else {
        Join-Path $repoRoot $OutDir
    }
    New-Item -ItemType Directory -Path $resolvedOut -Force | Out-Null

    $stageDir = Join-Path $resolvedOut "msix-stage-$Arch"
    if (Test-Path $stageDir) {
        Remove-Item $stageDir -Recurse -Force
    }
    New-Item -ItemType Directory -Path (Join-Path $stageDir "Assets") -Force | Out-Null

    Copy-Item $resolvedBin (Join-Path $stageDir "veil.exe") -Force
    Copy-Item (Join-Path $repoRoot "packaging\msix\Assets\*") (Join-Path $stageDir "Assets") -Force

    $manifestTemplate = Get-Content (Join-Path $repoRoot "packaging\msix\AppxManifest.xml") -Raw
    $renderedManifest = $manifestTemplate.
        Replace("__IDENTITY_NAME__", [System.Security.SecurityElement]::Escape($IdentityName)).
        Replace("__PUBLISHER__", [System.Security.SecurityElement]::Escape($Publisher)).
        Replace("__VERSION__", [System.Security.SecurityElement]::Escape($Version)).
        Replace("__ARCH__", [System.Security.SecurityElement]::Escape($Arch)).
        Replace("__PUBLISHER_DISPLAY_NAME__", [System.Security.SecurityElement]::Escape($PublisherDisplayName))

    $manifestPath = Join-Path $stageDir "AppxManifest.xml"
    [System.IO.File]::WriteAllText($manifestPath, $renderedManifest, [System.Text.UTF8Encoding]::new($false))

    # Keep priconfig.xml outside stageDir so it is never packed into the MSIX
    $priConfig = Join-Path ([System.IO.Path]::GetTempPath()) "veil-priconfig-$([guid]::NewGuid().ToString('N')).xml"
    $priOut = Join-Path $stageDir "resources.pri"
    try {
        & $makepri createconfig /cf $priConfig /dq en-US /o | Out-Host
        if ($LASTEXITCODE -ne 0) { throw "makepri createconfig failed ($LASTEXITCODE)" }

        & $makepri new /pr $stageDir /cf $priConfig /mn $manifestPath /of $priOut /o | Out-Host
        if ($LASTEXITCODE -ne 0) { throw "makepri new failed ($LASTEXITCODE)" }
    } finally {
        Remove-Item $priConfig -Force -ErrorAction SilentlyContinue
    }

    $msixPath = Join-Path $resolvedOut "veil-$Version-$Arch.msix"
    if (Test-Path $msixPath) {
        Remove-Item $msixPath -Force
    }

    & $makeappx pack /d $stageDir /p $msixPath /o | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "makeappx pack failed ($LASTEXITCODE)" }

    if ($SelfSign) {
        $signtool = Find-SdkTool "signtool.exe"
        $pfxPath = Join-Path $resolvedOut "veil-dev-selfsign.pfx"
        $pwdPlain = "veil-dev-only"
        $secPwd = ConvertTo-SecureString $pwdPlain -AsPlainText -Force
        $cert = New-SelfSignedCertificate `
            -Type Custom `
            -Subject $Publisher `
            -KeyUsage DigitalSignature `
            -FriendlyName "Veil Dev Sideload" `
            -CertStoreLocation "Cert:\CurrentUser\My" `
            -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3", "2.5.29.19={text}")
        Export-PfxCertificate -Cert $cert -FilePath $pfxPath -Password $secPwd | Out-Null
        Remove-Item "Cert:\CurrentUser\My\$($cert.Thumbprint)" -Force -ErrorAction SilentlyContinue
        & $signtool sign /fd SHA256 /f $pfxPath /p $pwdPlain $msixPath | Out-Host
        if ($LASTEXITCODE -ne 0) { throw "signtool failed ($LASTEXITCODE)" }
        Write-Output "Self-signed dev PFX: $pfxPath (password: $pwdPlain)"
    }

    $info = Get-Item $msixPath
    $hash = (Get-FileHash $msixPath -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-Output "MSIX built: $($info.FullName) ($($info.Length) bytes)"
    Write-Output "SHA-256: $hash"
} finally {
    Pop-Location
}
