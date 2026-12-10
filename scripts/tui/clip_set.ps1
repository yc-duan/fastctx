# Puts a picture on the clipboard of this session, as programs do: PNG
# bytes under the "PNG" format, a device-independent bitmap, or a bitmap
# Windows turns into one; or empties it. Says what it then holds.
#   powershell -STA -File clip_set.ps1 png|dib|bitmap|clear [file]
param([string]$mode, [string]$path)
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
switch ($mode) {
  'png' {
    $stream = New-Object IO.MemoryStream(, [IO.File]::ReadAllBytes($path))
    $data = New-Object Windows.Forms.DataObject
    $data.SetData('PNG', $false, $stream)
    [Windows.Forms.Clipboard]::SetDataObject($data, $true)
  }
  'dib' {
    $stream = New-Object IO.MemoryStream(, [IO.File]::ReadAllBytes($path))
    $data = New-Object Windows.Forms.DataObject
    $data.SetData([Windows.Forms.DataFormats]::Dib, $false, $stream)
    [Windows.Forms.Clipboard]::SetDataObject($data, $true)
  }
  'bitmap' { [Windows.Forms.Clipboard]::SetImage([Drawing.Image]::FromFile($path)) }
  'clear' { [Windows.Forms.Clipboard]::Clear() }
}
$held = [Windows.Forms.Clipboard]::GetDataObject()
"clipboard holds: " + ($(if ($held) { $held.GetFormats() -join ', ' } else { 'nothing' }))
