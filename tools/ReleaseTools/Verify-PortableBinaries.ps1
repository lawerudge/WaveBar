[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Stage,[Parameter(Mandatory=$true)][string]$Version)
# Windows PowerShell 5.1 / desktop .NET Framework. Do not execute staged binaries.
$ErrorActionPreference='Stop'
$root=(Get-Item -LiteralPath $Stage).FullName
$source=(Get-Item -LiteralPath (Join-Path $PSScriptRoot '..')).FullName
$expected='48617bb0cc09d52bf037ceb4049b2c152d6645233039607a9d312e3d4c910b33'
if($Version -cnotmatch '^(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})$'){throw 'Expected x.y.z stable version'}
$v=[version]$Version
$label=if($v.Build -eq 0){"$($v.Major).$($v.Minor)"}else{$Version}
function Get-WaveBarBytesSha256([byte[]]$b){$h=[Security.Cryptography.SHA256]::Create();try{([BitConverter]::ToString($h.ComputeHash($b))).Replace('-','').ToLowerInvariant()}finally{$h.Dispose()}}
function Regular([string]$f){$it=Get-Item -LiteralPath $f;if($it.PSIsContainer -or ($it.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw "Not a regular staged file: $f"};for($d=$it.Directory;$d;$d=$d.Parent){if($d.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Linked ancestor'}};return $it.FullName}
function Resource($asm,[string]$name){$s=$asm.GetManifestResourceStream($name);if($null -eq $s){throw "Missing resource $name"};$mem=New-Object IO.MemoryStream;try{$s.CopyTo($mem);return ,$mem.ToArray()}finally{$s.Dispose();$mem.Dispose()}}
function Match([byte[]]$a,[byte[]]$b,$name){if($a.Length -ne $b.Length -or (Get-WaveBarBytesSha256 $a) -cne (Get-WaveBarBytesSha256 $b)){throw "Resource mismatch: $name"}}
$pin=[IO.File]::ReadAllBytes((Regular (Join-Path $source 'App\src\updater_release\public64.bin')))
if($pin.Length -ne 64 -or (Get-WaveBarBytesSha256 $pin) -cne $expected){throw 'Wrong publisher update public key'}
$app=Regular (Join-Path $root 'WaveBar.exe')
$res=[Diagnostics.FileVersionInfo]::GetVersionInfo($app)
if($res.ProductName -cne "WaveBar $label" -or $res.FileDescription -cne "WaveBar $label" -or $res.OriginalFilename -cne 'WaveBar.exe' -or
   ('{0}.{1}.{2}.{3}' -f $res.FileMajorPart,$res.FileMinorPart,$res.FileBuildPart,$res.FilePrivatePart) -cne "$Version.0" -or
   ('{0}.{1}.{2}.{3}' -f $res.ProductMajorPart,$res.ProductMinorPart,$res.ProductBuildPart,$res.ProductPrivatePart) -cne "$Version.0"){throw 'Wrong app product/version/OriginalFilename'}
$appBytes=[IO.File]::ReadAllBytes($app);$pe=[BitConverter]::ToInt32($appBytes,60)
if($pe -lt 64 -or $pe+96 -ge $appBytes.Length -or [BitConverter]::ToUInt32($appBytes,$pe) -ne 0x4550 -or [BitConverter]::ToUInt16($appBytes,$pe+4) -ne 0x8664 -or [BitConverter]::ToUInt16($appBytes,$pe+24+68) -ne 2){throw 'Not a Windows x64 GUI application'}
$text=[Text.Encoding]::ASCII.GetString($appBytes)
foreach($forbidden in @('WAVEBAR_QA_HIVE_DIR','WaveBar-QA-private','RUST_TEST_THREADS')){if($text.Contains($forbidden)){throw 'QA test binary cannot be staged as the release application'}}
$up=[Reflection.Assembly]::ReflectionOnlyLoad([IO.File]::ReadAllBytes((Regular (Join-Path $root 'Update.exe'))))
$un=[Reflection.Assembly]::ReflectionOnlyLoad([IO.File]::ReadAllBytes((Regular (Join-Path $root 'Uninstall.exe'))))
foreach($name in @('Update.exe','Uninstall.exe')){
 $meta=[Diagnostics.FileVersionInfo]::GetVersionInfo((Regular (Join-Path $root $name)))
 $asm=if($name -eq 'Update.exe'){$up}else{$un}
 $purpose=if($name -eq 'Update.exe'){'Updater'}else{'Uninstaller'}
 if($asm.GetName().Version.ToString() -cne "$Version.0" -or $meta.ProductName -cne "WaveBar $label" -or
    $meta.FileDescription -cne "WaveBar $label $purpose" -or $meta.ProductVersion -cne $Version -or
    ('{0}.{1}.{2}.{3}' -f $meta.FileMajorPart,$meta.FileMinorPart,$meta.FileBuildPart,$meta.FilePrivatePart) -cne "$Version.0"){
    throw "Wrong version or product metadata: $name"
 }
}
foreach($asm in @($up,$un)){if(!$asm.ReflectionOnly){throw 'Expected read-only metadata load'};Match (Resource $asm 'WaveBar.Update.PublicKey') $pin 'publisher update key'}
foreach($pair in @(@('WaveBar.Update.Logo','App\res\app.ico'),@('WaveBar.Update.Rubik','App\res\fonts\rubik\Rubik[wght].ttf'))){Match (Resource $up $pair[0]) ([IO.File]::ReadAllBytes((Regular (Join-Path $source $pair[1])))) $pair[0]}
$refs=@{'runtime-content.tsv'='Uninstaller\runtime-content.tsv';'model_catalog.tsv'='Uninstaller\provision\model_catalog.tsv';'quality_catalog.tsv'='Uninstaller\provision\quality_catalog.tsv';'uninstall_i18n.psv'='Uninstaller\uninstall_i18n.psv'}
foreach($n in $refs.Keys){Match (Resource $un $n) ([IO.File]::ReadAllBytes((Regular (Join-Path $source $refs[$n])))) $n}
$paths=@(Get-Content -LiteralPath (Join-Path $source 'PORTABLE-FILES.txt') -Encoding UTF8)
$lines=foreach($n in $paths){
    if(!$n -or [IO.Path]::IsPathRooted($n) -or $n -match '[:\\\t\r\n]' -or $n.Split('/') -contains '..' -or $n.Split('/') -contains '.'){throw 'Unexpected entry in portable file list'}
    $path=Regular (Join-Path $root $n);$it=Get-Item -LiteralPath $path
    ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant())+[char]9+$it.Length+[char]9+$n
}
$catalog=[Text.Encoding]::UTF8.GetString((Resource $un 'package.tsv'))
if($catalog -cne (($lines -join ([char]13+[string][char]10))+[char]13+[string][char]10)){throw 'Uninstaller catalog does not match staged files'}
[pscustomobject]@{Version=$Version;Executable=$res.OriginalFilename;UpdateKeySha256=$expected;ManagedInputs=$paths.Count;HelpersReadOnly=$true;AppSha256=(Get-WaveBarBytesSha256 $appBytes);UpdaterSha256=(Get-FileHash -LiteralPath (Join-Path $root 'Update.exe')).Hash.ToLowerInvariant();UninstallerSha256=(Get-FileHash -LiteralPath (Join-Path $root 'Uninstall.exe')).Hash.ToLowerInvariant()} | ConvertTo-Json -Compress
