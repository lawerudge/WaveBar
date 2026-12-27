using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Xml;
using System.Xml.Linq;
using System.Runtime.Serialization.Json;
using System.Collections.Generic;
using System.Security.Cryptography;
using System.Reflection;
using System.Text.RegularExpressions;

internal sealed class Item {
    internal string Path, Hash; internal long Size;
    internal Item(string p,long n,string h){Path=p;Size=n;Hash=h;}
    internal bool Same(Item o){return o!=null && o.Path==Path && o.Hash==Hash && o.Size==Size;}
}
internal sealed class Inventory {
    internal string Ver,Compact; internal Item Asset;
    internal SortedDictionary<string,Item> Files = new SortedDictionary<string,Item>(StringComparer.OrdinalIgnoreCase);
}
internal static class Spec {
    internal const string Receipt="WaveBar-Installed.json", RSig="WaveBar-Installed.sig", Manifest="WaveBar-Update.json", MSig="WaveBar-Update.sig";
    internal const int DocLimit=1024*1024, FileCount=4096;
    internal const long ZipLimit=512L*1024*1024, FileLimit=512L*1024*1024, TotalLimit=1024L*1024*1024;
    internal static void Check(bool value,string message){if(!value)throw new InvalidDataException(message);}
    internal static string Hash(Stream stream){using(var h=SHA256.Create()){return BitConverter.ToString(h.ComputeHash(stream)).Replace("-","").ToLowerInvariant();}}
    internal static string Hash(byte[] bytes){using(var m=new MemoryStream(bytes,false))return Hash(m);}
    internal static byte[] Read(Stream src,long max){Check(max<=int.MaxValue,"invalid limit");using(var dst=new MemoryStream()){byte[] b=new byte[32768];int n;while((n=src.Read(b,0,b.Length))!=0){Check(dst.Length+n<=max,"input too big");dst.Write(b,0,n);}return dst.ToArray();}}
    internal static byte[] Pin(){using(var res=Assembly.GetExecutingAssembly().GetManifestResourceStream("WaveBar.Update.PublicKey")){Check(res!=null,"publisher key is not configured");var k=Read(res,64);Check(k.Length==64,"invalid publisher key");return k;}}
    internal static void Signed(byte[] data,byte[] sig){Check(sig.Length==64,"invalid signature size");var xy=Pin();byte[] blob=new byte[72];Buffer.BlockCopy(BitConverter.GetBytes(0x31534345),0,blob,0,4); blob[4]=32; Buffer.BlockCopy(xy,0,blob,8,64);
        using(var pub=CngKey.Import(blob,CngKeyBlobFormat.EccPublicBlob))
        using(var ec=new ECDsaCng(pub))using(var h=SHA256.Create()){Check(ec.VerifyHash(h.ComputeHash(data),sig),"package signature invalid");}}
    static XElement Obj(XElement e,params string[] keys){Check((string)e.Attribute("type")=="object","expected object");var names=e.Elements().Select(x=>x.Name.ToString()).OrderBy(x=>x,StringComparer.Ordinal);Check(names.SequenceEqual(keys.OrderBy(x=>x,StringComparer.Ordinal)),"unexpected/missing/duplicate JSON property");return e;}
    static string Str(XElement p,string k){var e=p.Element(k);Check(e!=null&&(string)e.Attribute("type")=="string"&&!e.HasElements,"invalid string");return e.Value;}
    static long Num(XElement p,string k,long max){var e=p.Element(k);long n=0;Check(e!=null&&(string)e.Attribute("type")=="number"&&Regex.IsMatch(e.Value,@"\A(?:0|[1-9][0-9]{0,18})\z")&&long.TryParse(e.Value,out n)&&n>=0&&n<=max,"invalid integer");return n;}
    static Item Record(XElement e,string k,long max){Obj(e,k,"size","sha256"); var h=Str(e,"sha256");Check(Regex.IsMatch(h,@"\A[0-9a-f]{64}\z"),"invalid hash");return new Item(Str(e,k),Num(e,"size",max),h);}
    internal static string Compact(string v){Check(Regex.IsMatch(v,@"\A(?:0|[1-9][0-9]{0,4})\.(?:0|[1-9][0-9]{0,4})\.(?:0|[1-9][0-9]{0,4})\z"),"invalid stable version");var ver=Version.Parse(v);return ver.Build==0?v.Substring(0,v.LastIndexOf('.')):v;}

    // .NET Framework and unprefixed Win32 paths have legacy limits. Check every
    // future managed location and journal BEFORE touching any owned file; in
    // particular "discard" can be longer than a successfully staged "new" path.
    static void CheckBudget(string root,string relative){
        string p=root.TrimEnd('\\')+"\\"+relative.Replace('/','\\');
        Check(p.Length<260&&p.LastIndexOf('\\')<248,"installation path is too long for safe staging and recovery; use a shorter local WaveBar folder");
    }
    internal static void CheckUpdatePathBudget(string home,string tx,IEnumerable<string> oldPaths,IEnumerable<string> newPaths,string asset){
        foreach(string n in oldPaths.Concat(new[]{Receipt,RSig})){CheckBudget(home,n);CheckBudget(tx+"\\backup",n);}
        foreach(string n in newPaths.Concat(new[]{Receipt,RSig})){CheckBudget(home,n);CheckBudget(tx+"\\new",n);CheckBudget(tx+"\\discard",n);}
        CheckJournalBudget(tx,asset);
    }
    static void CheckJournalBudget(string tx,string asset){
        foreach(string n in new[]{"Update.exe",Manifest,MSig,asset,"previous.json","previous.sig","applying","committed","recovered","aborted"})CheckBudget(tx,n);
    }
    // A verified terminal-aborted session may have no staging directories at
    // all. Never demand that an unused future recovery path fit merely to
    // collect its authenticated, short-lived metadata and downloaded archive.
    internal static void CheckCleanupPathBudget(string tx,IEnumerable<string> oldPaths,IEnumerable<string> newPaths,string asset,bool backup,bool staged,bool discard){
        CheckJournalBudget(tx,asset);
        if(backup)foreach(string n in oldPaths)CheckBudget(tx+"\\backup",n);
        if(staged)foreach(string n in newPaths)CheckBudget(tx+"\\new",n);
        if(discard)foreach(string n in newPaths)CheckBudget(tx+"\\discard",n);
    }
    static bool Allowed(string p,string v,bool outer){string ver=Regex.Escape(Compact(v));if(p=="WaveBar.exe"||p=="Update.exe"||p=="Uninstall.exe"||p=="README.md"||(outer&&(p==Receipt||p==RSig)))return true;
        if(p=="Source/WaveBar-"+Compact(v)+"-Source.zip")return true;
        if(Regex.IsMatch(p,@"\AResources/(?:README\.md|app\.ico|wavebar\.png|MODEL-CATALOG(?:-QUALITY)?\.tsv)\z"))return true;
        if(Regex.IsMatch(p,@"\ADocs/(?:browser-extension|configuration|obs|privacy|translation|troubleshooting)\.md\z"))return true;
        if(Regex.IsMatch(p,@"\ADocs/Licenses/(?:Chinese/README\.md|English/(?:LICENSE|MODEL-PROVENANCE\.ru\.md|README\.md|THIRD-PARTY-NOTICES\.txt|model-notices/[a-z]{2,3}-[a-z]{2,3}/(?:ARCHIVE-SHA256|LICENSE|MODEL-NOTICE\.txt|SOURCE\.tsv)))\z"))return true;
        if(p=="Docs/Licenses/English/runtime-notices/Apache-2.0.txt"||p=="Docs/Licenses/English/runtime-notices/GCC-Runtime-Library-Exception-3.1.txt"||p=="Docs/Licenses/English/runtime-notices/LLVM-Exception.txt"||p=="Docs/Licenses/English/runtime-notices/MinGW-w64-Runtime.txt"||p=="Docs/Licenses/English/runtime-notices/Rust-MIT.txt"||p=="Docs/Licenses/English/runtime-notices/Rust-Standard-Library-Copyright.html")return true;
        return Regex.IsMatch(p,@"\ADocs/Licenses/English/WaveBar(?:-"+ver+@")?-(?:Font-Licenses\.en\.txt|Library-Licenses\.en\.txt|Licensing-and-Attribution\.en\.md|Model-Provenance\.en\.md|Player-Icons-Notices\.txt)\z");}
    internal static Inventory Parse(byte[] data,byte[] signature,bool outer){Check(data.Length>0&&data.Length<=DocLimit,"manifest too big");Signed(data,signature);
        var str=new UTF8Encoding(false,true).GetString(data); Check(str[0]!='\uFEFF',"BOM forbidden");
        var q=new XmlDictionaryReaderQuotas{MaxDepth=8,MaxArrayLength=DocLimit,MaxStringContentLength=DocLimit,MaxBytesPerRead=8192,MaxNameTableCharCount=16384};
        XElement root;using(var r=JsonReaderWriterFactory.CreateJsonReader(data,0,data.Length,Encoding.UTF8,q,null)){root=XElement.Load(r);while(r.Read())Check(r.NodeType==XmlNodeType.Whitespace,"trailing JSON");}
        Obj(root,outer?new[]{"schema","product","version","asset","entry","files"}:new[]{"schema","product","version","entry","files"});
        Check(Num(root,"schema",1)==1&&Str(root,"product")=="WaveBar"&&Str(root,"entry")=="WaveBar.exe","wrong schema/product");
        var i=new Inventory{Ver=Str(root,"version")};i.Compact=Compact(i.Ver);
        if(outer){i.Asset=Record(root.Element("asset"),"name",ZipLimit);Check(i.Asset.Path=="WaveBar-"+i.Compact+"-Portable.zip"&&i.Asset.Size>0,"invalid package asset");}
        var el=root.Element("files"); Check((string)el.Attribute("type")=="array","expected files array");long total=0;
        foreach(var e in el.Elements()){Check(e.Name.ToString()=="item","invalid item");Item x=Record(e,"path",FileLimit);Check(Allowed(x.Path,i.Ver,outer)&&!i.Files.ContainsKey(x.Path),"unexpected or duplicated installed path");i.Files.Add(x.Path,x);total=checked(total+x.Size);Check(i.Files.Count<=FileCount&&total<=TotalLimit,"inventory too large");}
        Check(i.Files.ContainsKey("Update.exe")&&i.Files.ContainsKey("WaveBar.exe")&&i.Files["Update.exe"].Size>0&&i.Files["WaveBar.exe"].Size>0,"missing managed executable");
        if(outer)Check(i.Files.ContainsKey(Receipt)&&i.Files.ContainsKey(RSig),"missing installed receipt");return i;}
    internal static void AddReceipts(Inventory i,byte[] r,byte[] s){i.Files.Add(Receipt,new Item(Receipt,r.Length,Hash(r)));i.Files.Add(RSig,new Item(RSig,s.Length,Hash(s)));}
}