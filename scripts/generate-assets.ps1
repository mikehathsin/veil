param(
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot)
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

Add-Type -AssemblyName System.Drawing

$masterPath = Join-Path $RepoRoot "assets\veil-master.png"
if (-not (Test-Path $masterPath)) {
    throw "Canonical master PNG logo not found at $masterPath"
}

$icoPath = Join-Path $RepoRoot "assets\veil.ico"
$assetsDir = Join-Path $RepoRoot "packaging\msix\Assets"
$siteDir = Join-Path $RepoRoot "site"

New-Item -ItemType Directory -Path (Split-Path -Parent $icoPath) -Force | Out-Null
New-Item -ItemType Directory -Path $assetsDir -Force | Out-Null
New-Item -ItemType Directory -Path $siteDir -Force | Out-Null

function Load-PngMaster {
    param(
        [string]$PngFile
    )

    $bytes = [System.IO.File]::ReadAllBytes($PngFile)
    $ms = New-Object System.IO.MemoryStream(, $bytes)
    $src = New-Object System.Drawing.Bitmap($ms)
    try {
        if ($src.GetPixel(0, 0).A -ne 0) {
            throw "Master raster corner pixel is not transparent (alpha=$($src.GetPixel(0, 0).A))"
        }
        $copy = New-Object System.Drawing.Bitmap($src.Width, $src.Height, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $g = [System.Drawing.Graphics]::FromImage($copy)
        $g.CompositingMode = [System.Drawing.Drawing2D.CompositingMode]::SourceCopy
        $g.DrawImage($src, 0, 0, $src.Width, $src.Height)
        $g.Dispose()
        return $copy
    } finally {
        $src.Dispose()
        $ms.Dispose()
    }
}

function New-EmblemBitmap {
    param(
        [System.Drawing.Bitmap]$Master,
        [int]$Width,
        [int]$Height,
        [double]$MarkScale = 0.90,
        [string]$BackgroundHex = ""
    )

    $bmp = New-Object System.Drawing.Bitmap($Width, $Height, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality

    if ($BackgroundHex -ne "") {
        $g.Clear([System.Drawing.ColorTranslator]::FromHtml($BackgroundHex))
    } else {
        $g.Clear([System.Drawing.Color]::Transparent)
    }

    $minDim = [double][Math]::Min($Width, $Height)
    # Normalize against canonical 256x256 viewBox content (x:24..230, y:34..226 -> ~81% box)
    $drawDim = [float]($minDim * $MarkScale / 0.82)
    $dx = [float](($Width - $drawDim) / 2.0)
    $dy = [float](($Height - $drawDim) / 2.0)

    $ia = New-Object System.Drawing.Imaging.ImageAttributes
    $ia.SetWrapMode([System.Drawing.Drawing2D.WrapMode]::TileFlipXY)
    $destRect = New-Object System.Drawing.RectangleF($dx, $dy, $drawDim, $drawDim)
    $g.DrawImage($Master, [System.Drawing.PointF[]]@(
        [System.Drawing.PointF]::new($destRect.Left, $destRect.Top),
        [System.Drawing.PointF]::new($destRect.Right, $destRect.Top),
        [System.Drawing.PointF]::new($destRect.Left, $destRect.Bottom)
    ), [System.Drawing.RectangleF]::new(0, 0, $Master.Width, $Master.Height), [System.Drawing.GraphicsUnit]::Pixel, $ia)

    $ia.Dispose()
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
        [System.Drawing.Bitmap]$Master,
        [int[]]$Sizes,
        [string]$OutFile
    )
    $frames = @()
    foreach ($sz in $Sizes) {
        $bmp = New-EmblemBitmap -Master $Master -Width $sz -Height $sz -MarkScale 0.88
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

$master = Load-PngMaster -PngFile $masterPath
try {
    Write-MultiSizeIco -Master $master -Sizes @(16, 20, 24, 32, 48, 64, 256) -OutFile $icoPath
    Write-Output "Generated $icoPath"

    $siteLogo = New-EmblemBitmap -Master $master -Width 72 -Height 72 -MarkScale 0.88
    Save-Png -Bitmap $siteLogo -Path (Join-Path $siteDir "logo.png")
    $siteFavicon = New-EmblemBitmap -Master $master -Width 64 -Height 64 -MarkScale 0.88
    Save-Png -Bitmap $siteFavicon -Path (Join-Path $siteDir "favicon.png")
    Write-Output "Generated site\logo.png (72x72) and site\favicon.png (64x64)"

    $storeSpecs = @(
        @{ Name = "StoreLogo.scale-100.png"; W = 50; H = 50; Scale = 0.84; Bg = "" },
        @{ Name = "StoreLogo.scale-200.png"; W = 100; H = 100; Scale = 0.84; Bg = "" },
        @{ Name = "StoreLogo.scale-400.png"; W = 200; H = 200; Scale = 0.84; Bg = "" },

        @{ Name = "Square44x44Logo.scale-100.png"; W = 44; H = 44; Scale = 0.80; Bg = "" },
        @{ Name = "Square44x44Logo.scale-200.png"; W = 88; H = 88; Scale = 0.80; Bg = "" },
        @{ Name = "Square44x44Logo.scale-400.png"; W = 176; H = 176; Scale = 0.80; Bg = "" },

        @{ Name = "Square44x44Logo.targetsize-24.png"; W = 24; H = 24; Scale = 0.86; Bg = "" },
        @{ Name = "Square44x44Logo.targetsize-48.png"; W = 48; H = 48; Scale = 0.86; Bg = "" },
        @{ Name = "Square44x44Logo.altform-unplated_targetsize-24.png"; W = 24; H = 24; Scale = 0.86; Bg = "" },
        @{ Name = "Square44x44Logo.altform-unplated_targetsize-48.png"; W = 48; H = 48; Scale = 0.86; Bg = "" },
        @{ Name = "Square44x44Logo.altform-lightunplated_targetsize-24.png"; W = 24; H = 24; Scale = 0.86; Bg = "" },
        @{ Name = "Square44x44Logo.altform-lightunplated_targetsize-48.png"; W = 48; H = 48; Scale = 0.86; Bg = "" },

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
        $bmp = New-EmblemBitmap -Master $master -Width $spec.W -Height $spec.H -MarkScale $spec.Scale -BackgroundHex $spec.Bg
        Save-Png -Bitmap $bmp -Path $out
    }

    Write-Output "Generated $($storeSpecs.Count) Store PNG assets from $masterPath"
} finally {
    $master.Dispose()
}
