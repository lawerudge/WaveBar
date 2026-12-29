# Build-time only: add the standalone uninstaller to a clean portable 1.2.1 staging package.
# Supply exact RELEASE-owned relative paths (one per line). Never enumerate user content into receipts.
param([Parameter(Mandatory=$true)][string]$PackageRoot,[Parameter(Mandatory=$true)][string]$ReleaseList)
$ErrorActionPreference='Stop'
function Assert-PlainDirectory([string]$path){
 $d=Get-Item -LiteralPath $path -ErrorAction Stop
 if(!$d.PSIsContainer){throw 'Expected normal directory'}
 while($null -ne $d){if($d.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Linked staging directory'};$d=$d.Parent}
}
Assert-PlainDirectory $PackageRoot
$root=(Get-Item -LiteralPath $PackageRoot).FullName
$scriptRoot=$PSScriptRoot; $p=Join-Path $scriptRoot 'provision'
$publicKey=Join-Path $scriptRoot '..\App\src\updater_release\public64.bin'
$spec=Join-Path $scriptRoot '..\Updater\Spec.cs'
if((Get-Item -LiteralPath $publicKey).Length -ne 64 -or (Get-FileHash -LiteralPath $publicKey -Algorithm SHA256).Hash -ne '48617bb0cc09d52bf037ceb4049b2c152d6645233039607a9d312e3d4c910b33'){throw 'Not the configured WaveBar update public key'}
$main=Get-Item -LiteralPath (Join-Path $root 'WaveBar.exe')
if($main.VersionInfo.ProductName -ne 'WaveBar 1.2.1'){throw 'Not a clean 1.2.1 release stage'}
if(Test-Path -LiteralPath (Join-Path $root 'Uninstall.exe')){throw 'Stage already finalized'}
foreach($n in @('Support','ReleaseFiles.txt','Setup.exe')){if(Test-Path -LiteralPath (Join-Path $root $n)){throw 'Not a clean portable-only stage'}}
$owned=@(Get-Content -LiteralPath $ReleaseList -Encoding UTF8)
if(($owned|Where-Object {$_ -ceq 'WaveBar.exe'}).Count -ne 1 -or ($owned|Where-Object {$_ -ceq 'Update.exe'}).Count -ne 1 -or ($owned|Where-Object {$_ -ceq 'README.md'}).Count -ne 1){throw 'Main EXE, updater and README must be in the receipt'}
$seen=[Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
$lines=foreach($n in $owned){
 if(-not $seen.Add($n)){throw 'Duplicate release path'}
 if($n -cnotin @('WaveBar.exe','Update.exe','README.md') -and $n -cnotmatch '^(Docs|Resources|Source)/'){throw "Unexpected release relative path: $n"}
 if($n -match '(^|/)(\.{1,2}|)($|/)' -or $n -match '[:\\\t\r\n]' -or $n -eq 'Uninstall.exe'){throw "Unsafe receipt entry: $n"}
 $f=Get-Item -LiteralPath (Join-Path $root $n)
 if($f.PSIsContainer -or ($f.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw "Not a regular staged file: $n"}
 $d=$f.Directory;while($null -ne $d){if($d.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Reparse path'};$d=$d.Parent}
 (Get-FileHash -LiteralPath $f.FullName -Algorithm SHA256).Hash.ToLowerInvariant()+"`t"+$f.Length+"`t"+$n
}
$tmp=Join-Path $scriptRoot ('wavebar-pkg-'+[guid]::NewGuid().ToString('N')+'.tsv')
try{
 [IO.File]::WriteAllLines($tmp,[string[]]$lines,[Text.UTF8Encoding]::new($false))
 $csc=Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
 & $csc "/out:$root\Uninstall.exe" /nologo /noconfig /optimize+ /platform:x64 /codepage:65001 /target:winexe /main:Uninstall /r:System.Runtime.Serialization.dll /r:System.Xml.dll /r:System.Xml.Linq.dll /r:System.Drawing.dll /r:System.Windows.Forms.dll /r:System.dll /r:System.Core.dll /r:System.IO.Compression.dll /r:System.IO.Compression.FileSystem.dll "/resource:$tmp,package.tsv" "/resource:$publicKey,WaveBar.Update.PublicKey" "$spec" "$scriptRoot\SignedRemovalReceipt.cs" "/resource:$scriptRoot\runtime-content.tsv,runtime-content.tsv" "/resource:$p\model_catalog.tsv,model_catalog.tsv" "/resource:$p\quality_catalog.tsv,quality_catalog.tsv" "/resource:$scriptRoot\uninstall_i18n.psv,uninstall_i18n.psv" "$scriptRoot\SafeRegistry.cs" "$scriptRoot\MaintenanceText.cs" "$scriptRoot\OwnedFiles.cs" "$scriptRoot\DesktopShortcut.cs" "$scriptRoot\LanguageMaintenance.cs" "$scriptRoot\Uninstall.cs" "$scriptRoot\PersonalData.cs" "$scriptRoot\BrowserMaintenance.cs" "$p\prepare.cs"
 if($LASTEXITCODE){throw 'Uninstaller compile failed'}
}finally{[IO.File]::Delete($tmp)}
