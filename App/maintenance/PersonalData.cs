using System;
using System.IO;
using System.Linq;
using System.Collections.Generic;
using Microsoft.Win32;

internal static class PersonalData {
 // The only folder recursively *enumerated* is WaveBar-owned local app data, never the install, profile, browser profile or sibling folder.
 static readonly string[] SharedDirs={"Lyrics","Fonts","Covers","Browser","Browser-Firefox"};
 static readonly string[] SharedFiles={"lyrics.log","crash.log","mymemory-retry.utc","WaveBar-browser.json","WaveBar-firefox.json"};
 internal static void CollectLocal(OwnedFiles plan){
   foreach(var f in SharedFiles)plan.PersonalFile(f);
   foreach(var d in SharedDirs)plan.PersonalTree(d);
   foreach(string leaf in plan.TopFiles())if(System.Text.RegularExpressions.Regex.IsMatch(leaf,@"^WaveBar-[0-9]+\.[0-9]+-Font-Licenses\.txt$"))plan.PersonalFile(leaf);
 }
 internal static void CollectPortable(OwnedFiles plan){
   plan.PersonalFile("WaveBar-My-Style.wbp");
   for(int i=1;i<=32;i++)plan.PersonalFile("WaveBar-Style-"+i.ToString("00")+".wbp");
 }
 internal static void ClearSettings(RegistryKey hive,string localRoot){
   // WaveBar settings and saved/hidden appearance profiles. Do not recurse into unknown subkeys.
   const string settings=@"Software\NowPlayingTaskbar";const string profiles=settings+@"\AppearanceProfiles";
   ClearOwned(hive,profiles);
   foreach(string group in new[]{"SongOffsets","WordSync"}){
     using(var k=SafeRegistry.Open(hive,settings+"\\"+group,true)){if(k!=null){foreach(string n in k.GetValueNames())if(System.Text.RegularExpressions.Regex.IsMatch(n,@"\A[0-9a-f]{16}\z")&&k.GetValueKind(n)==RegistryValueKind.DWord)k.DeleteValue(n,false);SafeRegistry.DeleteIfEmpty(k);}}
   }
   string displays=settings+@"\Displays";
   using(var parent=SafeRegistry.Open(hive,displays,true)){if(parent!=null){var names=parent.GetSubKeyNames();if(names.Length>512)throw new IOException("Too many monitor settings");
     foreach(string n in names)if(System.Text.RegularExpressions.Regex.IsMatch(n,@"\AMonitor_[0-9a-f]{16}\z"))ClearOwned(hive,displays+"\\"+n);
     SafeRegistry.DeleteIfEmpty(parent);
   }}
   ClearOwned(hive,settings);
   foreach(string vendor in new[]{@"Google\Chrome",@"Microsoft\Edge","Mozilla"}){
     var key=@"Software\"+vendor+@"\NativeMessagingHosts\app.wavebar.music";
     using(var k=SafeRegistry.Open(hive,key,true)){
       if(k!=null&&k.GetSubKeyNames().Length==0&&k.GetValueNames().Length==1){
         string value=k.GetValue(null,null,RegistryValueOptions.DoNotExpandEnvironmentNames) as string;
         string expected=Path.Combine(localRoot,vendor=="Mozilla"?"WaveBar-firefox.json":"WaveBar-browser.json");
         if(String.Equals(value,expected,StringComparison.OrdinalIgnoreCase)){k.DeleteValue("",false);SafeRegistry.DeleteIfEmpty(k);}
       }
     }
   }
 }
 static void ClearOwned(RegistryKey hive,string key){
   using(var k=SafeRegistry.Open(hive,key,true)){if(k==null)return;
     foreach(string n in k.GetValueNames())k.DeleteValue(n,false);
     SafeRegistry.DeleteIfEmpty(k);
   }
 }
}
