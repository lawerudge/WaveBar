using System;
using System.IO;
using System.Linq;
using System.Collections.Generic;
using Microsoft.Win32;

internal static class PersonalData {
 // The only folder recursively *enumerated* is WaveBar-owned local app data, never the install, profile, browser profile or sibling folder.
 // Shared browser bundle/host registration may still serve older retained versions.
 // It is intentionally excluded even from explicit personal-data purge.
 static readonly string[] SharedDirs={"Lyrics","Fonts","Covers"};
 static readonly string[] SharedFiles={"lyrics.log","crash.log","mymemory-retry.utc"};
 internal static void CollectLocal(OwnedFiles plan){
   foreach(var f in SharedFiles)plan.PersonalFile(f);
   foreach(var d in SharedDirs)plan.PersonalTree(d);
   foreach(string leaf in plan.TopFiles())if(System.Text.RegularExpressions.Regex.IsMatch(leaf,@"^WaveBar-[0-9]+\.[0-9]+-Font-Licenses\.txt$"))plan.PersonalFile(leaf);
 }
 internal static void CollectPortable(OwnedFiles plan){
   plan.PersonalFile("WaveBar-My-Style.wbp");
   for(int i=1;i<=32;i++)plan.PersonalFile("WaveBar-Style-"+i.ToString("00")+".wbp");
 }
 // The caller holds the application mutex. Prepare/validate every permitted key
 // before removing files; commit registry deletion only after file plans complete.
 // No persistent backup of private registry values is written to disk.
 internal sealed class SettingsPlan:IDisposable {
   sealed class Item {internal string Name;internal RegistryValueKind Kind;internal object Value;}
   sealed class Group {internal string Path;internal RegistryKey Key;internal List<Item> Items;internal string[] AllNames,Subkeys;}
   readonly List<Group> groups=new List<Group>();
   static object Copy(object value){if(value is byte[])return ((byte[])value).Clone();if(value is string[])return ((string[])value).Clone();return value;}
   static bool Equal(object a,object b){if(a is byte[]&&b is byte[])return ((byte[])a).SequenceEqual((byte[])b);if(a is string[]&&b is string[])return ((string[])a).SequenceEqual((string[])b,StringComparer.Ordinal);return Object.Equals(a,b);}
   static bool Supported(RegistryValueKind kind,object value){switch(kind){case RegistryValueKind.String:case RegistryValueKind.ExpandString:return value is string;case RegistryValueKind.MultiString:return value is string[];case RegistryValueKind.Binary:return value is byte[];case RegistryValueKind.DWord:return value is int;case RegistryValueKind.QWord:return value is long;default:return false;}}
   static object Read(RegistryKey k,string n){return k.GetValue(n,null,RegistryValueOptions.DoNotExpandEnvironmentNames);}
   static bool SameNames(IEnumerable<string> a,IEnumerable<string> b){return new HashSet<string>(a,StringComparer.OrdinalIgnoreCase).SetEquals(b);}
   static bool Same(Group g,Item i){return g.Key.GetValueNames().Contains(i.Name,StringComparer.OrdinalIgnoreCase)&&g.Key.GetValueKind(i.Name)==i.Kind&&Equal(Read(g.Key,i.Name),i.Value);}
   internal void Add(RegistryKey hive,string path,Func<RegistryKey,string,bool> select,Func<RegistryKey,bool> accept=null){
     RegistryKey k=SafeRegistry.Open(hive,path,true);if(k==null)return;
     try{
       if(accept!=null&&!accept(k))return;
       string[] names=k.GetValueNames(),sub=k.GetSubKeyNames();if(names.Length>4096||sub.Length>4096)throw new IOException("Excessive WaveBar registry entries; no changes made.");
       var items=new List<Item>();foreach(string n in names.Where(n=>select(k,n)).OrderBy(n=>n,StringComparer.Ordinal)){
         var kind=k.GetValueKind(n);object value=Read(k,n);if(!Supported(kind,value))throw new IOException("Unsupported WaveBar registry value type; no changes made.");items.Add(new Item{Name=n,Kind=kind,Value=Copy(value)});
       }
       groups.Add(new Group{Path=path,Key=k,Items=items,AllNames=names,Subkeys=sub});k=null;
     }finally{if(k!=null)k.Dispose();}
   }
   internal void Validate(){foreach(var g in groups){if(!SameNames(g.AllNames,g.Key.GetValueNames())||!SameNames(g.Subkeys,g.Key.GetSubKeyNames())||g.Items.Any(i=>!Same(g,i)))throw new IOException("WaveBar registry changed during purge preflight; personal settings retained.");}}
   internal string Commit(Action<string> afterDelete=null){
     Validate();var removed=new List<Tuple<Group,Item>>();
     try{
       foreach(var g in groups)foreach(var i in g.Items){
         if(!Same(g,i))throw new IOException("WaveBar registry changed before purge.");
         removed.Add(Tuple.Create(g,i));g.Key.DeleteValue(i.Name,true);
         if(g.Key.GetValueNames().Contains(i.Name,StringComparer.OrdinalIgnoreCase))throw new IOException("Registry deletion could not be verified.");
         if(afterDelete!=null)afterDelete(g.Path+"/"+i.Name);
       }
     }catch(Exception original){
       var errors=new List<string>();foreach(var pair in removed.AsEnumerable().Reverse()){
         var g=pair.Item1;var i=pair.Item2;
         try{
           if(g.Key.GetValueNames().Contains(i.Name,StringComparer.OrdinalIgnoreCase)){if(!Same(g,i))throw new IOException("A newer value is present; it was not overwritten.");}
           else g.Key.SetValue(i.Name,Copy(i.Value),i.Kind);
           if(!Same(g,i))throw new IOException("Restored value did not verify.");
         }catch(Exception restore){errors.Add(g.Path+"/"+i.Name+": "+restore.Message);}
       }
       if(errors.Count!=0)throw new IOException("Personal registry purge was interrupted; some prior values could not be restored. Application files may already have been removed. "+String.Join("; ",errors),original);
       throw new IOException("Personal registry purge failed; all values deleted in this attempt were restored. Application files may already have been removed.",original);
     }
     // Delete verified empty keys only after the whole value transaction succeeded.
     // Failure here leaves an empty key rather than losing the rollback handle early.
     bool retained=false;foreach(var g in groups.OrderByDescending(g=>g.Path.Length))try{SafeRegistry.DeleteIfEmpty(g.Key);}catch(Exception){retained=true;}
     return retained?"An empty WaveBar settings key was retained.":"";
   }
   public void Dispose(){foreach(var g in groups)g.Key.Dispose();groups.Clear();}
 }
 internal static SettingsPlan PrepareSettings(RegistryKey hive,string localRoot){
   var plan=new SettingsPlan();try{
     const string settings=@"Software\NowPlayingTaskbar";const string profiles=settings+@"\AppearanceProfiles";
     plan.Add(hive,profiles,(k,n)=>true);
     foreach(string group in new[]{"SongOffsets","WordSync"})plan.Add(hive,settings+"\\"+group,(k,n)=>System.Text.RegularExpressions.Regex.IsMatch(n,@"\A[0-9a-f]{16}\z")&&k.GetValueKind(n)==RegistryValueKind.DWord);
     string displays=settings+@"\Displays";
     using(var parent=SafeRegistry.Open(hive,displays,false)){if(parent!=null){var names=parent.GetSubKeyNames();if(names.Length>512)throw new IOException("Too many monitor settings");foreach(string n in names)if(System.Text.RegularExpressions.Regex.IsMatch(n,@"\AMonitor_[0-9a-f]{16}\z"))plan.Add(hive,displays+"\\"+n,(k,v)=>true);}}
     plan.Add(hive,displays,(k,n)=>false);plan.Add(hive,settings,(k,n)=>true);
     plan.Validate();return plan;
   }catch{plan.Dispose();throw;}
 }
}
