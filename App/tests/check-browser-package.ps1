# Run as a separate PowerShell process. Uses only synthetic staging data.
$ErrorActionPreference='Stop'
$root=Join-Path $PSScriptRoot '..\res\browser'
$env:LOCALAPPDATA=Join-Path $env:TEMP ("WaveBar-qa-"+[Guid]::NewGuid().ToString('N'))
$path=Join-Path $env:LOCALAPPDATA 'WaveBar\Browser'
$null=New-Item -ItemType Directory -Path $path
$script=[IO.File]::ReadAllText((Join-Path $root 'setup.ps1'))
$start=$script.IndexOf('function Known-ExtensionFolderTitle')
. ([scriptblock]::Create($script.Substring($start,$script.IndexOf('function Package-Listed')-$start)))
foreach ($n in 'manifest.json','worker.js','relay.js','player.js'){
    $f=Join-Path $root $n
    Copy-Item -LiteralPath $f -Destination $path
    [Environment]::SetEnvironmentVariable("WAVE_FILE_$n",[IO.File]::ReadAllText($f))
}
$env:WAVE_AUTO_FOLDER='0'
if (Verified-Bundle $path) {throw 'unapproved'}
$env:WAVE_AUTO_FOLDER='1'
if (!(Verified-Bundle $path)) {throw 'valid package rejected'}
if (Verified-Bundle $root) {throw 'wrong path'}
if (!(Known-ExtensionFolderTitle 'Select the extension directory') -or (Known-ExtensionFolderTitle 'Save as')) {throw 'dialog'}
[IO.File]::AppendAllText((Join-Path $path 'worker.js'),'// modified')
if (Verified-Bundle $path) {throw 'altered package'}
# A missing file must return false without leaking an exception to the generic
# UI fallback. Supplying the original again permits a *new* verification.
[IO.File]::WriteAllBytes((Join-Path $path 'worker.js'),[IO.File]::ReadAllBytes((Join-Path $root 'worker.js')))
[IO.File]::Delete((Join-Path $path 'relay.js'))
if (Verified-Bundle $path) {throw 'missing file'}
Copy-Item -LiteralPath (Join-Path $root 'relay.js') -Destination $path
if (!(Verified-Bundle $path)) {throw 'restored package rejected'}
$marker=Join-Path $env:LOCALAPPDATA 'WaveBar\WaveBar Music - arbitrary-123-WaveBar-Setup.html'
if (!(Marker-Address ([Uri]::new($marker).AbsoluteUri) $marker)) {throw 'own marker URL'}
if (!(Marker-Address $marker $marker)) {throw 'own literal marker'}
if (Marker-Address (Join-Path (Split-Path -Parent $marker) 'Chrome-Path-WaveBar-Setup.html') $marker) {throw 'guide mistaken for marker'}
if (Marker-Address 'https://example.invalid/WaveBar-Setup.html' $marker) {throw 'nonlocal marker'}
if (!(Compatible-FolderText '' $path '') -or !(Compatible-FolderText $path $path '')) {throw 'empty or exact field'}
if (!(Compatible-FolderText 'Browser' $path $path)) {throw 'verified abbreviated name'}
if ((Compatible-FolderText 'Browser' $path $root) -or (Compatible-FolderText 'Browser' $path '') -or
    (Compatible-FolderText 'My folder' $path $path) -or (Compatible-FolderText 'Browser' $path ($path+'-other'))) {throw 'ambiguous field'}
$sent=[DateTime]::UtcNow
if (!(Can-PrefillManualPicker $sent ($sent.AddSeconds(1)) 'Выберите папку расширения' $false)) {throw 'fast user picker should offer prefill'}
if ((Can-PrefillManualPicker $null $sent 'Выберите папку расширения' $false) -or
    (Can-PrefillManualPicker $sent ($sent.AddSeconds(4)) 'Select the extension directory' $false) -or
    (Can-PrefillManualPicker $sent ($sent.AddSeconds(-1)) 'Select the extension directory' $false) -or
    (Can-PrefillManualPicker $sent $sent 'Open' $false) -or (Can-PrefillManualPicker $sent $sent 'Select the extension directory' $true)) {throw 'unrelated window'}
if ((Picker-WaitExpired $sent ($sent.AddSeconds(8))) -or !(Picker-WaitExpired $sent ($sent.AddSeconds(23)))) {throw 'bounded slow-picker wait'}
'PASS: original package checks; exact marker path/URI; persistent guide and wrong host excluded; empty/full/verified-short selection; unrelated entries refused; bounded slow-picker wait'
