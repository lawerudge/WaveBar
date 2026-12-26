# Standalone synthetic test. No browser, UI automation, registry, host or real picker.
$ErrorActionPreference='Stop'
$src=[IO.File]::ReadAllText((Join-Path $PSScriptRoot '..\res\browser\setup.ps1'))
$rust=[IO.File]::ReadAllText((Join-Path $PSScriptRoot '..\src\web_music.rs'))
$tokens=$null; $errors=$null
$ast=[System.Management.Automation.Language.Parser]::ParseInput($src,[ref]$tokens,[ref]$errors)
if ($errors.Count) {throw $errors[0]}
$allow='Marker-Title','Same-Page','Same-LiteralFolder','Marker-Address','Visible','Folder-Button','Known-ExtensionFolderTitle','Can-PrefillManualPicker','Picker-WaitExpired','Verified-Bundle','Allowed-NavigationPage'
foreach($f in $ast.FindAll({param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -in $allow},$true)) {
    . ([scriptblock]::Create($f.Extent.Text))
}
foreach($url in 'chrome://extensions/','edge://extensions/','browser://extensions/','opera://extensions/','brave://extensions/','about:debugging#/runtime/this-firefox') {
    if(!(Allowed-NavigationPage $url)){throw "known manager rejected $url"}
}
foreach($url in 'https://example.invalid','chrome://settings/','chrome://extensions/?other','file:///E:/QA.html','chrome://extensions') {
    if(Allowed-NavigationPage $url){throw "unexpected navigation allowed $url"}
}
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$compare=[System.Windows.Automation.Automation].GetMethods() | Where-Object {$_.Name -eq 'Compare' -and $_.GetParameters()[0].ParameterType -eq [System.Windows.Automation.AutomationElement]}
if (!$compare -or !$src.Contains('[System.Windows.Automation.Automation]::Compare($node,$window)')){throw 'wrong UIA comparison API'}
if($rust.Contains('command.arg(&support)') -or $src.Contains('WAVE_GUIDE_TITLE') -or $src.Contains('SelectionItemPattern')) {throw 'second tab dependency'}
if(([regex]::Matches($src,'SendWait\(')).Count -ne 1 -or !$src.Contains('Compare($element::FocusedElement,$bar)')) {throw 'navigation guard'}
if(!(Marker-Address 'file:///E:/QA%20folder/Chrome-Path-WaveBar-Setup.html' 'E:\QA folder\Chrome-Path-WaveBar-Setup.html')) {throw 'own URI'}
foreach($address in 'https://example.invalid/Chrome-Path-WaveBar-Setup.html','file://host/E:/QA%20folder/Chrome-Path-WaveBar-Setup.html','file:///E:/QA%20folder/Chrome-Path-WaveBar-Setup.html?x') {
    if(Marker-Address $address 'E:\QA folder\Chrome-Path-WaveBar-Setup.html'){throw 'wrong URI'}
}
class FakeTree {
    static [object] $win
    static [IntPtr] $front
    static [int] $requests
    static [int] $clicks
    static [string] $ControlTypeProperty='type'
    static [string] $AutomationIdProperty='id'
    static [string] $NameProperty='name'
    static [string] $ClassNameProperty='class'
    static [string] $Document='doc'
    static [string] $Button='button'
    static [string] $Pattern='fake'
    static [object] FromHandle([IntPtr]$h) {return [FakeTree]::win}
    static [IntPtr] GetForegroundWindow() {return [FakeTree]::front}
    static [bool] OwnedBy([IntPtr]$h,[IntPtr]$owner) {return ($h -eq 22 -and $owner -eq 11)}
    static [void] OpenPicker([object]$button,[IntPtr]$page) {[FakeTree]::requests++}
    FakeTree([object]$a,[object]$b) {}
}
# Use the production state transitions with only simulated surfaces and clock.
$loop=$src.Substring($src.IndexOf('$begin=[DateTime]::UtcNow'))
$loop=$loop.Replace('[WaveSetupWindow]','[FakeTree]').Replace('[System.Windows.Automation.PropertyCondition]','[FakeTree]').Replace('[System.Windows.Automation.InvokePattern]','[FakeTree]').Replace('[System.Windows.Automation.ElementNotAvailableException]','[System.InvalidOperationException]')
$loop=$loop.Replace('Get-Process -Id $pidOfWindow -ErrorAction SilentlyContinue','[pscustomobject]@{Path=if($case -eq ''nav-wrong-exe''){''E:\fixture\other.exe''}else{$env:WAVE_EXE}}').Replace('Start-Sleep -Milliseconds','Step-Fixture').Replace('[DateTime]::UtcNow','$clock.now').Replace('exit ','return ')
if($loop -match 'SendKeys|WaveSetupWindow|Get-Process|System.Windows.Automation|Add-Type|Start-Process'){throw 'unexpected live API'}
$run=[scriptblock]::Create($loop)
function Step-Fixture($delay) {
    $clock.now=$clock.now.AddMilliseconds($delay);$clock.t++
    if($clock.t -gt 450){throw 'timeout'}
    if($case -in 'stale','nav-stale' -and $clock.t -eq 3) {$win.Current.Name=$env:WAVE_MARKER}
    if(($case -in 'switch','nav-switch' -and $clock.t -eq 2) -or ($case -eq 'off-switch' -and $clock.t -eq 20)){[FakeTree]::front=[IntPtr]33}
    if($case -eq 'nav-prompt' -and $clock.t -eq 2){[FakeTree]::front=[IntPtr]22;$win.Current.ClassName='#32770';$win.Current.Name='Permissions'}
    if(([FakeTree]::requests -and $clock.t -ge 6) -or ($case.StartsWith('manual-') -and $clock.t -ge 4)) {
        [FakeTree]::front=[IntPtr]22
        $win.Current.ClassName='#32770'
        $win.Current.Name=if($case -in 'prompt','manual-prompt'){'Permissions'}else{'Select the extension directory.'}
    }
    if([FakeTree]::clicks) {[FakeTree]::front=[IntPtr]11}
}
function Address-Edit($w) {if($case -notin 'cold','nav-cold' -or $clock.t -gt 60){return 'verified address'}}
function Navigate-Once($w,$bar,$h) {if($case -in 'stale','nav-stale' -and $clock.t -lt 3){throw 'stale title'};$clock.nav++;return $case -notin 'focus','nav-focus'}
function Get-Value($item){return $item.value}
function Package-Listed($d,$id){if($navOnly){throw 'navigation-only must not inspect package listing'};if([FakeTree]::clicks){return 1};return 0}
function Developer-State($d){if($navOnly){throw 'navigation-only must not read developer state'};$clock.devReads++;if($case -eq 'flip-back' -and $clock.devReads -gt 1){return 'Off'};if($case -in 'off','off-switch','manual-off' -or ($case -eq 'off-then-on' -and $clock.t -lt 80) -or ($case -eq 'off' -and ($clock.t -lt 180 -or $clock.t -gt 220))){return 'Off'};if($case -eq 'unknown'){return 'Unknown'};return 'On'}
# Synthetic extension root only. Never read the real application directory.
$env:LOCALAPPDATA=Join-Path $PSScriptRoot ('wizard-qa-'+[Guid]::NewGuid().ToString('N'))
$target=Join-Path $env:LOCALAPPDATA 'WaveBar\Browser'
$null=New-Item -ItemType Directory -Path $target -ErrorAction Stop
$files='manifest.json','relay.js','worker.js','player.js'
try {
foreach($n in $files){
    $source=Join-Path $PSScriptRoot ('..\res\browser\'+$n)
    [Environment]::SetEnvironmentVariable("WAVE_FILE_$n",[IO.File]::ReadAllText($source))
    [IO.File]::Copy($source,(Join-Path $target $n))
}
$env:WAVE_AUTO_FOLDER='1'
if(!(Verified-Bundle $target)){throw 'fixture path rejected'}
function Find-Control($w,$prop,$name){
    if($navOnly){throw 'navigation-only must not search page controls'}
    if($case.StartsWith('manual-') -and [FakeTree]::front -eq 11) {return $null}
    return $fixtureButton
}
function Name-Box($w){if($navOnly){throw 'navigation-only must not inspect a picker'};return $fixtureBox}
function Set-Exact($item,$value,$h,$before){if($navOnly){throw 'navigation-only must not fill a picker'};$clock.fills++;$item.value=$value
    if($case -eq 'replaced'){[IO.File]::AppendAllText((Join-Path $target 'worker.js'),'//fixture')}
    return $true}
$env:WAVE_EXE='E:\fixture\chrome.exe';$env:WAVE_ONLY_PID='';$env:WAVE_PAGE='chrome://extensions/'
$env:WAVE_MARKER='WaveBar Music - QA-234';$firefox=$false
$element=[FakeTree];$type=[FakeTree]
foreach ($row in @(
    ('cold',0,1,1,1,1),('stale',0,1,1,1,1),('focus',6,1,0,0,0),('switch',4,1,0,0,0),
    ('off-then-on',0,1,1,1,1),('off-switch',4,1,0,0,0),('flip-back',8,1,0,0,0),('off',2,1,0,0,0),('unknown',8,1,0,0,0),('wrong-page',6,1,0,0,0),('prompt',8,1,1,0,0),
    ('isolated',3,1,1,1,0),('replaced',9,1,1,1,0),
    ('manual-fast',3,1,0,1,0),('manual-off',4,1,0,0,0),('manual-prompt',8,1,0,0,0),
    ('nav-ready',10,1,0,0,0),('nav-cold',10,1,0,0,0),('nav-stale',10,1,0,0,0),('nav-focus',6,1,0,0,0),
    ('nav-switch',4,1,0,0,0),('nav-prompt',4,1,0,0,0),('nav-wrong-page',6,1,0,0,0),('nav-wrong-exe',6,0,0,0,0),
    ('nav-guide-original',6,0,0,0,0),('nav-ambiguous-doc',8,1,0,0,0)
)) {
    # The tamper case changes its synthetic file; each scenario starts from a known bundle.
    [IO.File]::Copy((Join-Path $PSScriptRoot '..\res\browser\worker.js'),(Join-Path $target 'worker.js'),$true)
    $case=$row[0]
    $navOnly=$case.StartsWith("nav-")
    $env:WAVE_AUTO_FOLDER=if($case -eq 'isolated'){'0'}else{'1'}
    $clock=@{now=[DateTime]::UtcNow;t=0;nav=0;fills=0;devReads=0}
    $win=[pscustomobject]@{Current=@{ProcessId=123;Name=if($case -in 'stale','nav-stale'){'WaveBar Music - QA-2345'}elseif($case -eq 'nav-guide-original'){'WaveBar Music - initial guide'}else{$env:WAVE_MARKER+' - Google Chrome'}}}
    $doc=[pscustomobject]@{Current=@{IsOffscreen=$false};value=if($case -in 'wrong-page','nav-wrong-page'){'chrome://extensions/?other'}else{'chrome://extensions'}}
    $button=[pscustomobject]@{Current=@{IsOffscreen=$false;IsEnabled=$true;ControlType='button';Name='Select Folder';ProcessId=123}}
    $box=[pscustomobject]@{Current=@{ProcessId=123};value=''}
    $win | Add-Member ScriptMethod FindAll {param($s,$q) if([FakeTree]::front -eq 22){return $fixtureButton};if($case -eq 'nav-ambiguous-doc'){return @($fixtureDoc,$fixtureDoc)};return $fixtureDoc}
    $button | Add-Member ScriptMethod GetCurrentPattern {return $this}
    $button | Add-Member ScriptMethod Invoke {[FakeTree]::clicks++}
    $fixtureButton=$button; $fixtureDoc=$doc; $fixtureBox=$box
    [FakeTree]::win=$win;[FakeTree]::front=[IntPtr]11;[FakeTree]::requests=0;[FakeTree]::clicks=0
    $code=& $run
    $actual=@($code,$clock.nav,[FakeTree]::requests,$clock.fills,[FakeTree]::clicks) -join ','
    if ($actual -ne ($row[1..5] -join ',') -or ($case -in 'stale','nav-stale' -and $clock.t -lt 3) -or ($case -eq 'off-then-on' -and $clock.t -lt 80) -or ($case -eq 'off' -and ($clock.t -lt 180 -or $clock.t -gt 220))) {throw "$case got $actual"}
    if($navOnly -and $clock.devReads -ne 0){throw "developer mode read during navigation $case"}
    "PASS $case ($actual)"
}
} finally {
    foreach($n in $files){[IO.File]::Delete((Join-Path $target $n))}
    [IO.Directory]::Delete($target)
    [IO.Directory]::Delete((Join-Path $env:LOCALAPPDATA 'WaveBar'))
    [IO.Directory]::Delete($env:LOCALAPPDATA)
}
