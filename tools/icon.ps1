# Regenerate the Windows icon from editable 64-unit vector paths. Run with pwsh -STA.
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationCore
$out = Join-Path $PSScriptRoot '../assets'
[void](New-Item -Path $out -ItemType Directory -Force)
function New-IconTile([int]$size) {
    $visual = [Windows.Media.DrawingVisual]::new()
    $ctx = $visual.RenderOpen()
    $ctx.PushTransform([Windows.Media.ScaleTransform]::new($size/64.0,$size/64.0))
    $paint = [Windows.Media.LinearGradientBrush]::new(
        [Windows.Media.Color]::FromRgb(22,154,134),[Windows.Media.Color]::FromRgb(6,78,76),65)
    $ctx.DrawRoundedRectangle($paint,$null,[Windows.Rect]::new(1,1,62,62),15,15)
    $white = [Windows.Media.Brushes]::White
    $mint = [Windows.Media.SolidColorBrush]::new([Windows.Media.Color]::FromRgb(184,255,215))
    $pen = [Windows.Media.Pen]::new($white, $(if($size -le 24){5.5}else{4.6}))
    $pen.StartLineCap = 'Round'
    $pen.EndLineCap = 'Round'
    $pen.LineJoin = 'Round'
    $ctx.DrawGeometry($null,$pen,[Windows.Media.Geometry]::Parse('M21,10 L23,14 M9,17 L37,17 M30,18 Q27,33 10,40 M15,23 Q19,31 29,36'))
    $ctx.DrawGeometry($mint,$null,[Windows.Media.Geometry]::Parse('F0 M29,54 L40,25 L47,25 L58,54 L51,54 L49,48 L38,48 L36,54 Z M40,42 L47,42 L43.5,32 Z'))
    $ctx.Pop()
    $ctx.Close()
    $bitmap=[Windows.Media.Imaging.RenderTargetBitmap]::new($size,$size,96,96,[Windows.Media.PixelFormats]::Pbgra32)
    $bitmap.Render($visual)
    $stream=[IO.MemoryStream]::new()
    $encoder=[Windows.Media.Imaging.PngBitmapEncoder]::new()
    $encoder.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($bitmap))
    $encoder.Save($stream)
    return ,$stream.ToArray()
}
$sizes = @(16,20,24,32,40,48,64,96,128,256)
$tiles = @{}
foreach($size in $sizes) {
    $tiles[$size]=New-IconTile $size
    if($size -in @(16,32,128)){[IO.File]::WriteAllBytes((Join-Path $out "icon-$size.png"),$tiles[$size])}
}
$writer=[IO.BinaryWriter]::new([IO.File]::Create((Join-Path $out 'quick-translate.ico')))
try {
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]$sizes.Count)
    $offset = 6 + 16*$sizes.Count
    foreach($size in $sizes){
        $writer.Write([byte]($size%256))
        $writer.Write([byte]($size%256))
        $writer.Write([uint16]0)
        $writer.Write([uint16]1)
        $writer.Write([uint16]32)
        $writer.Write([uint32]$tiles[$size].Length)
        $writer.Write([uint32]$offset)
        $offset += $tiles[$size].Length
    }
    foreach($size in $sizes){$writer.Write([byte[]]$tiles[$size])}
} finally { $writer.Dispose() }
