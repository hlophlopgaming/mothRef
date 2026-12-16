# SPDX-License-Identifier: GPL-3.0-or-later
param([switch]$Remove)
$ErrorActionPreference = 'Stop'
$classes = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Software\Classes', $true)
$clsid = '{61AD8998-7675-4133-B24D-EA0CA2B06747}'
$handler = '.moth\ShellEx\{E357FCCD-A995-4576-B01F-234630154E96}'
$dll = Join-Path $PSScriptRoot 'moth_thumb.dll'
$registered = $classes.OpenSubKey("CLSID\$clsid\InprocServer32")
if ($registered -and $registered.GetValue('') -ne $dll) { throw 'Another MothRef installation owns the provider.' }
$existing = $classes.OpenSubKey($handler)
if ($Remove) {
    if ($registered) {
        if ($existing -and $existing.GetValue('') -eq $clsid) {
            $classes.OpenSubKey($handler, $true).DeleteValue('')
        }
        $classes.DeleteSubKeyTree("CLSID\$clsid")
    }
} else {
    if (!(Test-Path -LiteralPath $dll -PathType Leaf)) { throw 'Missing moth_thumb.dll' }
    if ($existing -and $existing.GetValue('') -and $existing.GetValue('') -ne $clsid) { throw 'Another provider owns .moth thumbnails.' }
    $server = $classes.CreateSubKey("CLSID\$clsid\InprocServer32")
    $server.SetValue('', $dll)
    $server.SetValue('ThreadingModel', 'Apartment')
    $classes.CreateSubKey($handler).SetValue('', $clsid)
}
