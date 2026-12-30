# Generates the RecluseDock app icon set (PNG + multi-size ICO) without external tools.
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing

$root = Split-Path -Parent $PSScriptRoot
$outDir = Join-Path $root "src-tauri\icons"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

function New-IconBitmap([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)

    $pad = [math]::Max(1, [int]($size * 0.04))
    $radius = [single]($size * 0.235)
    $rect = New-Object System.Drawing.RectangleF $pad, $pad, ($size - 2 * $pad), ($size - 2 * $pad)
    $shape = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $radius * 2
    $shape.AddArc($rect.X, $rect.Y, $d, $d, 180, 90)
    $shape.AddArc($rect.Right - $d, $rect.Y, $d, $d, 270, 90)
    $shape.AddArc($rect.Right - $d, $rect.Bottom - $d, $d, $d, 0, 90)
    $shape.AddArc($rect.X, $rect.Bottom - $d, $d, $d, 90, 90)
    $shape.CloseFigure()

    $c1 = [System.Drawing.Color]::FromArgb(255, 64, 150, 255)
    $c2 = [System.Drawing.Color]::FromArgb(255, 10, 89, 247)
    $brush = New-Object System.Drawing.Drawing2D.LinearGradientBrush $rect, $c1, $c2, 90.0
    $g.FillPath($brush, $shape)

    # Soft top highlight
    $hl = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(46, 255, 255, 255))
    $g.FillEllipse($hl, [single]($size * 0.10), [single](-$size * 0.35), [single]($size * 0.8), [single]($size * 0.72))

    # Four "app" tiles
    $tile = [single]($size * 0.135)
    $gap = [single]($size * 0.05)
    $startX = [single](($size - (2 * $tile + $gap)) / 2)
    $startY = [single]($size * 0.22)
    $white = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(242, 255, 255, 255))
    for ($row = 0; $row -lt 2; $row++) {
        for ($col = 0; $col -lt 2; $col++) {
            $x = $startX + $col * ($tile + $gap)
            $y = $startY + $row * ($tile + $gap)
            $r = [single]($tile * 0.32)
            $p = New-Object System.Drawing.Drawing2D.GraphicsPath
            $dd = $r * 2
            $p.AddArc($x, $y, $dd, $dd, 180, 90)
            $p.AddArc($x + $tile - $dd, $y, $dd, $dd, 270, 90)
            $p.AddArc($x + $tile - $dd, $y + $tile - $dd, $dd, $dd, 0, 90)
            $p.AddArc($x, $y + $tile - $dd, $dd, $dd, 90, 90)
            $p.CloseFigure()
            $g.FillPath($white, $p)
            $p.Dispose()
        }
    }

    # Bottom dock pill
    $pillRect = New-Object System.Drawing.RectangleF ([single]($size * 0.20)), ([single]($size * 0.70)), ([single]($size * 0.60)), ([single]($size * 0.12))
    $pillPath = New-Object System.Drawing.Drawing2D.GraphicsPath
    $pr = [single]($pillRect.Height / 2)
    $pd = $pr * 2
    $pillPath.AddArc($pillRect.X, $pillRect.Y, $pd, $pd, 180, 90)
    $pillPath.AddArc($pillRect.Right - $pd, $pillRect.Y, $pd, $pd, 270, 90)
    $pillPath.AddArc($pillRect.Right - $pd, $pillRect.Bottom - $pd, $pd, $pd, 0, 90)
    $pillPath.AddArc($pillRect.X, $pillRect.Bottom - $pd, $pd, $pd, 90, 90)
    $pillPath.CloseFigure()
    $g.FillPath($white, $pillPath)
    $pillPath.Dispose()
    $shape.Dispose()
    $brush.Dispose()
    $hl.Dispose()
    $white.Dispose()
    $g.Dispose()
    return $bmp
}

function Save-IconBytes([int]$size) {
    $bmp = New-IconBitmap $size
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bytes = $ms.ToArray()
    $ms.Dispose()
    $bmp.Dispose()
    return ,$bytes
}

foreach ($entry in @(@(256, "icon.png"), @(128, "128x128.png"), @(32, "32x32.png"))) {
    $size = $entry[0]
    $name = $entry[1]
    $bytes = Save-IconBytes $size
    [System.IO.File]::WriteAllBytes((Join-Path $outDir $name), $bytes)
}

# Multi-frame PNG-compressed ICO
$sizes = @(256, 128, 64, 48, 32, 16)
$frames = @()
foreach ($s in $sizes) { $frames += ,(Save-IconBytes $s) }

$ico = New-Object System.IO.MemoryStream
$bw = New-Object System.IO.BinaryWriter $ico
$bw.Write([UInt16]0)
$bw.Write([UInt16]1)
$bw.Write([UInt16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $s = $sizes[$i]
    $len = $frames[$i].Length
    $bw.Write([byte]($(if ($s -ge 256) { 0 } else { $s })))
    $bw.Write([byte]($(if ($s -ge 256) { 0 } else { $s })))
    $bw.Write([byte]0)
    $bw.Write([byte]0)
    $bw.Write([UInt16]1)
    $bw.Write([UInt16]32)
    $bw.Write([UInt32]$len)
    $bw.Write([UInt32]$offset)
    $offset += $len
}
foreach ($f in $frames) { $bw.Write($f) }
$bw.Flush()
[System.IO.File]::WriteAllBytes((Join-Path $outDir "icon.ico"), $ico.ToArray())
$bw.Dispose()
$ico.Dispose()
Write-Output "Icons written to $outDir"
