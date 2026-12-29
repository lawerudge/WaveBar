# Only an explicitly requested, verified Chromium package may be selected.
# Never toggle developer mode or interact with permission prompts.
# Navigation-only means one explicit new marker -> verified manager, never a package action.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName WindowsBase,UIAutomationClient,UIAutomationTypes,System.Windows.Forms
$element = [System.Windows.Automation.AutomationElement]
$type = [System.Windows.Automation.ControlType]
$scope = [System.Windows.Automation.TreeScope]::Descendants
Add-Type -ReferencedAssemblies @($element.Assembly.Location,$type.Assembly.Location,[System.Windows.DependencyObject].Assembly.Location) -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Automation;
public static class WaveSetupWindow {
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [StructLayout(LayoutKind.Sequential)] private struct LastInput { public uint Size, Tick; }
  [DllImport("user32.dll")] private static extern bool GetLastInputInfo(ref LastInput input);
  public static long InputStamp() {
    var input=new LastInput(); input.Size=(uint)Marshal.SizeOf(typeof(LastInput));
    return GetLastInputInfo(ref input) ? (long)input.Tick : -1;
  }
  [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr hwnd, int cmd);
  public static bool OwnedBy(IntPtr hwnd, IntPtr owner) {
    for (int i=0; i<10 && hwnd!=IntPtr.Zero; ++i) {
      hwnd=GetWindow(hwnd,4); // GW_OWNER; accept intermediate broker windows
      if (hwnd==owner) return true;
    }
    return false;
  }
  public static void OpenPicker(AutomationElement button, IntPtr page) {
    // Invoke may block until the modal dialog closes. Keep the observation
    // thread free to prefill the folder while the picker is actually open.
    Thread t=new Thread(delegate() {
      try {
        if (GetForegroundWindow()!=page || !button.Current.IsEnabled || button.Current.IsOffscreen) return;
        ((InvokePattern)button.GetCurrentPattern(InvokePattern.Pattern)).Invoke();
      } catch { }
    });
    t.IsBackground=true; t.SetApartmentState(ApartmentState.MTA); t.Start();
  }
}
'@
function Find-Control($root,$property,$value) {
    if (!$root) {return $null}
    $root.FindFirst($scope, [System.Windows.Automation.PropertyCondition]::new($property,$value))
}
function Get-Value($item) {
    try {return [string]$item.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value} catch {return ''}
}
function Set-Exact($item,[string]$value,[IntPtr]$hwnd,[string]$expected) {
    if (!$item -or $item.Current.IsOffscreen -or !$item.Current.IsEnabled -or [WaveSetupWindow]::GetForegroundWindow() -ne $hwnd) {return $false}
    try {
        $p=$item.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
        if ($p.Current.IsReadOnly -or $p.Current.Value -cne $expected -or [WaveSetupWindow]::GetForegroundWindow() -ne $hwnd) {return $false}
        $p.SetValue($value)
        return [string]::Equals((Get-Value $item),$value,[StringComparison]::OrdinalIgnoreCase)
    } catch {return $false}
}
function Same-Page([string]$a,[string]$b) {
    return $b -and ($a -ceq $b -or ($b.EndsWith('/') -and $a -ceq $b.Substring(0,$b.Length-1)))
}
# Inspect only native toolbar fields. A document may contain edits or even
# its own toolbars. Walk all the way back to this exact window before use.
function Address-Edit($window,[string]$expected=$env:WAVE_MARKER_FILE) {
    $found=$null
    foreach ($kind in $type::Edit,$type::ComboBox) {
        $nodes=$window.FindAll($scope,[System.Windows.Automation.PropertyCondition]::new($element::ControlTypeProperty,$kind))
        foreach ($edit in $nodes) {
            if (!(Visible $edit) -or $edit.Current.ProcessId -ne $window.Current.ProcessId) {continue}
            if (!(Marker-Address (Get-Value $edit) $expected)) {continue}
            $node=$edit; $tool=$false
            for ($i=0;$i -lt 24 -and $node;$i++) {
                if ($node.Current.ControlType -eq $type::Document) {break}
                if ([System.Windows.Automation.Automation]::Compare($node,$window)) {
                    if ($tool) {
                        if ($found) {return $null}
                        $found=$edit
                    }
                    break
                }
                if ($node.Current.ControlType -eq $type::ToolBar -or $node.Current.AutomationId -match 'urlbar|addressEdit|omnibox' -or $node.Current.ClassName -match 'Omnibox') {$tool=$true}
                $node=[System.Windows.Automation.TreeWalker]::RawViewWalker.GetParent($node)
            }
        }
        if ($found) {return $found}
    }
    return $null
}
function Marker-Title([string]$name,[string]$marker) {
    return $marker -and ($name -ceq $marker -or $name.StartsWith("$marker - ",[StringComparison]::Ordinal) -or
        $name.StartsWith("$marker $([char]0x2014) ",[StringComparison]::Ordinal) -or $name.StartsWith("$marker $([char]0x2013) ",[StringComparison]::Ordinal))
}
# Only a unique native tab under this exact browser window is eligible. A
# tab/list embedded by a web page is never browser chrome, even with its name.
function Find-OwnedTab($win,[string]$title) {
    $found=$null
    try {
        $items=$win.FindAll($scope,[System.Windows.Automation.PropertyCondition]::new($element::ControlTypeProperty,$type::TabItem))
        foreach ($item in $items) {
            if (!(Visible $item) -or $item.Current.ProcessId -ne $win.Current.ProcessId -or !(Marker-Title $item.Current.Name $title)) {continue}
            $node=$item; $strip=$null
            for ($i=0;$i -lt 24 -and $node;$i++) {
                if ($node.Current.ControlType -eq $type::Document) {break}
                if ([System.Windows.Automation.Automation]::Compare($node,$win)) {
                    if ($strip) {
                        if ($found) {return $null}
                        $pattern=$item.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern)
                        $found=[pscustomobject]@{tab=$item;selection=$pattern;strip=$strip}
                    }
                    break
                }
                if (!$strip -and $node.Current.ControlType -eq $type::Tab) {$strip=$node}
                $node=[System.Windows.Automation.TreeWalker]::RawViewWalker.GetParent($node)
            }
        }
        return $found
    } catch {return $null}
}
function Same-TabStrip($a,$b) {return [System.Windows.Automation.Automation]::Compare($a,$b)}
function Pair-Foreground([IntPtr]$hwnd) {return [WaveSetupWindow]::GetForegroundWindow() -eq $hwnd}
function Select-OwnedTab($from,$to,[string]$title,[IntPtr]$hwnd) {
    try {
        if (!$from -or !$to -or !(Visible $from.tab) -or !(Visible $to.tab) -or
            !(Pair-Foreground $hwnd) -or !(Same-TabStrip $from.strip $to.strip) -or
            !$from.selection.Current.IsSelected -or $to.selection.Current.IsSelected -or
            !(Marker-Title $to.tab.Current.Name $title) -or !(Pair-Foreground $hwnd)) {return $false}
        $to.selection.Select()
        return $true
    } catch {return $false}
}
function Own-Focus($win,$bar,[IntPtr]$hwnd) {
    return (Visible $bar) -and $bar.Current.HasKeyboardFocus -and
        $bar.Current.ProcessId -eq $win.Current.ProcessId -and
        (Marker-Title $win.Current.Name $env:WAVE_MARKER) -and
        [System.Windows.Automation.Automation]::Compare($element::FocusedElement,$bar) -and
        [WaveSetupWindow]::GetForegroundWindow() -eq $hwnd
}
function Navigate-Once($win,$bar,[IntPtr]$hwnd) {
    if ([WaveSetupWindow]::GetForegroundWindow() -ne $hwnd -or !(Marker-Title $win.Current.Name $env:WAVE_MARKER)) {return $false}
    $bar.SetFocus()
    # Focus notification and the expanded file URI arrive asynchronously.
    for ($i=0;$i -lt 20;$i++) {
        if ([WaveSetupWindow]::GetForegroundWindow() -ne $hwnd) {return $false}
        if (Own-Focus $win $bar $hwnd) {break}
        Start-Sleep -Milliseconds 40
    }
    if (!(Own-Focus $win $bar $hwnd) -or !(Marker-Address (Get-Value $bar) $env:WAVE_MARKER_FILE)) {return $false}
    $value=$bar.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
    if ($value.Current.IsReadOnly) {return $false}
    $value.SetValue($env:WAVE_PAGE)
    for ($i=0;$i -lt 20;$i++) {
        if (!(Own-Focus $win $bar $hwnd)) {return $false}
        if (Same-Page (Get-Value $bar) $env:WAVE_PAGE) {
            if ([System.Windows.Forms.Control]::ModifierKeys -ne [System.Windows.Forms.Keys]::None -or !(Own-Focus $win $bar $hwnd)) {return $false}
            # One navigation Enter, never sent to a picker, page, or prompt.
            [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
            return $true
        }
        Start-Sleep -Milliseconds 40
    }
    return $false
}
function Visible($e) {return $e -and !$e.Current.IsOffscreen -and $e.Current.IsEnabled}
function Name-Box($window) {
    # Common Item Dialogs can have multiple controls with the same template ID;
    # the first is sometimes a hidden stale widget. Inspect all, never type by coordinates.
    foreach ($id in 'FolderNameControlHost','FileNameControlHost','1148','1152','1001') {
        $nodes=$window.FindAll($scope,[System.Windows.Automation.PropertyCondition]::new($element::AutomationIdProperty,$id))
        foreach ($node in $nodes) {
            $edits=if ($node.Current.ControlType -eq $type::Edit) {@($node)} else {
                @($node.FindAll($scope,[System.Windows.Automation.PropertyCondition]::new($element::ControlTypeProperty,$type::Edit)))
            }
            foreach ($edit in $edits) {
                if (!(Visible $edit)) {continue}
                if ($id -ne '1001' -or $edit.Current.Name -match '^(File name|Folder|Имя файла|Папка)(:|$)') {
                    try {
                        $v=$edit.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
                        if (!$v.Current.IsReadOnly) {return $edit}
                    } catch {}
                }
            }
        }
    }
    return $null
}
function Known-ExtensionFolderTitle([string]$s) {
    # A user can click Load unpacked before the observer sees the button.
    # Accept only explicitly identified extension-folder dialogs in that case.
    return $s.Trim() -in 'Выберите каталог расширения','Выберите папку расширения','Select the extension directory','Select the extension directory.','Select extension directory'
}
# A manually opened picker may arrive before the first observer invocation.
# Only prefill: an explicit user click on this dialog completes installation.
function Can-PrefillManualPicker($readyAt,$now,[string]$title,$firefox) {
    return !$firefox -and $readyAt -and $now -ge $readyAt -and
        $now -le $readyAt.AddSeconds(3) -and (Known-ExtensionFolderTitle $title)
}
function Same-LiteralFolder([string]$a,[string]$b) {
    if (!$a -or !$b -or ![IO.Path]::IsPathRooted($a) -or ![IO.Path]::IsPathRooted($b)) {return $false}
    return [string]::Equals($a.Replace('/','\').TrimEnd('\'),$b.Replace('/','\').TrimEnd('\'),[StringComparison]::OrdinalIgnoreCase)
}
function Marker-Address([string]$address,[string]$expected) {
    if (!$expected -or !$address) {return $false}
    if ($address.StartsWith('file:',[StringComparison]::OrdinalIgnoreCase)) {
        try {$u=[Uri]$address;if (!$u.IsFile -or $u.Query -or $u.Fragment -or ($u.Host -and $u.Host -ine 'localhost')) {return $false};$address=$u.LocalPath}
        catch {return $false}
    }
    return Same-LiteralFolder $address $expected
}
function Compatible-FolderText([string]$existing,[string]$target,[string]$shownFolder) {
    if (!$existing -or (Same-LiteralFolder $existing $target)) {return $true}
    # A short value like "Browser" is unambiguous ONLY if the shell itself
    # identifies that exact directory; never replace any other user-entered name.
    return $existing -ieq [IO.Path]::GetFileName($target) -and (Same-LiteralFolder $shownFolder $target)
}
function Shown-Folder($win,[string]$target) {
    $bars=$win.FindAll($scope,[System.Windows.Automation.PropertyCondition]::new($element::ControlTypeProperty,$type::ToolBar))
    foreach ($bar in $bars) {
        if ($bar.Current.IsOffscreen) {continue}
        $n=$bar.Current.Name
        if ($n -match '^(?:Address|Адрес):\s*(.+)$') {
            $value=$Matches[1]
            if (Same-LiteralFolder $value $target) {return $value}
        }
    }
    return ''
}
function Picker-WaitExpired($sent,$now) {return $now -gt $sent.AddSeconds(22)}
function Verified-Bundle([string]$path) {
    # A missing/unreadable file is an integrity failure too, not the generic
    # picker fallback (which can offer a path for manual installation).
    try {
        $expected=Join-Path $env:LOCALAPPDATA 'WaveBar\Browser'
        if ($path -ine $expected -or $env:WAVE_AUTO_FOLDER -cne '1') {return $false}
        foreach ($item in @($path,(Split-Path -Parent $path))) {
            if ((Get-Item -LiteralPath $item -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {return $false}
        }
        foreach ($name in 'manifest.json','worker.js','relay.js','player.js') {
            $file=Join-Path $path $name
            $data=[Environment]::GetEnvironmentVariable("WAVE_FILE_$name")
            $info=Get-Item -LiteralPath $file -Force
            if (!$data -or ($info.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
                $info.Length -ne [Text.Encoding]::UTF8.GetByteCount($data) -or
                ![string]::Equals([IO.File]::ReadAllText($file),$data,[StringComparison]::Ordinal)) {return $false}
        }
        return $true
    } catch {return $false}
}
function Folder-Button($button) {
    return (Visible $button) -and ($button.Current.Name -replace '&','').Trim() -in 'Select Folder','Выбор папки','Выбрать папку'
}
function Developer-State($doc) {
    foreach ($id in 'devMode','devModeToggle','devModeSwitch') {
        $toggle=Find-Control $doc $element::AutomationIdProperty $id
        if (Visible $toggle) {
            try {return $toggle.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Current.ToggleState.ToString()} catch {}
        }
    }
    foreach ($name in 'Режим разработчика','Developer mode') {
        $toggle=Find-Control $doc $element::NameProperty $name
        if (Visible $toggle) {
            try {return $toggle.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Current.ToggleState.ToString()} catch {}
        }
    }
    return 'Unknown'
}
function Package-Listed($doc,[string]$id) {
    # Return 1 only when the fixed packaged identity is displayed; a name
    # alone is never reported as a verified installation or host connection.
    $name=Find-Control $doc $element::NameProperty 'WaveBar Music'
    if (!$name) {return 0}
    if (Find-Control $doc $element::AutomationIdProperty $id) {return 1}
    $text=$doc.FindAll($scope,[System.Windows.Automation.PropertyCondition]::new($element::ControlTypeProperty,$type::Text))
    foreach ($n in $text) {
        if ($n.Current.Name -match ('(?:^|[\s:])'+[regex]::Escape($id)+'(?:$|\s)')) {return 1}
    }
    return 2
}
function Allowed-NavigationPage([string]$page) {
    return $page -cin 'chrome://extensions/','edge://extensions/','browser://extensions/','opera://extensions/','brave://extensions/','about:debugging#/runtime/this-firefox'
}
$navOnly=$env:WAVE_NAV_ONLY -ceq '1'
if ($navOnly -and !(Allowed-NavigationPage $env:WAVE_PAGE)) {exit 6}
$folder=[IO.Path]::GetFullPath($env:WAVE_FOLDER)
if (!$navOnly) {
    foreach ($f in 'manifest.json','player.js','worker.js','relay.js') {
        try {if (!(Test-Path -LiteralPath (Join-Path $folder $f) -PathType Leaf)) {exit 9}} catch {exit 9}
    }
}
$firefox=$env:WAVE_PAGE -ceq 'about:debugging#/runtime/this-firefox'
$target=if ($firefox) {Join-Path $folder 'manifest.json'} else {$folder}
$id=if ($firefox) {'music@wavebar.local'} else {'fjcnlgjiijcbmlcfpddbdiloihcmedjd'}
$names=if ($firefox) {
    'Load Temporary Add-on...', 'Load Temporary Add-on…', 'Load Temporary Add-on', 'Загрузить временное дополнение…', 'Загрузить временное дополнение...'
} else {'Load unpacked','Загрузить распакованное расширение','Загрузить распакованное'}
$begin=[DateTime]::UtcNow
$limit=$begin.AddSeconds($(if($navOnly){42}else{90}))
$pageH=[IntPtr]::Zero; $picker=[IntPtr]::Zero
$opened=$false; $asked=$false; $filled=$false; $attempted=$false; $navigated=$false
$pairGuide=$null; $pairMarker=$null; $pairPending=$false; $pairUntil=$null; $seenGuideH=[IntPtr]::Zero; $inputStamp=-1
$leftPickerAt=$null; $askedAt=$null; $candidateAt=$null; $pagePid=0
$deadline=$begin.AddSeconds(25); $developerBy=$null; $observedManagerAt=$null; $manualPicker=$false
while ([DateTime]::UtcNow -lt $limit) {
    Start-Sleep -Milliseconds 160
    $now=[DateTime]::UtcNow
    if (!$opened -and $now -gt $deadline) {exit 6}
    if ($asked -and !$picker.ToInt64() -and (Picker-WaitExpired $askedAt $now)) {exit 8}
    $front=[WaveSetupWindow]::GetForegroundWindow()
    if ($seenGuideH.ToInt64() -and $front -ne $seenGuideH) {exit 4}
    if (!$front.ToInt64()) {if ($pageH.ToInt64()) {exit 4};continue}
    try {
        $win=$element::FromHandle($front)
        if (!$win) {if ($pageH.ToInt64()) {exit 4};continue}
        $pidOfWindow=$win.Current.ProcessId
        $proc=Get-Process -Id $pidOfWindow -ErrorAction SilentlyContinue
        if (!$proc -or $proc.Path -ine $env:WAVE_EXE -or ($pagePid -and $pagePid -ne $pidOfWindow)) {
            if ($pageH.ToInt64()) {exit 4}
            continue
        }
        if (!$pageH.ToInt64()) {
            if ($env:WAVE_ONLY_PID -and $pidOfWindow -ne [int]$env:WAVE_ONLY_PID) {continue}
            if ($seenGuideH.ToInt64() -and !(Marker-Title $win.Current.Name $env:WAVE_PAIR_TITLE)) {exit 4}
            if ($navOnly -and $env:WAVE_PAIR_TITLE -and $env:WAVE_PAIR_GUIDE -and
                (Marker-Title $win.Current.Name $env:WAVE_PAIR_TITLE)) {
                if (!(Address-Edit $win $env:WAVE_PAIR_GUIDE)) {continue}
                $seenGuideH=$front
                $guide=Find-OwnedTab $win $env:WAVE_PAIR_TITLE
                $markerTab=Find-OwnedTab $win $env:WAVE_MARKER
                if (!$guide -or !$markerTab) {continue}
                if (!(Marker-Title $win.Current.Name $env:WAVE_PAIR_TITLE) -or !(Address-Edit $win $env:WAVE_PAIR_GUIDE)) {exit 4}
                if (!(Select-OwnedTab $guide $markerTab $env:WAVE_MARKER $front)) {exit 6}
                $pairGuide=$guide; $pairMarker=$markerTab; $pairPending=$true
                $pageH=$front; $pagePid=$pidOfWindow; $pairUntil=$now.AddSeconds(5)
                continue
            }
            if (!(Marker-Title $win.Current.Name $env:WAVE_MARKER)) {continue}
            $pageH=$front; $pagePid=$pidOfWindow
        }
        if ($pairPending) {
            if ($front -ne $pageH) {exit 4}
            if ($now -gt $pairUntil) {exit 6}
            if (Marker-Title $win.Current.Name $env:WAVE_PAIR_TITLE) {continue}
            if (!(Marker-Title $win.Current.Name $env:WAVE_MARKER)) {exit 4}
            $pairPending=$false
        }
        if (!$attempted) {
            if ($front -ne $pageH -or !(Marker-Title $win.Current.Name $env:WAVE_MARKER)) {exit 4}
            $bar=Address-Edit $win
            if (!$bar) {continue} # cold start: retry observation, never the input
            # A browser may initially foreground our marker rather than the
            # first (guide) tab. Retain its sibling only when both freshly
            # tagged tabs are verified in the same native strip, with the
            # known marker selected and its exact local address still visible.
            if ($navOnly -and !$pairGuide -and $env:WAVE_PAIR_TITLE -and $env:WAVE_PAIR_GUIDE) {
                $claimStamp=[WaveSetupWindow]::InputStamp()
                $guide=Find-OwnedTab $win $env:WAVE_PAIR_TITLE
                $markerTab=Find-OwnedTab $win $env:WAVE_MARKER
                if ($guide -and $markerTab -and $claimStamp -ge 0 -and
                    (Same-TabStrip $guide.strip $markerTab.strip) -and
                    (Marker-Title $guide.tab.Current.Name $env:WAVE_PAIR_TITLE) -and
                    (Marker-Title $markerTab.tab.Current.Name $env:WAVE_MARKER) -and
                    $markerTab.selection.Current.IsSelected -and !$guide.selection.Current.IsSelected -and
                    (Pair-Foreground $front) -and (Marker-Title $win.Current.Name $env:WAVE_MARKER) -and
                    (Address-Edit $win $env:WAVE_MARKER_FILE) -and $claimStamp -eq [WaveSetupWindow]::InputStamp()) {
                    $pairGuide=$guide; $pairMarker=$markerTab
                }
            }
            $attempted=$true
            if (!(Navigate-Once $win $bar $front)) {exit 6}
            if ($pairGuide) {$inputStamp=[WaveSetupWindow]::InputStamp()}
            $navigated=$true; $deadline=[DateTime]::UtcNow.AddSeconds(16)
            continue
        }
        if ($front -ne $pageH) {
            if ($navOnly -or !$opened -or $leftPickerAt) {exit 4}
            if ($win.Current.ClassName -ne '#32770' -or ![WaveSetupWindow]::OwnedBy($front,$pageH)) {exit 4}
            if (!$firefox -and !(Known-ExtensionFolderTitle $win.Current.Name)) {exit 8}
            if (!$asked) {
                if (!(Can-PrefillManualPicker $observedManagerAt $now $win.Current.Name $firefox)) {exit 4}
                $asked=$true; $askedAt=$now; $manualPicker=$true
            }
            if ($picker.ToInt64() -and $picker -ne $front) {exit 4}
            if (!$candidateAt) {$candidateAt=[DateTime]::UtcNow}
            if (!$filled -and [DateTime]::UtcNow -gt $candidateAt.AddSeconds(18)) {exit 8}
            $select=$null
            foreach ($btn in $win.FindAll($scope,[System.Windows.Automation.PropertyCondition]::new($element::AutomationIdProperty,'1'))) {
                if ($btn.Current.ControlType -eq $type::Button -and !$btn.Current.IsOffscreen) {$select=$btn;break}
            }
            $box=Name-Box $win
            if (!$box -and (Known-ExtensionFolderTitle $win.Current.Name)) {
                foreach ($edit in $win.FindAll($scope,[System.Windows.Automation.PropertyCondition]::new($element::ControlTypeProperty,$type::Edit))) {
                    if ((Visible $edit) -and $edit.Current.Name -match '^(Папка|Folder):?$') {$box=$edit;break}
                }
            }
            # A *verified* picker requires all of: selected executable, owner,
            # extensions page, actual file-name edit, standard OK and browsing
            # surface. Never treat a permissions or credentials dialog as one.
            $items=Find-Control $win $element::ClassNameProperty 'SHELLDLL_DefView'
            if (!$items) {$items=Find-Control $win $element::AutomationIdProperty 'ItemsView'}
            if (!$items) {$items=Find-Control $win $element::ClassNameProperty 'UIItemsView'}
            if (!$items -or !$box -or !$select -or $select.Current.ControlType -ne $type::Button) {continue}
            $picker=$front
            if ($filled) {continue}
            if (!(Known-ExtensionFolderTitle $win.Current.Name) -and !$firefox) {exit 8}
            # Do not even offer an unverified path. The second verification just
            # before the action remains necessary if the bundle changes in between.
            if (!$firefox -and $env:WAVE_AUTO_FOLDER -ceq '1' -and !(Verified-Bundle $target)) {exit 9}
            $existing=Get-Value $box
            if ($existing -and $existing -ine $target) {
                if ($firefox -or !(Known-ExtensionFolderTitle $win.Current.Name)) {exit 8}
                if (!(Compatible-FolderText $existing $target (Shown-Folder $win $target))) {exit 8}
            }
            if ($box.Current.ProcessId -ne $pagePid -or [WaveSetupWindow]::GetForegroundWindow() -ne $front) {exit 4}
            if (!$firefox -and !(Folder-Button $select)) {exit 8}
            if ((Get-Value $box) -cne $existing) {exit 8}
            # ValuePattern targets the verified field without forcing keyboard focus.
            $filled=$true
            if (!(Set-Exact $box $target $front $existing)) {exit 8}
            if ($firefox -or $manualPicker -or $env:WAVE_AUTO_FOLDER -cne '1') {exit 3}
            Start-Sleep -Milliseconds 180
            if (!(Verified-Bundle $target)) {exit 9}
            if (!(Folder-Button $select)) {exit 8}
            $action=$select.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
            if ($win.Current.ProcessId -ne $pidOfWindow -or $select.Current.ProcessId -ne $pidOfWindow -or
                ![WaveSetupWindow]::OwnedBy($front,$pageH) -or !(Known-ExtensionFolderTitle $win.Current.Name) -or
                (Get-Value $box) -ine $target -or [WaveSetupWindow]::GetForegroundWindow() -ne $front) {exit 8}
            # Exactly once. Only Package-Listed can report a verified result.
            $action.Invoke()
            continue
        }
        # An edited omnibox is not proof of navigation. Only a visible document
        # at the exact manager URL may supply the controls we act on.
        $doc=$null
        foreach ($candidate in $win.FindAll($scope,[System.Windows.Automation.PropertyCondition]::new($element::ControlTypeProperty,$type::Document))) {
            if ($candidate.Current.IsOffscreen) {continue}
            if ($doc) {exit 8}
            $doc=$candidate
        }
        if (!$doc -or !(Same-Page (Get-Value $doc) $env:WAVE_PAGE)) {
            if ($opened) {exit 4}
            continue
        }
        # As soon as the manager is verified, restore the guide only if its
        # exact tab survives and the user hasn't started interacting. Never
        # inspect the manager contents or confirm anything in navigation mode.
        if ($navOnly) {
            if ($pairGuide -and $inputStamp -ge 0 -and $inputStamp -eq [WaveSetupWindow]::InputStamp()) {
                [void](Select-OwnedTab $pairMarker $pairGuide $env:WAVE_PAIR_TITLE $front)
            }
            exit 10
        }
        if (!$opened) {$opened=$true; $readyBy=[DateTime]::UtcNow.AddSeconds(8)}
        $listed=Package-Listed $doc $id
        if ($listed -eq 1) {exit 0}
        if ($listed -eq 2) {exit 7}
        if ($picker.ToInt64()) {
            if (!$leftPickerAt) {$leftPickerAt=[DateTime]::UtcNow}
            if ([DateTime]::UtcNow -gt $leftPickerAt.AddSeconds(4)) {exit 4}
            continue
        }
        if ($asked) {continue}
        if (!$firefox) {
            $state=Developer-State $doc
            if ($state -cne 'On') {$observedManagerAt=$null}
            if ($state -ceq 'Off') {
                # Wait for the user's own normal browser decision, never toggle.
                if (!$developerBy) {
                    $developerBy=[DateTime]::UtcNow.AddSeconds(30)
                    $readyBy=$developerBy.AddSeconds(8)
                }
                if ([DateTime]::UtcNow -gt $developerBy) {exit 2}
                continue
            }
            if ($state -cne 'On') {
                if ([DateTime]::UtcNow -gt $readyBy) {exit 8}
                continue
            }
            # Manual prefill belongs only to a recently verified manager with developer mode already on.
            $observedManagerAt=$now
        }
        if ([DateTime]::UtcNow -gt $readyBy) {exit 8}
        $button=$null
        if (!$firefox) {$button=Find-Control $doc $element::AutomationIdProperty 'loadUnpacked'}
        if (!$button) {
            foreach ($name in $names) {
                $button=Find-Control $doc $element::NameProperty $name
                if ($button) {break}
            }
        }
        if ((Visible $button) -and $button.Current.ControlType -eq $type::Button) {
            if (!$firefox -and $env:WAVE_AUTO_FOLDER -ceq '1' -and !(Verified-Bundle $target)) {exit 9}
            if (!$firefox -and (Developer-State $doc) -cne 'On') {exit 8}
            if ($doc.Current.IsOffscreen -or !(Same-Page (Get-Value $doc) $env:WAVE_PAGE) -or
                [WaveSetupWindow]::GetForegroundWindow() -ne $front) {exit 4}
            $asked=$true; $askedAt=[DateTime]::UtcNow
            [WaveSetupWindow]::OpenPicker($button,$pageH)
            continue
        }
    } catch [System.Windows.Automation.ElementNotAvailableException] {
        if ($attempted -and !$navigated) {exit 6}
        if ($asked -or $filled) {exit 8}
        continue # reacquire the UIA tree, never repeat navigation
    } catch {if ($opened) {exit 8} else {exit 6}}
}
if ($filled) {exit 3}
if ($pageH.ToInt64() -and [WaveSetupWindow]::GetForegroundWindow() -ne $pageH -and !$picker.ToInt64()) {exit 4}
if (!$opened) {exit 6}
exit 8
