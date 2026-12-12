param(
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot)
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

Add-Type -AssemblyName System.Drawing

$icoPath = Join-Path $RepoRoot "assets\veil.ico"
$assetsDir = Join-Path $RepoRoot "packaging\msix\Assets"

New-Item -ItemType Directory -Path (Split-Path -Parent $icoPath) -Force | Out-Null
New-Item -ItemType Directory -Path $assetsDir -Force | Out-Null

function New-EmblemBitmap {
    param(
        [int]$Width,
        [int]$Height,
        [double]$MarkScale = 0.86,
        [string]$BackgroundHex = ""
    )

    $bmp = New-Object System.Drawing.Bitmap($Width, $Height, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality

    if ($BackgroundHex -ne "") {
        $bgColor = [System.Drawing.ColorTranslator]::FromHtml($BackgroundHex)
        $g.Clear($bgColor)
    } else {
        $g.Clear([System.Drawing.Color]::Transparent)
    }

    $minDim = [double][Math]::Min($Width, $Height)
    $diam = $minDim * $MarkScale
    $cx = $Width / 2.0
    $cy = $Height / 2.0
    $x0 = [float]($cx - $diam / 2.0)
    $y0 = [float]($cy - $diam / 2.0)

    # Outer slate disc (#0D1B22)
    $slateBrush = New-Object System.Drawing.SolidBrush([System.Drawing.ColorTranslator]::FromHtml("#0D1B22"))
    $g.FillEllipse($slateBrush, $x0, $y0, [float]$diam, [float]$diam)
    $slateBrush.Dispose()

    # Emerald ring (#10B981) inset proportionally to favicon.svg (r=11.2 / 14 = 0.80, stroke 3.5 / 28 = 0.125)
    $strokeWidth = [float][Math]::Max(1.4, $diam * 0.125)
    $ringDiam = [float]($diam * 0.78)
    $rx = [float]($cx - $ringDiam / 2.0)
    $ry = [float]($cy - $ringDiam / 2.0)
    $emeraldPen = New-Object System.Drawing.Pen([System.Drawing.ColorTranslator]::FromHtml("#10B981"), $strokeWidth)
    $emeraldPen.Alignment = [System.Drawing.Drawing2D.PenAlignment]::Center
    $g.DrawEllipse($emeraldPen, $rx, $ry, $ringDiam, $ringDiam)
    $emeraldPen.Dispose()

    # Crisp inner edge highlight (#34D399) at 24px+ for depth
    if ($minDim -ge 24) {
        $hlWidth = [float][Math]::Max(1.0, $strokeWidth * 0.24)
        $hlDiam = [float]($ringDiam - ($strokeWidth * 0.35))
        $hx = [float]($cx - $hlDiam / 2.0)
        $hy = [float]($cy - $hlDiam / 2.0)
        $hlColor = [System.Drawing.Color]::FromArgb(140, 52, 211, 153)
        $hlPen = New-Object System.Drawing.Pen($hlColor, $hlWidth)
        $g.DrawEllipse($hlPen, $hx, $hy, $hlDiam, $hlDiam)
        $hlPen.Dispose()
    }

    $g.Dispose()
    return $bmp
}

function Save-Png {
    param(
        [System.Drawing.Bitmap]$Bitmap,
        [string]$Path
    )
    $Bitmap.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)
    $Bitmap.Dispose()
}

function Write-MultiSizeIco {
    param(
        [int[]]$Sizes,
        [string]$OutFile
    )
    $frames = @()
    foreach ($sz in $Sizes) {
        $bmp = New-EmblemBitmap -Width $sz -Height $sz -MarkScale 0.90
        $ms = New-Object System.IO.MemoryStream
        $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
        $bmp.Dispose()
        $frames += [pscustomobject]@{
            Size = $sz
            Bytes = $ms.ToArray()
        }
        $ms.Dispose()
    }

    $fs = [System.IO.File]::Open($OutFile, [System.IO.FileMode]::Create, [System.IO.FileAccess]::Write)
    $bw = New-Object System.IO.BinaryWriter($fs)

    # ICONDIR header
    $bw.Write([uint16]0)
    $bw.Write([uint16]1)
    $bw.Write([uint16]$frames.Count)

    $offset = 6 + (16 * $frames.Count)
    foreach ($f in $frames) {
        $dimByte = if ($f.Size -ge 256) { [byte]0 } else { [byte]$f.Size }
        $bw.Write($dimByte)
        $bw.Write($dimByte)
        $bw.Write([byte]0)
        $bw.Write([byte]0)
        $bw.Write([uint16]1)
        $bw.Write([uint16]32)
        $bw.Write([uint32]$f.Bytes.Length)
        $bw.Write([uint32]$offset)
        $offset += $f.Bytes.Length
    }

    foreach ($f in $frames) {
        $bw.Write($f.Bytes)
    }

    $bw.Dispose()
    $fs.Dispose()
}

Write-MultiSizeIco -Sizes @(16, 24, 32, 48, 64, 256) -OutFile $icoPath
Write-Output "Generated $icoPath"

$storeSpecs = @(
    @{ Name = "StoreLogo.scale-100.png"; W = 50; H = 50; Scale = 0.86; Bg = "" },
    @{ Name = "StoreLogo.scale-200.png"; W = 100; H = 100; Scale = 0.86; Bg = "" },
    @{ Name = "StoreLogo.scale-400.png"; W = 200; H = 200; Scale = 0.86; Bg = "" },

    @{ Name = "Square44x44Logo.scale-100.png"; W = 44; H = 44; Scale = 0.78; Bg = "" },
    @{ Name = "Square44x44Logo.scale-200.png"; W = 88; H = 88; Scale = 0.78; Bg = "" },
    @{ Name = "Square44x44Logo.scale-400.png"; W = 176; H = 176; Scale = 0.78; Bg = "" },

    @{ Name = "Square44x44Logo.targetsize-24.png"; W = 24; H = 24; Scale = 0.84; Bg = "" },
    @{ Name = "Square44x44Logo.targetsize-48.png"; W = 48; H = 48; Scale = 0.84; Bg = "" },
    @{ Name = "Square44x44Logo.altform-unplated_targetsize-24.png"; W = 24; H = 24; Scale = 0.84; Bg = "" },
    @{ Name = "Square44x44Logo.altform-unplated_targetsize-48.png"; W = 48; H = 48; Scale = 0.84; Bg = "" },
    @{ Name = "Square44x44Logo.altform-lightunplated_targetsize-24.png"; W = 24; H = 24; Scale = 0.84; Bg = "" },
    @{ Name = "Square44x44Logo.altform-lightunplated_targetsize-48.png"; W = 48; H = 48; Scale = 0.84; Bg = "" },

    @{ Name = "Square150x150Logo.scale-100.png"; W = 150; H = 150; Scale = 0.56; Bg = "" },
    @{ Name = "Square150x150Logo.scale-200.png"; W = 300; H = 300; Scale = 0.56; Bg = "" },
    @{ Name = "Square150x150Logo.scale-400.png"; W = 600; H = 600; Scale = 0.56; Bg = "" },

    @{ Name = "Wide310x150Logo.scale-100.png"; W = 310; H = 150; Scale = 0.54; Bg = "" },
    @{ Name = "Wide310x150Logo.scale-200.png"; W = 620; H = 300; Scale = 0.54; Bg = "" },

    @{ Name = "SplashScreen.scale-100.png"; W = 620; H = 300; Scale = 0.44; Bg = "#0D1B22" },
    @{ Name = "SplashScreen.scale-200.png"; W = 1240; H = 600; Scale = 0.44; Bg = "#0D1B22" }
)

foreach ($spec in $storeSpecs) {
    $out = Join-Path $assetsDir $spec.Name
    $bmp = New-EmblemBitmap -Width $spec.W -Height $spec.H -MarkScale $spec.Scale -BackgroundHex $spec.Bg
    Save-Png -Bitmap $bmp -Path $out
}

Write-Output "Generated $($storeSpecs.Count) Store PNG assets in $assetsDir"
