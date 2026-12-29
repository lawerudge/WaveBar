using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Collections.Generic;
using System.Globalization;
using System.Security.Cryptography;
using Microsoft.Win32;

// Only the install-local browser ownership receipt. Shared LocalAppData, other
// installations and actual browser profiles are outside this cleanup scope.
internal static class BrowserMaintenance {
 const string Receipt=".wavebar-browser-owned-v1.tsv";
 const string Prefix="wavebar-browser-owned-v1\t";
 const int MaxReceiptBytes=32768,MaxEntries=24,MaxDynamicBytes=2*1024*1024;
 static readonly UTF8Encoding Utf8=new UTF8Encoding(false,true);
 static readonly string[] Dirs={"Browser","Browser-Firefox","Browser-Guide"};
 static readonly string[] Hosts={"WaveBar-browser.json","WaveBar-firefox.json"};
 static readonly string[] Browsers={"Chrome","Edge","Yandex","Opera","Firefox","Brave"};
 static readonly HashSet<string> Dynamic=new HashSet<string>(Browsers.SelectMany(n=>new[]{"Browser-Guide/"+n+"-Path-WaveBar-Setup.html","Browser-Guide/"+n+"-Open-Extensions-WaveBar.html"}),StringComparer.Ordinal);
 static Dictionary<string,OwnedFiles.Entry> Static(){
   var data=new Dictionary<string,OwnedFiles.Entry>(StringComparer.Ordinal);
   Action<string,string,long> add=(rel,sha,len)=>data.Add(rel,new OwnedFiles.Entry(rel,sha,len));
   add("Browser/manifest.json","2717d323b5a69a9b278239056664c11a0e36c3976cce09124c1c53721ca46ff7",3538);
   add("Browser-Firefox/manifest.json","bcebc83dd78861b1b1c1541c10b54ea0804b5b1aea761765e999b9002ab3a959",3411);
   foreach(string dir in Dirs.Take(2)){
     add(dir+"/relay.js","86e3aa515571a8fdbc1f31b9cca3c51cf79e98d0562981e23b5481e92e774490",517);
     add(dir+"/player.js","0bac31de5681cedb42d6244a8dd97c1d8a833fbf200c38accf9efa3206c9a80a",2109);
     add(dir+"/worker.js","f2eeef18eac950e4b5568d59320b5509882a7b0dff7f76694af27ec04482db6c",2932);
   }
   add("Browser-Guide/WaveBar-Browser-Setup-5s.mp4","c41d77207fe4bf28960dcc83a13b8c3dae52d15273f810a64f2fc26fdb94de78",656360);
   add("Browser-Guide/WaveBar-Firefox-Setup.mp4","7c8c70740be15b914578dcd146b2806c3fbd981869c2fbb4446da68d6057db99",877337);
   return data;
 }
 static string Hash(byte[] bytes){using(var h=SHA256.Create())return BitConverter.ToString(h.ComputeHash(bytes)).Replace("-","").ToLowerInvariant();}
 static string JsonLiteral(string s){var b=new StringBuilder("\"");foreach(char c in s){if(c=='"')b.Append("\\\"");else if(c=='\\')b.Append("\\\\");else if(c<='\u001f')b.Append("\\u"+((int)c).ToString("x4",CultureInfo.InvariantCulture));else b.Append(c);}return b.Append('"').ToString();}
 internal static byte[] HostBytes(string root,bool firefox){
   string access=firefox?"\"allowed_extensions\":[\"music@wavebar.local\"]":"\"allowed_origins\":[\"chrome-extension://fjcnlgjiijcbmlcfpddbdiloihcmedjd/\"]";
   return Utf8.GetBytes("{\"name\":\"app.wavebar.music\",\"description\":\"WaveBar Music\",\"type\":\"stdio\",\"path\":"+JsonLiteral(Path.Combine(root,Uninstall.App))+","+access+"}");
 }
 static bool Same(string a,string b){return String.Equals(a,b,StringComparison.OrdinalIgnoreCase);}
 static bool HasPotential(OwnedFiles p){return Hosts.Any(p.HasPlain)||Dirs.Any(d=>p.PinnedDir(d));}
 static List<OwnedFiles.Entry> Parse(string root,string text){
   if(String.IsNullOrEmpty(text)||!text.EndsWith("\n",StringComparison.Ordinal)||Utf8.GetByteCount(text)>MaxReceiptBytes)throw new IOException("Browser ownership receipt malformed.");
   string[] rows=text.Split('\n');if(rows.Length<2||rows.Length-2>MaxEntries||!rows[0].StartsWith(Prefix,StringComparison.Ordinal))throw new IOException("Browser ownership receipt format not recognized.");
   string owner=rows[0].Substring(Prefix.Length);if(!Path.IsPathRooted(owner)||!Same(Path.GetFullPath(owner).TrimEnd('\\'),owner)||!Same(owner,root))throw new IOException("Browser ownership receipt belongs to a different location.");
   var stat=Static();var list=new List<OwnedFiles.Entry>();string prev=null;
   foreach(string line in rows.Skip(1).Take(rows.Length-2)){
     var f=line.Split('\t');long size;
     if(f.Length!=3||f[0].Length!=64||!f[0].All(ch=>"0123456789abcdef".Contains(ch))||!Int64.TryParse(f[1],NumberStyles.None,CultureInfo.InvariantCulture,out size)||size<=0||f[1]!=size.ToString(CultureInfo.InvariantCulture)||prev!=null&&StringComparer.Ordinal.Compare(prev,f[2])>=0)throw new IOException("Browser ownership receipt entry invalid.");
     string rel=f[2];OwnedFiles.Entry known;
     if(stat.TryGetValue(rel,out known)){
       bool approvedPrior=(rel=="Browser-Guide/WaveBar-Browser-Setup-5s.mp4"&&size==406528&&f[0]=="d2e6479dadda59d38fb81f39899690d769e721c7d1c1a7ffa8d0d804494a0f59")
         ||(rel=="Browser-Firefox/manifest.json"&&((size==3437&&f[0]=="a97a1a807c87bccb04ef3fe4e85e86e11f22c3e2d3d447baffd12da614fefeb6")
           ||(size==3411&&f[0]=="4c613ae45c54d36e9562180246351400a5e0eb6cc1b0dd1c0d7418cf7a54ea39")));
       if(!approvedPrior&&(size!=known.bytes||f[0]!=known.hash))throw new IOException("Browser static asset receipt not recognized: "+rel);
     }
     else if(Hosts.Contains(rel,StringComparer.Ordinal)){var expected=HostBytes(root,rel==Hosts[1]);if(size!=expected.Length||f[0]!=Hash(expected))throw new IOException("Browser host receipt does not identify this executable.");}
     else if(!Dynamic.Contains(rel)||size>MaxDynamicBytes)throw new IOException("Browser ownership path not allowed: "+rel);
     list.Add(new OwnedFiles.Entry(rel,f[0],size));prev=rel;
   }
   return list;
 }
 sealed class Registration:IDisposable {
   internal RegistryKey Key;internal string Path,Expected;
   public void Dispose(){if(Key!=null)Key.Dispose();}
   internal bool Exact(){return Key.GetValueNames().Length==1&&Key.GetValueNames()[0]==""&&Key.GetSubKeyNames().Length==0&&Key.GetValueKind("")==RegistryValueKind.String&&Same(Key.GetValue(null,null,RegistryValueOptions.DoNotExpandEnvironmentNames) as string,Expected);}
 }
 static List<Registration> PlanRegistration(RegistryKey hive,string root,List<OwnedFiles.Entry> files){
   var regs=new List<Registration>();try{
     foreach(string vendor in new[]{@"Google\Chrome",@"Microsoft\Edge","Mozilla"}){
       string host=vendor=="Mozilla"?Hosts[1]:Hosts[0];if(!files.Any(e=>e.rel==host))continue;
       string path=@"Software\"+vendor+@"\NativeMessagingHosts\app.wavebar.music",expected=Path.Combine(root,host);RegistryKey key=SafeRegistry.Open(hive,path,true);if(key==null)continue;
       try{string seen=key.GetValue(null,null,RegistryValueOptions.DoNotExpandEnvironmentNames) as string;if(!Same(seen,expected))continue;var r=new Registration{Key=key,Path=path,Expected=expected};if(!r.Exact())throw new IOException("Browser registration has unknown values; retained: "+vendor);regs.Add(r);key=null;}
       finally{if(key!=null)key.Dispose();}
     }
     return regs;
   }catch{foreach(var r in regs)r.Dispose();throw;}
 }
 static void RemoveRegistrations(List<Registration> regs){
   if(regs.Any(r=>!r.Exact()))throw new IOException("Browser registration changed before cleanup.");var removed=new List<Registration>();
   try{foreach(var r in regs){if(!r.Exact())throw new IOException("Browser registration changed during cleanup.");removed.Add(r);r.Key.DeleteValue("",true);if(r.Key.GetValueNames().Length!=0||r.Key.GetSubKeyNames().Length!=0)throw new IOException("Browser registration deletion not verified.");}}
   catch(Exception original){var errors=new List<string>();foreach(var r in removed.AsEnumerable().Reverse())try{if(r.Exact())continue;if(r.Key.GetValueNames().Length!=0||r.Key.GetSubKeyNames().Length!=0)throw new IOException("New registry data retained");r.Key.SetValue("",r.Expected,RegistryValueKind.String);if(!r.Exact())throw new IOException("Restore not verified");}catch(Exception e){errors.Add(r.Path+": "+e.Message);}if(errors.Count>0)throw new IOException("Some browser host registrations could not be restored; local files were kept. "+String.Join("; ",errors),original);throw;}
 }
 // Return a warning to the uninstaller, not a destructive generic retry. A
 // missing, modified, locked or unowned member retains the entire receipt group.
 internal static string RemoveOwned(string root,RegistryKey hive){
   try{using(var plan=new OwnedFiles(root)){
     string receipt=plan.ReadSmallPlain(Receipt,MaxReceiptBytes);if(receipt==null)return HasPotential(plan)?"Install-local browser files were retained: ownership receipt missing.":"";
     var files=Parse(root,receipt);
     foreach(var e in files)if(!plan.Matches(e))throw new IOException("Browser file changed or missing: "+e.rel);
     foreach(var e in files)if(!plan.PlanPresent(e))throw new IOException("Browser file disappeared before cleanup: "+e.rel);
     // Exact receipt behind the same verified file handle; planned after all members.
     byte[] bytes=Utf8.GetBytes(receipt);if(!plan.PlanPresent(new OwnedFiles.Entry(Receipt,Hash(bytes),bytes.Length)))throw new IOException("Browser ownership receipt disappeared.");
     foreach(string d in Dirs)if(files.Any(e=>e.rel.StartsWith(d+"/",StringComparison.Ordinal)))plan.PinnedDir(d,true);
     var regs=PlanRegistration(hive,root,files);try{
       RemoveRegistrations(regs);
       plan.Commit(d=>Dirs.Contains(d,StringComparer.Ordinal));
       bool emptyRetained=false;foreach(var r in regs)try{SafeRegistry.DeleteIfEmpty(r.Key);}catch(Exception){emptyRetained=true;}
       return emptyRetained?"An empty browser registration key was retained.":"";
     }finally{foreach(var r in regs)r.Dispose();}
   }}catch(Exception e){return "Install-local browser cleanup was skipped or incomplete; unverified files were retained. "+e.Message;}
 }
}
