# Standalone synthetic test. No browser, UI automation, registry, host or real picker.
$ErrorActionPreference='Stop'
$src=[IO.File]::ReadAllText((Join-Path $PSScriptRoot '..\res\browser\setup.ps1'))
$rust=[IO.File]::ReadAllText((Join-Path $PSScriptRoot '..\src\web_music.rs'))
$tokens=$null; $errors=$null
$ast=[System.Management.Automation.Language.Parser]::ParseInput($src,[ref]$tokens,[ref]$errors)
if ($errors.Count) {throw $errors[0]}
$allow='Marker-Title','Same-Page','Same-LiteralFolder','Marker-Address','Visible','Folder-Button','Known-ExtensionFolderTitle','Can-PrefillManualPicker','Picker-WaitExpired','Verified-Bundle','Allowed-NavigationPage','Select-OwnedTab'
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
# One selected browser handles one launch; Firefox uses two positional targets.
$cmd=$rust.Substring($rust.IndexOf('fn browser_setup_tabs('));$cmd=$cmd.Substring(0,$cmd.IndexOf([char]10+'}'))
if (!$cmd.Contains('Command::new(exe)') -or !$cmd.Contains('if browser!=Browser::Firefox {command.arg("--new-window");}') -or
    !$cmd.Contains('command.arg(guide).arg(second);') -or $cmd.Contains('spawn(') -or $rust.Contains('fn open_extensions(') -or $rust.Contains('fn browser_window(')) {throw 'grouped launch contract'}
if (!$rust.Contains('browser_setup_tabs(browser,exe,&guide,file.as_os_str()).spawn()?;') -or
    !$rust.Contains('browser_setup_tabs(browser,exe,&guide,std::ffi::OsStr::new(browser.page())).spawn()?;') -or
    !$src.Contains('if ($node.Current.ControlType -eq $type::Document) {break}') -or
    !$src.Contains('if ($found) {return $null}') -or
    !$src.Contains('if (!(Address-Edit $win $env:WAVE_PAIR_GUIDE)) {continue}') -or
    ([regex]::Matches($src,'\.selection\.Select\(\)')).Count -ne 1) {throw 'owned-tab handoff contract'}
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
    static [long] $inputTick
    static [long] InputStamp(){return [FakeTree]::inputTick}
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
    if ($case.StartsWith('nav-pair-') -and $clock.nav -gt 0) {
        $win.Current.Name='Extensions - browser'
        $fixtureMarkerTab.tab.Current.Name='Extensions'
        if ($case -in 'nav-pair-user-input','nav-pair-marker-first-input') {[FakeTree]::inputTick=42}
        if ($case -eq 'nav-pair-return-title-changed') {$fixtureGuideTab.tab.Current.Name='Other title'}
    }
    if ($case -eq 'nav-pair-early-leave' -and $clock.t -ge 5) {[FakeTree]::front=[IntPtr]33}
    if ($case -eq 'nav-pair-user-left' -and $clock.markerSelects -gt 0) {[FakeTree]::front=[IntPtr]33}
    if ($case -eq 'nav-pair-other-tab' -and $clock.markerSelects -gt 0) {$win.Current.Name='Other tab - browser'}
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
function Pair-Foreground([IntPtr]$h) {return [FakeTree]::front -eq $h}
function Same-TabStrip($a,$b) {return $a -ceq $b}
function Find-OwnedTab($w,$label) {
    if ($label -ceq $env:WAVE_PAIR_TITLE) {
        if ($case -eq 'nav-pair-marker-first-missing-guide') {return $null}
        if ($case -eq 'nav-pair-marker-first-claim-input') {[FakeTree]::inputTick=42}
        return $fixtureGuideTab
    }
    if ($case -eq 'nav-pair-marker-missing') {return $null}
    if ($case -in 'nav-pair-cold','nav-pair-early-leave' -and $clock.t -lt 12) {return $null}
    return $fixtureMarkerTab
}
function Address-Edit($w,[string]$expected=$env:WAVE_MARKER_FILE) {
    if ($case -eq 'nav-pair-slow-bar' -and $expected -cne $env:WAVE_PAIR_GUIDE -and $clock.t -lt 65) {return $null}
    if ($case -eq 'nav-pair-wrong-guide' -and $expected -ceq $env:WAVE_PAIR_GUIDE) {return $null}
    if ($case -eq 'nav-pair-marker-first-wrong-address' -and $expected -cne $env:WAVE_PAIR_GUIDE) {return $null}
    if($case -notin 'cold','nav-cold' -or $clock.t -gt 60){return 'verified address'}}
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
    ('nav-guide-original',6,0,0,0,0),('nav-ambiguous-doc',8,1,0,0,0),
    ('nav-pair-ready',10,1,0,0,0),('nav-pair-cold',10,1,0,0,0),('nav-pair-user-input',10,1,0,0,0),
    ('nav-pair-wrong-strip',6,0,0,0,0),('nav-pair-marker-missing',6,0,0,0,0),('nav-pair-wrong-guide',6,0,0,0,0),
    ('nav-pair-user-left',4,0,0,0,0),('nav-pair-other-tab',4,0,0,0,0),('nav-pair-wrong-tab-title',6,0,0,0,0),
    ('nav-pair-slow-bar',10,1,0,0,0),('nav-pair-early-leave',4,0,0,0,0),('nav-pair-return-title-changed',10,1,0,0,0),
    ('nav-pair-marker-first',10,1,0,0,0),('nav-pair-marker-first-missing-guide',10,1,0,0,0),
    ('nav-pair-marker-first-wrong-strip',10,1,0,0,0),('nav-pair-marker-first-input',10,1,0,0,0),
    ('nav-pair-marker-first-claim-input',10,1,0,0,0),('nav-pair-marker-first-unselected',10,1,0,0,0),
    ('nav-pair-marker-first-wrong-guide-title',10,1,0,0,0),('nav-pair-marker-first-wrong-address',6,0,0,0,0)
)) {
    # The tamper case changes its synthetic file; each scenario starts from a known bundle.
    [IO.File]::Copy((Join-Path $PSScriptRoot '..\res\browser\worker.js'),(Join-Path $target 'worker.js'),$true)
    $case=$row[0]
    $navOnly=$case.StartsWith("nav-")
    $env:WAVE_AUTO_FOLDER=if($case -eq 'isolated'){'0'}else{'1'}
    $clock=@{now=[DateTime]::UtcNow;t=0;nav=0;fills=0;devReads=0}
    $env:WAVE_PAIR_TITLE=''; $env:WAVE_PAIR_GUIDE=''
    $clock.markerSelects=0;$clock.guideSelects=0;[FakeTree]::inputTick=41
    $win=[pscustomobject]@{Current=@{ProcessId=123;Name=if($case -in 'stale','nav-stale'){'WaveBar Music - QA-2345'}elseif($case -eq 'nav-guide-original'){'WaveBar Music - initial guide'}else{$env:WAVE_MARKER+' - Google Chrome'}}}
    if ($case.StartsWith('nav-pair-')) {
        $env:WAVE_PAIR_TITLE='WaveBar Music - QA-guide-789'; $env:WAVE_PAIR_GUIDE='E:\QA folder\Guide.html'
        $win.Current.Name=$env:WAVE_PAIR_TITLE+' - Google Chrome'
        $guideSelection=[pscustomobject]@{Current=@{IsSelected=$true}}
        $markerSelection=[pscustomobject]@{Current=@{IsSelected=$false}}
        $guideSelection | Add-Member ScriptMethod Select {$clock.guideSelects++;$this.Current.IsSelected=$true;$markerSelection.Current.IsSelected=$false}
        $markerSelection | Add-Member ScriptMethod Select {$clock.markerSelects++;$this.Current.IsSelected=$true;$guideSelection.Current.IsSelected=$false;$win.Current.Name=$env:WAVE_MARKER+' - Google Chrome'}
        $fixtureGuideTab=@{tab=@{Current=@{Name=$env:WAVE_PAIR_TITLE;IsOffscreen=$false;IsEnabled=$true}};strip='our strip';selection=$guideSelection}
        $fixtureMarkerTab=@{tab=@{Current=@{Name=$env:WAVE_MARKER;IsOffscreen=$false;IsEnabled=$true}};strip='our strip';selection=$markerSelection}
        if ($case.StartsWith('nav-pair-marker-first')) {
            $win.Current.Name=$env:WAVE_MARKER+' - Google Chrome'
            $guideSelection.Current.IsSelected=$false
            $markerSelection.Current.IsSelected=$true
        }
        if ($case -in 'nav-pair-wrong-strip','nav-pair-marker-first-wrong-strip') {$fixtureMarkerTab.strip='different strip'}
        if ($case -eq 'nav-pair-marker-first-unselected') {$markerSelection.Current.IsSelected=$false}
        if ($case -eq 'nav-pair-marker-first-wrong-guide-title') {$fixtureGuideTab.tab.Current.Name='Other title'}
        if ($case -eq 'nav-pair-wrong-tab-title') {$fixtureMarkerTab.tab.Current.Name='Other tab'}
    }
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
    if ($case.StartsWith('nav-pair-')) {
        $wantMarker=[int]($case -in 'nav-pair-ready','nav-pair-cold','nav-pair-user-input','nav-pair-user-left','nav-pair-other-tab','nav-pair-return-title-changed','nav-pair-slow-bar')
        $wantGuide=[int]($case -in 'nav-pair-ready','nav-pair-cold','nav-pair-slow-bar','nav-pair-marker-first')
        if ($clock.markerSelects -ne $wantMarker -or $clock.guideSelects -ne $wantGuide) {throw "$case selected unexpected tabs ($($clock.markerSelects),$($clock.guideSelects))"}
    }
    "PASS $case ($actual)"
}
} finally {
    foreach($n in $files){[IO.File]::Delete((Join-Path $target $n))}
    [IO.Directory]::Delete($target)
    [IO.Directory]::Delete((Join-Path $env:LOCALAPPDATA 'WaveBar'))
    [IO.Directory]::Delete($env:LOCALAPPDATA)
}
