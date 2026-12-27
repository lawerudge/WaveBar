[CmdletBinding()]
param([string]$PublicKey, [Parameter(Mandatory=$true)][string]$Output,[switch]$Fixture,[string]$UiResourcesDir)
$ErrorActionPreference='Stop'
$root=$PSScriptRoot
$compiler=Join-Path $env:windir 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$flags=@('/nologo','/warnaserror+','/optimize+','/platform:x64','/target:winexe',('/out:'+[IO.Path]::GetFullPath($Output)),'/reference:System.Drawing.dll','/reference:System.Windows.Forms.dll','/reference:System.Core.dll','/reference:System.Runtime.Serialization.dll','/reference:System.Xml.Linq.dll','/reference:System.Xml.dll','/reference:System.IO.Compression.dll')
$expectedPublic='48617bb0cc09d52bf037ceb4049b2c152d6645233039607a9d312e3d4c910b33'
if(!$PublicKey){throw 'No trusted public key was provided; refusing build.'}
if($PublicKey){
 $key=(Resolve-Path -LiteralPath $PublicKey).Path
 if((Get-Item -LiteralPath $key).Length -ne 64){throw 'Raw uncompressed P-256 x||y must be 64 bytes; provide a PUBLIC key only.'}
 $sha=(Get-FileHash -LiteralPath $key -Algorithm SHA256).Hash.ToLowerInvariant()
 if($Fixture -and $sha -eq $expectedPublic){throw 'Production key is disallowed for tests.'}
 if(!$Fixture -and $sha -ne $expectedPublic){throw 'Expected WaveBar release trust anchor; fixture keys are disallowed for production builds.'}
 $flags+=('/resource:'+$key+',WaveBar.Update.PublicKey')
}
if($Fixture){
 $full=[IO.Path]::GetFullPath($Output);$r=[IO.Path]::GetFullPath($root)
 if(!$full.StartsWith($r+'\case-',[StringComparison]::OrdinalIgnoreCase) -or $full.Substring($r.Length) -notmatch '^\\case-[0-9a-f]{32}\\(?:old|new)\\Update\.exe$'){throw 'Fixture output only under isolated case workspace.'}
 if((Split-Path (Split-Path $full -Parent) -Leaf) -eq 'new'){ $flags+='/define:QA_FIXTURE;WAVEBAR_FIXTURE_V2' }else{$flags+='/define:QA_FIXTURE'}
}
if(Test-Path -LiteralPath $Output){throw 'Refusing to overwrite an existing helper build.'}
if(!$UiResourcesDir){$UiResourcesDir=Join-Path $root '..\App\res'}
$logo=Join-Path $UiResourcesDir 'app.ico';$font=Join-Path $UiResourcesDir 'fonts\rubik\Rubik[wght].ttf'
if(!$Fixture -and (!(Test-Path -LiteralPath $logo -PathType Leaf) -or !(Test-Path -LiteralPath $font -PathType Leaf))){throw 'Release builds must embed the exact WaveBar icon and Rubik font.'}
if(Test-Path -LiteralPath $logo){$flags+=('/resource:'+[IO.Path]::GetFullPath($logo)+',WaveBar.Update.Logo');$flags+=('/win32icon:'+[IO.Path]::GetFullPath($logo))}
if(Test-Path -LiteralPath $font){$flags+=('/resource:'+[IO.Path]::GetFullPath($font)+',WaveBar.Update.Rubik')}
$flags+=@('Spec.cs','LocalIO.cs','Package.cs','Transaction.cs','RootRecovery.cs','TerminalCleanup.cs','HelperProgress.cs')|ForEach-Object {Join-Path $root $_}
& $compiler @flags
if($LASTEXITCODE -ne 0){throw "Compilation failed: $LASTEXITCODE"}