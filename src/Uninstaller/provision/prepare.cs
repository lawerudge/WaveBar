// WaveBar 1.2.1 first-use offline asset preparation for Windows x64.
// The only arguments are two exact, built-in language codes, never text or paths.
// No NuGet, PowerShell, service, account, elevation or global installation.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net;
using System.Reflection;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
using System.Security.Cryptography;
using System.Text;
using System.Threading;

internal static class Prepare {
    const string Marker = "wavebar-argos-win-x64-v2\n";
    const string WorkerHash = "3a55abb7be977cab3a608ee6b5a1c52514409ae71af144ecc3d98a9824677d92";
    const int WorkerSize = 6221;
    const string StagePrefix = ".wavebar-prepare-v2-";
    const string GitRoot = "/LibreTranslate/LibreTranslate-Models/3d5ca0a2c3c302287339b2944329f767ac1673f4/";
    const string PythonPath = "python314.zip\n.\npackages\n";
    static readonly UTF8Encoding Utf8 = new UTF8Encoding(false,true);
    static readonly string[] Languages = {"ru","en","ja","uk","pl","de","zh","es","fr"};
    static long Completed, Total;
    static int LastProgress = -1;
    static string Phase = "startup";
    // The parent clears the environment first; only its own optional catalog
    // planner sets this process-local flag. No machine setting is changed.
    static readonly bool Background = Environment.GetEnvironmentVariable("WAVEBAR_INSTALL_BACKGROUND")=="1";
    const long BackgroundBytesPerSecond=4L*1024*1024;

    internal sealed class Asset {
        internal readonly string Kind, Code, Prefix, Name, Url, Hash, Credit, Provenance;
        internal readonly long Size; internal readonly string Recipe; internal readonly bool Quality;
        internal string Stage {get{return Quality?"q-"+Code:Code;}}
        internal Asset(string kind,string code,string prefix,string name,string url,string hash,long size,
                       string credit="",string provenance="",bool quality=false,string recipe="argos") {
            Kind=kind; Code=code; Prefix=prefix; Name=name; Url=url; Hash=hash; Size=size;
            Credit=credit; Provenance=provenance; Quality=quality; Recipe=recipe;
        }
    }
    internal static IEnumerable<Asset> RuntimeAssets(){return Runtime;}
    static readonly Asset[] Runtime = {
        new Asset("python", "python", "", "python-3.14.11-embed-amd64.zip",
            "https://www.python.org/ftp/python/3.14.11/python-3.14.11-embed-amd64.zip",
            "52b9775fe08eb7344068fb2ea161482cd78fdccbbe921603271cd60aaaec5964", 12663205L),
        new Asset("wheel", "ctranslate2", "", "ctranslate2-4.9.4-cp314-cp314-win_amd64.whl",
            "https://files.pythonhosted.org/packages/58/df/096ae70978b84bfabb85d455dece42cc5d4f3f81814f49bb9be1865025cf/ctranslate2-4.9.4-cp314-cp314-win_amd64.whl",
            "caf07d0d429999cf4886668eda2110e32b2f68f3b8dd656132029ff97f9b3633", 23855190L),
        new Asset("wheel", "sentencepiece", "", "sentencepiece-0.2.3-cp314-cp314-win_amd64.whl",
            "https://files.pythonhosted.org/packages/10/5f/54ded99266afba048f53d7cd0f6383178172415005dff5f298cb13786145/sentencepiece-0.2.3-cp314-cp314-win_amd64.whl",
            "0d1235ccd36c3e8c2021355258b47866c694a55003a89f00701c513eac1aef06", 1774639L),
        new Asset("wheel", "numpy", "", "numpy-2.5.5-cp314-cp314-win_amd64.whl",
            "https://files.pythonhosted.org/packages/74/e2/494516771374b43060c1b778b371cba53d576abd3aee1275eecd73896e3b/numpy-2.5.5-cp314-cp314-win_amd64.whl",
            "20145b11776d2f7570cd61351b156a51d3a341822282095baa819d87272bc710", 12710543L),
        new Asset("wheel", "pyyaml", "", "pyyaml-6.0.5-cp314-cp314-win_amd64.whl",
            "https://files.pythonhosted.org/packages/f5/a6/6228daf3b34fcc1a168870ccb88caa62eebf29b526970da7ec22ed2571c7/pyyaml-6.0.5-cp314-cp314-win_amd64.whl",
            "141dbb7ddd9207ca020721adc8e4ab8ace1e05303a9c92d0d22f1a40201d30e1", 158137L)
    };

    static string Number(long n){return n.ToString(CultureInfo.InvariantCulture);}
    static void Say(string s){try{Console.Out.WriteLine(s);Console.Out.Flush();}catch(IOException){}}
    static void Progress(long bytes) {
        int pct=Total==0?100:(int)(100L*(Completed+bytes)/Total);
        if(pct>=LastProgress+2 || (pct==100 && LastProgress<100)){Say("progress "+Number(pct));LastProgress=pct;}
    }
    static string Hex(byte[] x){return BitConverter.ToString(x).Replace("-","").ToLowerInvariant();}
    static bool LowerHex(string v,int len){return v!=null && v.Length==len && v.All(c=>(c>='0'&&c<='9')||(c>='a'&&c<='f'));}
    static string Digest(string f){using(var h=SHA256.Create())using(var s=File.OpenRead(f))return Hex(h.ComputeHash(s));}
    static bool SimpleName(string n) {
        return !String.IsNullOrEmpty(n) && n.Length<=100 && n.All(c=>(c>='a'&&c<='z')||(c>='A'&&c<='Z')||
             (c>='0'&&c<='9')||c=='-'||c=='_'||c=='.') && !n.StartsWith(".") && !n.EndsWith(".") && !n.Contains("..");
    }
    static void ValidateUrl(Asset a) {
        Uri u;
        if(!LowerHex(a.Hash,64)||!Uri.TryCreate(a.Url,UriKind.Absolute,out u)||u.Scheme!="https"||u.Port!=443||u.UserInfo.Length!=0||
           u.Fragment.Length!=0||u.Query.Length!=0||u.AbsoluteUri!=a.Url)throw new InvalidDataException("origin");
        if(a.Kind=="model"){
            if(!((a.Quality && a.Recipe=="marian-ja-ru-2021" && a.Code=="ja-ru" && a.Name=="jpn-rus-opus-2021-02-18.zip" &&
                  u.Host=="object.pouta.csc.fi" && u.AbsolutePath=="/Tatoeba-MT-models/jpn-rus/opus-2021-02-18.zip") ||
                 (u.Host=="raw.githubusercontent.com" && u.AbsolutePath==GitRoot+a.Name) ||
                 (u.Host=="argos-net.com" && u.AbsolutePath=="/v1/"+a.Name && LowerHex(a.Hash,64)) ||
                 (u.Host=="data.argosopentech.com" && a.Code=="uk-en" && a.Name=="translate-uk_en-1_4.argosmodel" &&
                  u.AbsolutePath=="/argospm/v1/"+a.Name && LowerHex(a.Hash,64))))
                throw new InvalidDataException("model origin or digest");
        }else if(!LowerHex(a.Hash,64)||!(u.Host=="www.python.org"||u.Host=="files.pythonhosted.org"))
            throw new InvalidDataException("runtime origin or digest");
    }
    internal static Dictionary<string,Asset> Catalog() {
        var result=new Dictionary<string,Asset>(StringComparer.Ordinal);
        foreach(bool high in new[]{false,true})using(var stream=Assembly.GetExecutingAssembly().GetManifestResourceStream(high?"quality_catalog.tsv":"model_catalog.tsv")) {
            if(stream==null || stream.Length>64000)throw new InvalidDataException("catalog");
            using(var reader=new StreamReader(stream,Utf8,false,4096)) {
                string line;while((line=reader.ReadLine())!=null) {
                    if(line==""||line[0]=='#')continue;
                    string[] f=line.Split('\t');long size;
                    if(f.Length!=(high?10:9) || !Languages.Contains(f[0]) || !Languages.Contains(f[1]) || f[0]==f[1] ||
                       (!high && f[0]!="en" && f[1]!="en") || !Int64.TryParse(f[2],NumberStyles.None,CultureInfo.InvariantCulture,out size) ||
                       size<1 || size>600000000 || !LowerHex(f[3],64) || !SimpleName(f[5]) ||
                       !SimpleName(f[6])||!(f[6].EndsWith(".argosmodel",StringComparison.Ordinal)||(high&&f[9]=="marian-ja-ru-2021"&&f[6]=="jpn-rus-opus-2021-02-18.zip"))||
                       (high&&f[9]!="argos"&&f[9]!="marian-ja-ru-2021")||
                       f[7].Length<1||f[7].Length>350||f[8].Length<1||f[8].Length>600)
                        throw new InvalidDataException("catalog row");
                    var a=new Asset("model",f[0]+"-"+f[1],f[5],f[6],f[4],f[3],size,f[7],f[8],high,high?f[9]:"argos");
                    ValidateUrl(a);result.Add(a.Stage,a);
                    if(result.Count>72)throw new InvalidDataException("catalog edges");
                }
            }
        }
        if(result.Count==0) throw new InvalidDataException("empty catalog");
        return result;
    }
    internal static List<Asset> Route(Dictionary<string,Asset> catalog,string[] args){
        if(args==null||(args.Length!=4&&args.Length!=6)||args[0]!="--source"||args[2]!="--target"||
           !Languages.Contains(args[1])||!Languages.Contains(args[3])||args[1]==args[3])return null;
        string from=args[1],to=args[3];
        string mode=args.Length==4?(from=="en"||to=="en"?"b":"bb"):args[5];
        if((args.Length==6&&args[4]!="--route")||!(new[]{"b","p","bb","bp","pb","pp"}.Contains(mode))||
            (mode.Length==2&&(from=="en"||to=="en")))return null;
        string[] edges=mode.Length==1?new[]{from+"-"+to}:new[]{from+"-en","en-"+to};
        var routes=new List<Asset>();
        for(int i=0;i<edges.Length;i++){Asset a;
            if(!catalog.TryGetValue((mode[i]=='p'?"q-":"")+edges[i],out a))return null;routes.Add(a);}
        return routes;
    }
    static bool Exists(string p) {
        try{File.GetAttributes(p);return true;}catch(FileNotFoundException){return false;}catch(DirectoryNotFoundException){return false;}
    }
    static void Plain(string p){if((File.GetAttributes(p)&FileAttributes.ReparsePoint)!=0)throw new IOException("link");}
    static bool PlainFile(string p){if(!Exists(p))return false;Plain(p);return File.Exists(p);}
    static bool Nonempty(string p){return PlainFile(p)&&new FileInfo(p).Length>0;}
    static bool PlainDir(string p){if(!Exists(p))return false;Plain(p);return Directory.Exists(p);}
    static void CheckAncestors(string path){
        for(var d=new DirectoryInfo(path);d!=null;d=d.Parent) if(!PlainDir(d.FullName))throw new IOException("directory");
    }
    static string DirectoryPrefix(string p){return Path.GetFullPath(p).TrimEnd(Path.DirectorySeparatorChar)+Path.DirectorySeparatorChar;}
    static bool ReadExact(string p,string text) {
        return PlainFile(p) && new FileInfo(p).Length==Utf8.GetByteCount(text) && File.ReadAllText(p,Utf8)==text;
    }
    static void WriteNew(string path,string text) {
        using(var f=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.None))
        using(var w=new StreamWriter(f,Utf8)){w.Write(text);}
    }
    static string RuntimeManifest(){
        var s=new StringBuilder("SHA256\tbytes\tasset\tofficial URL\n");
        foreach(var a in Runtime)s.Append(a.Hash+"\t"+Number(a.Size)+"\t"+a.Name+"\t"+a.Url+"\n");
        return s.ToString();
    }
    const string QualityMarker="wavebar-local-quality-models-v1\n";
    static string ModelPlace(string dir,Asset a){return Path.Combine(a.Quality?Path.Combine(dir,"quality-v1"):dir,"models",a.Code);}
    static bool QualityReady(string q){return PlainDir(q)&&ReadExact(Path.Combine(q,"ready"),QualityMarker)&&PlainDir(Path.Combine(q,"models"));}
    static void CopyQualityWorker(string dir){
        string path=Path.Combine(dir,"quality.py");
        using(var input=Assembly.GetExecutingAssembly().GetManifestResourceStream("quality.py")){
            if(input==null||input.Length!=7779)throw new IOException("quality worker");
            using(var output=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.None)){input.CopyTo(output);}
        }
        if(Digest(path)!="55923c464b145890a12674ee15c389cd72ff46193104e4d1c63147a2e12c756f")throw new InvalidDataException("quality code");
    }
    static string ModelMarker(Asset a){return "wavebar-argos-model-v2:"+a.Code+":"+a.Hash+"\n";}
    static string SourceRecord(Asset a) {
        return "pair\tbytes\talgorithm\tpinned archive digest\tURL\tattribution\tprovenance\n"+
               a.Code+"\t"+Number(a.Size)+"\t"+"sha256"+"\t"+
               a.Hash+"\t"+a.Url+"\t"+a.Credit+"\t"+a.Provenance+"\n";
    }
    static bool WorkerOk(string dst) {
        string w=Path.Combine(dst,"worker.py");
        return PlainFile(w)&&new FileInfo(w).Length==WorkerSize&&Digest(w)==WorkerHash;
    }
    internal static bool RuntimeReady(string dst){
        if(!PlainDir(dst))return false;
        return ReadExact(Path.Combine(dst,"ready"),Marker)&&WorkerOk(dst)&&Nonempty(Path.Combine(dst,"python.exe"))&&
            Nonempty(Path.Combine(dst,"python314.dll"))&&Nonempty(Path.Combine(dst,"python314.zip"))&&
            PlainDir(Path.Combine(dst,"packages"))&&PlainDir(Path.Combine(dst,"models"))&&
            ReadExact(Path.Combine(dst,"python314._pth"),PythonPath)&&ReadExact(Path.Combine(dst,"UPSTREAM-SHA256.tsv"),RuntimeManifest());
    }
    // Being present is not being ready. Require the exact direction-specific receipt,
    // a verified-source declaration, a tokenizer and model, and no junction in their path.
    internal static bool ModelReady(string dir,Asset a) {
        if(!PlainDir(dir))return false;
        string m=Path.Combine(dir,"model"), raw=Path.Combine(dir,"ARCHIVE-SHA256");
        if(!ReadExact(Path.Combine(dir,"ready"),ModelMarker(a))||!ReadExact(Path.Combine(dir,"SOURCE.tsv"),SourceRecord(a))||
           !PlainDir(m)||!Nonempty(Path.Combine(m,"model.bin"))||!Nonempty(Path.Combine(dir,"metadata.json"))||
           !PlainFile(raw)||new FileInfo(raw).Length!=65)return false;
        string actual=File.ReadAllText(raw,Utf8);
        if(actual.Length!=65||actual[64]!='\n'||!LowerHex(actual.Substring(0,64),64)||
           actual!=a.Hash+"\n")return false;
        return Nonempty(Path.Combine(dir,"sentencepiece.model"))||
               (Nonempty(Path.Combine(dir,"source.spm"))&&Nonempty(Path.Combine(dir,"target.spm")));
    }
    // Hold the verified SHA-256 + length-checked archive open, denying writes/deletion
    // on Windows until ZIP extraction finishes. No runtime or data accepts a weaker digest.
    internal sealed class Verified : IDisposable {
        internal readonly FileStream Data;
        internal readonly string SHA256Raw;
        internal Verified(string path,Asset a) {
            if(!PlainFile(path))throw new InvalidDataException("asset file");
            Data=new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read);
            try {
                if(Data.Length!=a.Size)throw new InvalidDataException("asset size");
                if(!LowerHex(a.Hash,64))throw new InvalidDataException("asset digest");
                using(var raw=SHA256.Create())SHA256Raw=Hex(raw.ComputeHash(Data));
                if(SHA256Raw!=a.Hash)throw new InvalidDataException("asset digest");
                Data.Position=0;
            }catch{Data.Dispose();throw;}
        }
        public void Dispose(){Data.Dispose();}
    }
    static Verified Fetch(string cache,string temporary,Asset a) {
        ValidateUrl(a);
        string cached=Path.Combine(cache,a.Name);
        if(Exists(cache)&&!PlainDir(cache))throw new IOException("cache");
        if(Exists(cached)){
            var known=new Verified(cached,a);Completed+=a.Size;Progress(0);return known;
        }
        NeedSpace(temporary,a.Size); // the temporary archive resides on this volume
        Uri url=new Uri(a.Url);
        var req=(HttpWebRequest)WebRequest.Create(url);
        req.Method="GET";req.AllowAutoRedirect=false;req.UseDefaultCredentials=false;req.Credentials=null;
        req.Proxy=null;req.CookieContainer=null;req.PreAuthenticate=false;req.AutomaticDecompression=DecompressionMethods.None;
        req.Timeout=60000;req.ReadWriteTimeout=60000;req.UserAgent="WaveBar/1.2.1 offline-pack-v2";req.KeepAlive=false;
        var timer=Stopwatch.StartNew();
        using(var response=(HttpWebResponse)req.GetResponse()) {
            if(response.StatusCode!=HttpStatusCode.OK||response.ResponseUri!=url||
               (response.ContentLength>=0&&response.ContentLength!=a.Size))throw new InvalidDataException("response");
            using(var src=response.GetResponseStream())using(var dst=new FileStream(temporary,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
                byte[] buf=new byte[128*1024];long n=0;int k;
                while((k=src.Read(buf,0,buf.Length))>0) {
                    n+=k;if(n>a.Size||timer.Elapsed>TimeSpan.FromMinutes(12))throw new InvalidDataException("size or time");
                    dst.Write(buf,0,k);Progress(n);
                    if(Background){
                        long due=n*1000L/BackgroundBytesPerSecond, wait=due-timer.ElapsedMilliseconds;
                        if(wait>0)Thread.Sleep((int)Math.Min(wait,1000L));
                    }
                }
                if(n!=a.Size)throw new InvalidDataException("short");
            }
        }
        var verified=new Verified(temporary,a);Completed+=a.Size;Progress(0);return verified;
    }
    internal static string SafeRel(string name) {
        if(String.IsNullOrEmpty(name)||name.Length>320||name.StartsWith("/")||name.Contains("\\")||
           name.Any(c=>c<32||c==127||"<>:\"|?*".IndexOf(c)>=0))throw new InvalidDataException("zip path");
        string[] pieces=name.Split('/');
        foreach(string s in pieces) {
            string leaf=s.Split('.')[0].ToUpperInvariant();
            if(s.Length==0||s=="."||s==".."||s.EndsWith(".")||s.EndsWith(" ")||s.IndexOfAny(Path.GetInvalidFileNameChars())>=0||
               new[]{"CON","NUL","PRN","AUX","CLOCK$","CONIN$","CONOUT$"}.Contains(leaf)||
               (leaf.Length==4&&(leaf.StartsWith("COM")||leaf.StartsWith("LPT"))&&"0123456789\u00b9\u00b2\u00b3".IndexOf(leaf[3])>=0))
                throw new InvalidDataException("zip component");
        }
        return string.Join(Path.DirectorySeparatorChar.ToString(),pieces);
    }
    static readonly string[] ModelFiles = {"model/model.bin","model/config.json","model/shared_vocabulary.txt","model/shared_vocabulary.json",
        "model/source_vocabulary.txt","model/source_vocabulary.json","model/target_vocabulary.txt","model/target_vocabulary.json",
        "model/vocabulary.json","model/vocabulary.txt","metadata.json","sentencepiece.model","source.spm","target.spm"};
    static bool IsNotice(string n){
        if(n.Contains("/"))return false;
        string u=n.ToLowerInvariant();
        return new[]{"readme","license","licence","notice","copying","attribution","citation","authors"}.Any(k=>
            u==k||u==k+".md"||u==k+".txt"||u==k+".rst"||u==k+".bib");
    }
    internal sealed class LowSpace : Exception {}
    static void NeedSpace(string place,long bytes) {
        // If the local volume does not expose a free-space counter, retain bounded
        // file writes and ordinary I/O error handling. No disk usage is transmitted.
        try{if(new DriveInfo(Path.GetPathRoot(Path.GetFullPath(place))).AvailableFreeSpace<checked(bytes+16L*1024*1024))throw new LowSpace();}
        catch(IOException){}catch(UnauthorizedAccessException){}
    }
    static string ModelPath(string n,Asset a) {
        if(a.Recipe=="marian-ja-ru-2021"){
            switch(n){
                case "opus.spm32k-spm32k.transformer-align.model1.npz.best-perplexity.npz":return "input.npz";
                case "opus.spm32k-spm32k.vocab.yml":return "vocab.yml";
                case "source.spm":case "target.spm":case "README.md":case "LICENSE":return n;
                default:return null;
            }
        }
        if(!n.StartsWith(a.Prefix+"/",StringComparison.Ordinal))throw new InvalidDataException("model root");
        n=n.Substring(a.Prefix.Length+1);return ModelFiles.Contains(n)||IsNotice(n)?n:null;
    }
    static bool SelectedModelEntry(string n,Asset a){return ModelPath(n,a)!=null;}
    internal static void Extract(Stream stream,string dst,Asset a) {
        Directory.CreateDirectory(dst);CheckAncestors(dst);string prefix=DirectoryPrefix(dst);
        long expanded=0;var seen=new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        using(var zip=new ZipArchive(stream,ZipArchiveMode.Read,true)) {
            if(zip.Entries.Count<1||zip.Entries.Count>5000)throw new InvalidDataException("entries");
            // Reserve exactly the selected output sizes, not Stanza weights that we skip.
            long required=0;foreach(var e in zip.Entries){
                if(!e.FullName.EndsWith("/")&&(a.Kind!="model"||SelectedModelEntry(e.FullName,a)))required=checked(required+e.Length);
            }
            if(required>1500000000L)throw new InvalidDataException("expansion");NeedSpace(dst,required);
            foreach(var e in zip.Entries) {
                if((e.ExternalAttributes&0x400)!=0||((e.ExternalAttributes>>16)&0xf000)==0xa000)throw new InvalidDataException("link");
                string n=e.FullName;bool dir=n.EndsWith("/");if(dir)n=n.Substring(0,n.Length-1);
                SafeRel(n);if(dir)continue;
                expanded=checked(expanded+e.Length);
                if(e.Length>600000000L||expanded>1500000000L||expanded>100L*a.Size)throw new InvalidDataException("expansion");
                if(a.Kind=="model"){
                    n=ModelPath(n,a);if(n==null)continue;
                    if((IsNotice(n)&&e.Length>4*1024*1024)||(n=="metadata.json"&&e.Length>64*1024)||
                       ((n=="sentencepiece.model"||n.EndsWith(".spm",StringComparison.Ordinal))&&e.Length>8*1024*1024))
                        throw new InvalidDataException("model file size");
                }
                string rel=SafeRel(n),file=Path.GetFullPath(Path.Combine(dst,rel));
                if(!file.StartsWith(prefix,StringComparison.OrdinalIgnoreCase)||!seen.Add(file))throw new InvalidDataException("duplicate or escape");
                string parent=Path.GetDirectoryName(file);
                // Walk down from our staged root; never create a child through a junction.
                string place=dst;string[] parts=rel.Split(Path.DirectorySeparatorChar);
                for(int j=0;j<parts.Length-1;j++){
                    place=Path.Combine(place,parts[j]);if(!Exists(place))Directory.CreateDirectory(place);
                    if(!PlainDir(place))throw new InvalidDataException("directory");
                }
                if(parent==null||Exists(file))throw new InvalidDataException("entry collision");
                using(var input=e.Open())using(var output=new FileStream(file,FileMode.CreateNew,FileAccess.Write,FileShare.None)){
                    byte[] buf=new byte[65536];long nr=0;int k;
                    while((k=input.Read(buf,0,buf.Length))>0){nr+=k;if(nr>e.Length)throw new InvalidDataException("entry length");output.Write(buf,0,k);}
                    if(nr!=e.Length)throw new InvalidDataException("short entry");
                }
            }
        }
    }

    static void CopyWorker(string dst) {
        string p=Path.Combine(dst,"worker.py");
        using(var i=Assembly.GetExecutingAssembly().GetManifestResourceStream("worker.py")) {
            if(i==null||i.Length!=WorkerSize)throw new InvalidDataException("worker resource");
            using(var o=new FileStream(p,FileMode.CreateNew,FileAccess.Write,FileShare.None)){i.CopyTo(o);}
        }
        if(!WorkerOk(dst))throw new InvalidDataException("worker digest");
    }
    static void WriteRuntimeExtras(string dst) {
        CopyWorker(dst);
        string pth=Path.Combine(dst,"python314._pth");
        if(!PlainFile(pth))throw new InvalidDataException("missing isolated paths");
        File.WriteAllText(pth,PythonPath,Encoding.ASCII);
        Directory.CreateDirectory(Path.Combine(dst,"models"));
        WriteNew(Path.Combine(dst,"UPSTREAM-SHA256.tsv"),RuntimeManifest());
        WriteNew(Path.Combine(dst,"THIRD-PARTY-NOTICES.txt"),Notices);
    }
    internal static void WriteModelExtras(string dst,Asset a,string raw) {
        if(!LowerHex(raw,64))throw new InvalidDataException("raw hash");
        WriteNew(Path.Combine(dst,"SOURCE.tsv"),SourceRecord(a));
        WriteNew(Path.Combine(dst,"ARCHIVE-SHA256"),raw+"\n");
        WriteNew(Path.Combine(dst,"MODEL-NOTICE.txt"),
            "WaveBar locally prepared model: "+a.Code+"\n"+a.Credit+"\n"+a.Provenance+"\n"+
            "Archive downloaded unchanged from "+a.Url+". WaveBar uses only the model, tokenizer, metadata and notices; see the original README and upstream terms. No training corpus is distributed here.\n");
        WriteNew(Path.Combine(dst,"ready"),ModelMarker(a));
    }
    static string Limited(TextReader r,int max) {
        var b=new StringBuilder();char[] c=new char[512];int n;
        while((n=r.Read(c,0,c.Length))>0){if(b.Length+n>max)throw new IOException("probe output");b.Append(c,0,n);}
        return b.ToString();
    }
    // A kill-on-close Windows job confines the fixed synthetic child to this helper's lifetime.
    [StructLayout(LayoutKind.Sequential)]struct JBasic {
        internal long PerProcessUserTime,PerJobUserTime;internal uint Flags;
        internal UIntPtr MinWorking,MaxWorking;internal uint ProcessCount;internal UIntPtr Affinity;internal uint Priority,Schedule;
    }
    [StructLayout(LayoutKind.Sequential)]struct JIo {internal ulong ReadOps,WriteOps,OtherOps,ReadBytes,WriteBytes,OtherBytes;}
    [StructLayout(LayoutKind.Sequential)]struct JExt {
        internal JBasic Basic;internal JIo Io;internal UIntPtr ProcessMemory,JobMemory,PeakProcess,PeakJob;
    }
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern SafeFileHandle CreateJobObject(IntPtr attributes,string name);
    [DllImport("kernel32.dll",SetLastError=true)]
    static extern bool SetInformationJobObject(SafeFileHandle h,int kind,ref JExt info,uint length);
    [DllImport("kernel32.dll",SetLastError=true)]
    static extern bool AssignProcessToJobObject(SafeFileHandle h,IntPtr process);
    static SafeFileHandle SmokeJob() {
        var job=CreateJobObject(IntPtr.Zero,null);var info=new JExt();
        info.Basic.Flags=0x2000; // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        if(job.IsInvalid||!SetInformationJobObject(job,9,ref info,(uint)Marshal.SizeOf(typeof(JExt)))) {
            job.Dispose();throw new IOException("probe job");
        }
        return job;
    }
    static bool Smoke(string runtime,string cwd,string stage,string args,string request,Func<string,bool> valid) {
        var s=new ProcessStartInfo(Path.Combine(runtime,"python.exe"),args);
        s.WorkingDirectory=cwd;s.UseShellExecute=false;s.CreateNoWindow=true;
        s.RedirectStandardInput=true;s.RedirectStandardOutput=true;s.RedirectStandardError=true;
        string win=Environment.GetFolderPath(Environment.SpecialFolder.Windows);
        s.EnvironmentVariables.Clear();s.EnvironmentVariables["SystemRoot"]=win;s.EnvironmentVariables["WINDIR"]=win;
        s.EnvironmentVariables["PATH"]=runtime+";"+Path.Combine(win,"System32");
        s.EnvironmentVariables["TEMP"]=stage;s.EnvironmentVariables["TMP"]=stage;
        if(Background){s.EnvironmentVariables["OMP_NUM_THREADS"]="1";s.EnvironmentVariables["OPENBLAS_NUM_THREADS"]="1";s.EnvironmentVariables["MKL_NUM_THREADS"]="1";}
        try{
            using(var job=SmokeJob())using(var child=Process.Start(s)){
                if(child==null)return false;
                // The handle is noninheritable; if WaveBar cancels/kills this preparer,
                // the OS closes it and terminates the child even mid-inference.
                if(!AssignProcessToJobObject(job,child.Handle)&&!child.HasExited){try{child.Kill();child.WaitForExit(3000);}catch(Exception){}return false;}
                var output=System.Threading.Tasks.Task.Factory.StartNew(()=>Limited(child.StandardOutput,16384));
                var errors=System.Threading.Tasks.Task.Factory.StartNew(()=>Limited(child.StandardError,16384));
                if(request!=null)child.StandardInput.Write(request);
                child.StandardInput.Close();
                if(!child.WaitForExit(90000)){try{child.Kill();child.WaitForExit(3000);}catch(Exception){}return false;}
                return child.ExitCode==0&&output.Wait(3000)&&errors.Wait(3000)&&valid(output.Result.Trim());
            }
        }catch(Exception){return false;}
    }
    // A fixed synthetic phrase for every source language. JSON escapes avoid
    // dependency on the active Windows console code page. No songs are read.
    static string ProbePhrase(string code){
        switch(code){
            case "en":return "The blue window is open.";
            case "ja":return @"\u9752\u3044\u7a93\u304c\u958b\u3044\u3066\u3044\u307e\u3059\u3002";
            case "ru":return @"\u0421\u0438\u043d\u0435\u0435 \u043e\u043a\u043d\u043e \u043e\u0442\u043a\u0440\u044b\u0442\u043e.";
            case "uk":return @"\u0421\u0438\u043d\u0454 \u0432\u0456\u043a\u043d\u043e \u0432\u0456\u0434\u0447\u0438\u043d\u0435\u043d\u0435.";
            case "de":return "Das blaue Fenster ist offen.";
            case "fr":return @"La fen\u00eatre bleue est ouverte.";
            case "es":return @"La ventana azul est\u00e1 abierta.";
            case "pl":return "Niebieskie okno jest otwarte.";
            case "zh":return @"\u84dd\u8272\u7684\u7a97\u6237\u5f00\u7740\u3002";
            default:throw new InvalidDataException("language");
        }
    }
    static bool ProbeEdge(string runtime,string probeRoot,string stage,Asset a) {
        string[] pair=a.Code.Split('-');
        string req="{\"version\":1,\"source\":\""+pair[0]+"\",\"target\":\""+pair[1]+"\",\"texts\":[\""+ProbePhrase(pair[0])+"\"]}";
        const string start="{\"version\":1,\"provider\":\"Argos\",\"translations\":[\"";
        return Smoke(runtime,probeRoot,stage,a.Quality?"-I -B quality.py p":"-I -B worker.py",req,t=>
            t.StartsWith(start,StringComparison.Ordinal)&&t.EndsWith("\"]}",StringComparison.Ordinal)&&t.Length>start.Length+3);
    }
    static void Publish(string staged,string target) {
        CheckAncestors(Path.GetDirectoryName(target));CheckAncestors(staged);
        if(Exists(target))throw new IOException("existing directory");
        Directory.Move(staged,target); // staged and final are under the same application directory
    }
    static void CleanAbandoned(string root) {
        // Under the per-root mutex, only our previously stamped GUID directories
        // can be ours. Never touch v1, an unstamped folder, or an installation.
        try{foreach(string dir in Directory.EnumerateDirectories(root,StagePrefix+"*",SearchOption.TopDirectoryOnly).Take(16))Clean(dir,root);}
        catch(IOException){}catch(UnauthorizedAccessException){}
    }
    static void Clean(string dir,string root) {
        if(dir==null)return;
        try {
            var d=new DirectoryInfo(dir);Guid id;
            if(d.Parent==null||d.Parent.FullName!=root||!d.Name.StartsWith(StagePrefix,StringComparison.Ordinal)||
               !Guid.TryParseExact(d.Name.Substring(StagePrefix.Length),"N",out id)||!PlainDir(dir)||
               !ReadExact(Path.Combine(dir,"owner"),"WaveBar offline staging v2 "+id.ToString("N")+"\n"))return;
            // An unrecognized top-level entry or a reparse point anywhere freezes
            // cleanup rather than deleting somebody else's additions.
            foreach(var x in d.EnumerateFileSystemInfos()) {
                string n=x.Name;
                if(!(n=="owner"||n=="runtime"||n=="quality-layout"||n=="archive.tmp"||Languages.Any(a=>Languages.Any(b=>a!=b&&(n=="probe-"+a+"-"+b||n=="probe-q-"+a+"-"+b)))))return;
            }
            string prefix=DirectoryPrefix(d.FullName);CheckTree(d,prefix);CleanOwn(d,prefix);d.Delete(false);
        }catch(Exception){ /* Never follow a junction, or delete unrecognized/unowned paths. */ }
    }
    static void CheckTree(DirectoryInfo d,string prefix) {
        foreach(var f in d.EnumerateFileSystemInfos()) {
            if(!f.FullName.StartsWith(prefix,StringComparison.OrdinalIgnoreCase))throw new IOException("skip");
            Plain(f.FullName);var child=f as DirectoryInfo;if(child!=null)CheckTree(child,prefix);
        }
    }
    static void CleanOwn(DirectoryInfo d,string prefix) {
        foreach(var f in d.EnumerateFileSystemInfos()) {
            if(!f.FullName.StartsWith(prefix,StringComparison.OrdinalIgnoreCase))throw new IOException("skip");
            Plain(f.FullName);var child=f as DirectoryInfo;
            if(child!=null){CleanOwn(child,prefix);child.Delete(false);}else f.Delete();
        }
    }
    static string Unpack(string cache,string stage,string dst,Asset a) {
        Phase=a.Stage;Say("stage "+a.Stage);string temp=Path.Combine(stage,"archive.tmp");
        string raw;using(var archive=Fetch(cache,temp,a)){raw=archive.SHA256Raw;Extract(archive.Data,dst,a);}
        if(Exists(temp)){if(!PlainFile(temp))throw new IOException("temporary");File.Delete(temp);}
        return raw;
    }
    internal static List<Asset> Missing(bool hasRuntime,string dest,IEnumerable<Asset> route) {
        var missing=new List<Asset>();if(!hasRuntime)missing.AddRange(Runtime);
        string quality=Path.Combine(dest,"quality-v1");
        if(hasRuntime&&route.Any(a=>a.Quality)&&Exists(quality)&&!QualityReady(quality))throw new Existing();
        foreach(var a in route) {
            string target=ModelPlace(dest,a);
            if(!hasRuntime||!ModelReady(target,a)) {
                if(hasRuntime&&Exists(target))throw new Existing();
                missing.Add(a);
            }
        }
        return missing;
    }
    internal sealed class Existing : Exception {}
    static int Run(string root,List<Asset> route) {
        string dest=Path.Combine(root,"translator-v2"),cache=Path.Combine(root,"WaveBar-offline-cache-v1"),stage=null;
        try{
            CleanAbandoned(root);
            bool hasRuntime=RuntimeReady(dest);
            if(!hasRuntime&&Exists(dest))throw new Existing();
            var missing=Missing(hasRuntime,dest,route);
            if(missing.Count==0){Say("plan 0");Say("ready");return 0;}
            if(!File.Exists(Path.Combine(Environment.SystemDirectory,"msvcp140.dll"))){Say("error vc-runtime-missing");return 5;}
            // Private QA can preseed the exact fixed vendor filenames here; never accept an input path.
            if(Exists(cache)&&!PlainDir(cache))throw new IOException("cache");
            Total=missing.Sum(a=>a.Size);Completed=0;LastProgress=-1;
            long external=missing.Where(a=>!PlainFile(Path.Combine(cache,a.Name))).Sum(a=>a.Size);
            Say("plan "+Number(external));Say("progress 0");LastProgress=0;
            Guid id=Guid.NewGuid();string fresh=Path.Combine(root,StagePrefix+id.ToString("N"));
            if(Exists(fresh))throw new IOException("stage exists");
            Directory.CreateDirectory(fresh);CheckAncestors(fresh);stage=fresh;
            WriteNew(Path.Combine(stage,"owner"),"WaveBar offline staging v2 "+id.ToString("N")+"\n");
            ServicePointManager.SecurityProtocol=SecurityProtocolType.Tls12;
            if(!hasRuntime) {
                string baseDir=Path.Combine(stage,"runtime");Directory.CreateDirectory(baseDir);
                foreach(var a in Runtime)Unpack(cache,stage,a.Kind=="wheel"?Path.Combine(baseDir,"packages"):baseDir,a);
                Phase="runtime";WriteRuntimeExtras(baseDir);
                if(!Smoke(baseDir,baseDir,stage,"-I -B -c \"import ctranslate2,sentencepiece;print('wavebar-runtime-ok')\"",
                          null,t=>t=="wavebar-runtime-ok")){Say("error local-runtime-unavailable");return 7;}
                WriteNew(Path.Combine(baseDir,"ready"),Marker);
                if(!RuntimeReady(baseDir))throw new InvalidDataException("runtime not ready");
                Publish(baseDir,dest);
            }
            if(missing.Any(a=>a.Quality)){
                string final=Path.Combine(dest,"quality-v1");
                if(!Exists(final)){string block=Path.Combine(stage,"quality-layout");Directory.CreateDirectory(Path.Combine(block,"models"));WriteNew(Path.Combine(block,"ready"),QualityMarker);Publish(block,final);}
                if(!QualityReady(final))throw new Existing();
            }
            foreach(var a in missing.Where(x=>x.Kind=="model")) {
                string target=ModelPlace(dest,a);
                if(Exists(target))throw new Existing();
                string view=Path.Combine(stage,"probe-"+a.Stage);
                string pack=ModelPlace(view,a);Directory.CreateDirectory(pack);CopyWorker(view);if(a.Quality)CopyQualityWorker(view);
                string raw=Unpack(cache,stage,pack,a);
                if(a.Recipe=="marian-ja-ru-2021"){
                    Phase="convert-"+a.Code;NeedSpace(pack,100000000L);
                    if(!Smoke(dest,view,stage,"-I -B quality.py convert",null,t=>t=="wavebar-model-converted")){Say("error local-model-unavailable "+a.Stage);return 7;}
                    foreach(string filename in new[]{"input.npz","vocab.yml"}){string f=Path.Combine(pack,filename);if(!PlainFile(f))throw new InvalidDataException("source data");File.Delete(f);}
                    WriteNew(Path.Combine(pack,"metadata.json"),"{\"from_code\":\"ja\",\"to_code\":\"ru\",\"format\":\"CT2 int8\",\"source\":\"OPUS-MT\"}\n");
                }
                WriteModelExtras(pack,a,raw);
                Phase="test-"+a.Code;
                if(!ModelReady(pack,a)||!ProbeEdge(dest,view,stage,a)){Say("error local-model-unavailable "+a.Code);return 7;}
                Publish(pack,target);
            }
            if(!RuntimeReady(dest)||route.Any(a=>!ModelReady(ModelPlace(dest,a),a)))
                throw new InvalidDataException("route not ready");
            Say("ready");return 0;
        }catch(Existing){Say("error existing-directory");return 6;}
        catch(LowSpace){Say("error insufficient-disk-space");return 12;}
        catch(Exception){Say("error preparation-failed "+Phase);return 2;}
        finally{Clean(stage,root);}
    }
    static int Main(string[] args) {
        if(Environment.OSVersion.Platform!=PlatformID.Win32NT||!Environment.Is64BitOperatingSystem||!Environment.Is64BitProcess){
            Say("error unsupported");return 4;
        }
        try {
            bool remove=args.Length==1 && args[0]=="--remove-language-packs";
            var route=remove?null:Route(Catalog(),args);
            if(!remove&&route==null){Say("error unsupported-pair");return 11;}
            string root=Path.GetDirectoryName(Assembly.GetExecutingAssembly().Location);
            if(String.IsNullOrEmpty(root)||root.StartsWith(@"\\",StringComparison.Ordinal))return 4;
            root=new DirectoryInfo(root).FullName;CheckAncestors(root);
            string tag;using(var h=SHA256.Create())tag=Hex(h.ComputeHash(Utf8.GetBytes(root.ToUpperInvariant()))).Substring(0,24);
            bool owns=false;
            using(var mutex=new Mutex(false,@"Local\WaveBar-Prepare-v2-"+tag)){
                try{try{owns=mutex.WaitOne(0);}catch(AbandonedMutexException){owns=true;}
                    if(!owns){Say("error busy");return 3;}return remove?LanguageMaintenance.Remove(root):Run(root,route);
                }finally{if(owns)mutex.ReleaseMutex();}
            }
        }catch(Exception){Say("error preparation-failed startup");return 2;}
    }
    const string Notices=@"WaveBar offline translation pack: source and redistribution information

This directory was prepared on this computer by downloading fixed versions from their publishers. The WaveBar public application does not mirror those third-party binaries. Preserve these files and the original notices when copying an app.

Python 3.14.11: Python Software Foundation, PSF License and third-party notices in LICENSE.txt; https://www.python.org/downloads/release/python-31411/
CTranslate2 4.9.4: OpenNMT, MIT; https://github.com/OpenNMT/CTranslate2/tree/v4.9.4
SentencePiece 0.2.3: Google, Apache-2.0; https://github.com/google/sentencepiece/tree/v0.2.3
NumPy 2.5.5: The NumPy Developers, BSD-3-Clause and embedded dependency licenses in packages/numpy-2.5.5.dist-info/licenses; https://numpy.org/
PyYAML 6.0.5: MIT; packages/pyyaml-6.0.5.dist-info/licenses; https://pyyaml.org/
The original Windows wheels contain separately licensed third-party runtimes (Microsoft Visual C++, Intel OpenMP/oneMKL, oneDNN and NVIDIA libraries in the vendor build). The CPU worker does not use a GPU. These components are not licensed by the CTranslate2 MIT grant. Microsoft's installed VC++ runtime is checked; WaveBar does not install it or redistribute a renamed DLL. https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/

Historical English model edges (FR/DE/ES/RU/ZH and reverses): original packages in LibreTranslate/LibreTranslate-Models, commit 3d5ca0a2c3c302287339b2944329f767ac1673f4; repository MIT, Copyright (c) 2020 UAV4GEO. https://github.com/LibreTranslate/LibreTranslate-Models/tree/3d5ca0a2c3c302287339b2944329f767ac1673f4
Other English edges (JA/PL/UK and reverses): historical first-party Argos Open Tech packages. See each installed model's original README, SOURCE.tsv and MODEL-NOTICE.txt for its original release and provenance. https://github.com/argosopentech/argos-translate/issues/533 and https://community.libretranslate.com/t/model-licenses-for-argos-translate/2442
Each language is installed only if needed. Tested quality alternatives use a separate quality-v1 data directory; previous models are preserved. When no verified direct route is available, approved non-English pairs translate via English. Chinese in this UI uses the zh model for Simplified Chinese, not the separate zt Traditional Chinese model. Translations are estimates; staging probes verify operation, not translation quality.
No training corpora are redistributed. See the upstream corpus citations and limitations in each archived README. In particular we do not use the separately identified noncommercial QED/TED community packages. Metadata, tokenizer, CTranslate2 files and attribution are used; Stanza parsing models are not installed.
UPSTREAM-SHA256.tsv contains fixed runtime vendor URLs, byte lengths and SHA-256 values. Each installed model has SOURCE.tsv (pinned URL, size and digest), ARCHIVE-SHA256 (raw SHA-256 of bytes verified on this computer), and intact original attribution. Every actual model and runtime download is checked against an embedded raw SHA-256 and exact size. Data in the historical GitHub repository was also independently matched to its immutable Git commit and blob metadata when the catalog was prepared.

MIT License (model repositories)
Copyright (c) 2020 UAV4GEO
Copyright (c) 2020 Argos Open Technologies, LLC
Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the ""Software""), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
THE SOFTWARE IS PROVIDED ""AS IS"", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.";
}
