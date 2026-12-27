// Windows x64, per-user only. The caller provides a build-time EMBEDDED SHA-256 inventory.
// No recursive delete; an entry is deleted via the same handle that verified its identity.
using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Collections.Generic;
using System.Security.Cryptography;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
using System.Reflection;
internal sealed class OwnedFiles : IDisposable {
    const uint DELETE=0x10000, READ=0x80000000, ATTR=0x80, BACKUP=0x02000000, OPEN_LINK=0x00200000, DIR=16, LINK=1024;
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern SafeFileHandle CreateFile(string name,uint access,uint share,IntPtr security,uint creation,uint flags,IntPtr template);
    [StructLayout(LayoutKind.Sequential)] struct Info { public uint attributes; public System.Runtime.InteropServices.ComTypes.FILETIME created,accessed,written; public uint volume,hi,lo,links,id1,id2; }
    [DllImport("kernel32.dll",SetLastError=true)] static extern bool GetFileInformationByHandle(SafeFileHandle h,out Info info);
    [DllImport("kernel32.dll",SetLastError=true)] static extern bool SetFileInformationByHandle(SafeFileHandle h,int cls,ref byte yes,uint size);
    static IOException Error(string msg){return new IOException(msg,new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error()));}
    internal sealed class Entry {internal string rel,hash; internal long bytes;
      internal Entry(string p,string h,long n){ rel=p;hash=h;bytes=n;}}
    internal static List<Entry> Resource(string name){
      var a=new List<Entry>();var seen=new HashSet<string>(StringComparer.OrdinalIgnoreCase);
      using(var s=Assembly.GetExecutingAssembly().GetManifestResourceStream(name)){
        if(s==null||s.Length>4*1024*1024)throw new IOException("Missing embedded inventory");
        using(var rd=new StreamReader(s,new UTF8Encoding(false,true))){string line;while((line=rd.ReadLine())!=null){
          var f=line.Split('\t');long n;if(f.Length!=3||f[0].Length!=64||!f[0].All(c=>("0123456789abcdef".Contains(c)))||!long.TryParse(f[1],out n)||n<0||!seen.Add(f[2]))throw new IOException("Invalid inventory");
          Validate(f[2]);a.Add(new Entry(f[2],f[0],n));
        }}
      }return a;
    }
    static void Validate(string rel){
      if(String.IsNullOrEmpty(rel)||Path.IsPathRooted(rel)||rel.Contains("\\")||rel.Contains(":")||rel.Length>480)throw new IOException("Invalid relative name");
      foreach(var s in rel.Split('/'))if(s.Length==0||s=="."||s==".."||s.EndsWith(".")||s.EndsWith(" ")||s.IndexOfAny(Path.GetInvalidFileNameChars())>=0)
        throw new IOException("Invalid component");
    }
    readonly string root;
    readonly bool writableDirectories;
    readonly Dictionary<string,SafeFileHandle> dirs=new Dictionary<string,SafeFileHandle>(StringComparer.OrdinalIgnoreCase);
    readonly List<string> innerDirs=new List<string>();
    sealed class Item{internal FileStream s;internal Entry e;}
    readonly List<Item> files=new List<Item>();
    internal long Bytes{get;private set;} internal int Count{get;private set;}
    internal OwnedFiles(string basePath,bool allowDirectoryWrites=false){
      writableDirectories=allowDirectoryWrites;
      root=Path.GetFullPath(basePath).TrimEnd('\\');
      if(root.Length<4||root[1]!=':'||root[2]!='\\')throw new IOException("Not a local installation directory");
      try{if(!Pin(root))throw new DirectoryNotFoundException();}catch{Dispose();throw;}
    }
    static bool Missing(int code){return code==2||code==3;}
    [StructLayout(LayoutKind.Sequential)] struct US { public ushort length,maximum;public IntPtr buffer; }
    [StructLayout(LayoutKind.Sequential)] struct OA { public uint length;public IntPtr root,name;public uint attributes;public IntPtr sd,sqos;}
    [StructLayout(LayoutKind.Sequential)] struct IO {public IntPtr status,information;}
    [DllImport("ntdll.dll")] static extern int NtCreateFile(out SafeFileHandle handle,uint access,ref OA attributes,out IO status,IntPtr alloc,uint fileAttributes,uint share,uint disposition,uint options,IntPtr ea,uint eaLength);
    [DllImport("ntdll.dll")]static extern uint RtlNtStatusToDosError(int status);
    [DllImport("kernel32.dll",SetLastError=true)]static extern bool GetFileInformationByHandleEx(SafeFileHandle h,int cls,IntPtr b,uint n);
    readonly Dictionary<string,Info> ids=new Dictionary<string,Info>(StringComparer.OrdinalIgnoreCase);
    static bool Identity(Info a,Info b){return a.volume==b.volume&&a.id1==b.id1&&a.id2==b.id2;}
    void CheckAncestors(string parent){
      for(string path=parent;!String.IsNullOrEmpty(path);path=Path.GetDirectoryName(path)){
        SafeFileHandle h;Info was,now;
        if(!dirs.TryGetValue(path,out h)||!ids.TryGetValue(path,out was)||!GetFileInformationByHandle(h,out now)||(now.attributes&(DIR|LINK))!=DIR||!Identity(was,now))
           throw new IOException("Pinned directory identity changed");
      }
    }
    // Never pass a composed child path to the OS. One literal component, trusted parent handle,
    // OBJECT_DONT_REPARSE and FILE_OPEN_REPARSE_POINT, before+after chain validation.
    SafeFileHandle Child(string parent,string leaf,uint access,uint opts){
      Validate(leaf);if(leaf.Contains("/")||leaf.Contains("\\")||leaf.Length>255)throw new IOException("Invalid child name");
      CheckAncestors(parent);var h=dirs[parent];IntPtr name=Marshal.StringToHGlobalUni(leaf),u=IntPtr.Zero;
      try{var s=new US{length=checked((ushort)(leaf.Length*2)),maximum=checked((ushort)((leaf.Length+1)*2)),buffer=name};
        u=Marshal.AllocHGlobal(Marshal.SizeOf(typeof(US)));Marshal.StructureToPtr(s,u,false);
        var oa=new OA{length=(uint)Marshal.SizeOf(typeof(OA)),root=h.DangerousGetHandle(),name=u,attributes=0x1040};
        SafeFileHandle result;IO ios;uint sharing=writableDirectories&&(opts&1)!=0?3u:1u;int status=NtCreateFile(out result,access|0x100000,ref oa,out ios,IntPtr.Zero,0,sharing,1,0x20|OPEN_LINK|opts,IntPtr.Zero,0);
        GC.KeepAlive(h);if(status<0){if(result!=null)result.Dispose();int code=(int)RtlNtStatusToDosError(status);if(Missing(code))return null;throw new IOException("Cannot safely open component "+leaf+" ("+code+")");}
        try{CheckAncestors(parent);return result;}catch{result.Dispose();throw;}
      }finally{if(u!=IntPtr.Zero)Marshal.FreeHGlobal(u);Marshal.FreeHGlobal(name);}
    }
    bool Pin(string path){
      if(dirs.ContainsKey(path)){CheckAncestors(path);return true;}
      string parent=Path.GetDirectoryName(path);if(!String.IsNullOrEmpty(parent)&&!Pin(parent))return false;
      uint rights=ATTR|0x20u;if(String.Equals(path,root,StringComparison.OrdinalIgnoreCase)||path.StartsWith(root+"\\",StringComparison.OrdinalIgnoreCase))rights|=1;
      // The absolute call is only used for X:\ itself; every child is opened from its parent's handle.
      var h=String.IsNullOrEmpty(parent)?CreateFile(path,rights,writableDirectories?3u:1u,IntPtr.Zero,3,BACKUP|OPEN_LINK,IntPtr.Zero):Child(parent,Path.GetFileName(path),rights,1);
      if(h==null)return false;if(h.IsInvalid){int e=Marshal.GetLastWin32Error();h.Dispose();if(Missing(e))return false;throw new IOException("Cannot lock directory ("+e+")");}
      Info i;if(!GetFileInformationByHandle(h,out i)||(i.attributes&(DIR|LINK))!=DIR){h.Dispose();throw new IOException("Unsafe directory");}
      dirs.Add(path,h);ids.Add(path,i);return true;
    }
    internal sealed class Named {internal string name;internal uint attrs;}
    List<Named> Names(string path,int bound){
      var list=new List<Named>();CheckAncestors(path);const int len=65536;var buf=Marshal.AllocHGlobal(len);
      try{int cls=11;for(;;){CheckAncestors(path);if(!GetFileInformationByHandleEx(dirs[path],cls,buf,len)){int ec=Marshal.GetLastWin32Error();if(ec==18)break;throw new IOException("Directory cannot be enumerated ("+ec+")");}
        cls=10;int at=0;for(;;){if(at<0||at>len-104)throw new IOException("Unexpected directory response");int next=Marshal.ReadInt32(buf,at),bytes=Marshal.ReadInt32(buf,at+60);
          if(bytes<=0||bytes>510||(bytes&1)!=0||at+104+bytes>len)throw new IOException("Invalid child in directory response");
          string name=Marshal.PtrToStringUni(IntPtr.Add(buf,at+104),bytes/2);if(name!="."&&name!=".."){Validate(name);if(name.Contains("/")||name.Contains("\\"))throw new IOException("Invalid component");
             list.Add(new Named{name=name,attrs=(uint)Marshal.ReadInt32(buf,at+56)});if(list.Count>bound)throw new IOException("Excessive number of files");}
          if(next==0)break;if(next<104+bytes||next>len-at)throw new IOException("Invalid directory traversal");at+=next;
        }
      }CheckAncestors(path);return list;}finally{Marshal.FreeHGlobal(buf);}
    }

    string Full(string rel){Validate(rel);string p=Path.GetFullPath(Path.Combine(root,rel.Replace('/','\\')));
      if(!p.StartsWith(root+"\\",StringComparison.OrdinalIgnoreCase))throw new IOException("Outside installation");return p;}
    internal IEnumerable<string> StageNames(){var names=Names(root,32000).Where(i=>(i.attrs&DIR)!=0&&i.name.StartsWith(".wavebar-prepare-v2-",StringComparison.Ordinal)).Select(i=>i.name).ToArray();if(names.Length>64)throw new IOException("Too many staging directories");return names;}
    internal string ReadSmallPlain(string rel,int max){
      byte[] bytes=ReadSmallBytes(rel,max);
      return bytes==null?null:new UTF8Encoding(false,true).GetString(bytes);
    }
    internal byte[] ReadSmallBytes(string rel,int max){
      string p=Full(rel),d=Path.GetDirectoryName(p);if(!Pin(d))return null;
      using(var h=Child(d,Path.GetFileName(p),READ,0)){
        if(h==null)return null;Info i;if(!GetFileInformationByHandle(h,out i)||(i.attributes&(DIR|LINK))!=0)throw new IOException("Unsafe marker");
        using(var st=new FileStream(h,FileAccess.Read,4096,false)){
          if(st.Length>max)throw new IOException("Oversized marker");byte[] b=new byte[(int)st.Length];int n=0,k;
          while(n<b.Length&&(k=st.Read(b,n,b.Length-n))>0)n+=k;
          if(n!=b.Length)throw new IOException("Short marker");return b;
        }
      }
    }
    internal bool PinnedDir(string rel,bool schedule=false){string d=Full(rel);if(!Pin(d))return false;if(schedule&&!innerDirs.Contains(d,StringComparer.OrdinalIgnoreCase))innerDirs.Add(d);return true;}
    internal void StagedPath(string rel){PersonalFile(rel);}
    internal IEnumerable<string> Listed(string rel){string d=Full(rel);if(!Pin(d))return new string[0];return Names(d,4096).Select(i=>i.name).ToArray();}
    internal void SmallMarker(string rel,string expected){var b=Encoding.UTF8.GetBytes(expected);
      using(var sha=SHA256.Create()){Plan(new Entry(rel,BitConverter.ToString(sha.ComputeHash(b)).Replace("-","").ToLowerInvariant(),b.Length));}}
    // Installer-only re-use: verify the exact same rooted ordinary file without requesting DELETE.
    internal bool Matches(Entry e){
      string p=Full(e.rel),d=Path.GetDirectoryName(p);if(!Pin(d))return false;
      using(var h=Child(d,Path.GetFileName(p),READ,0)){
        if(h==null)return false;Info i;if(!GetFileInformationByHandle(h,out i)||(i.attributes&(DIR|LINK))!=0)throw new IOException("Unsafe file: "+e.rel);
        using(var stream=new FileStream(h,FileAccess.Read,65536,false)){
          if(stream.Length!=e.bytes)return false;using(var sha=SHA256.Create())return BitConverter.ToString(sha.ComputeHash(stream)).Replace("-","").ToLowerInvariant()==e.hash;
        }
      }
    }
    [DllImport("ntdll.dll")] static extern int NtSetInformationFile(SafeFileHandle h,out IO ios,IntPtr data,uint size,int cls);
    [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)] struct RenameLeaf {public byte replace;public IntPtr directory;public uint length;public char first;}
    // Publish only through the pinned directory handle. The temporary file is
    // CREATE-new, no-reparse; it can never replace an existing destination.
    internal bool PublishNewLeaf(string leaf,byte[] bytes){
      Validate(leaf);if(leaf.Contains("/")||leaf.Contains("\\")||leaf.Length>255)throw new IOException("Invalid leaf");
      CheckAncestors(root);var parent=dirs[root];string temp=".wavebar-shortcut-"+Guid.NewGuid().ToString("N")+".tmp";
      IntPtr name=Marshal.StringToHGlobalUni(temp),u=IntPtr.Zero;SafeFileHandle h=null;
      try{var s=new US{length=checked((ushort)(temp.Length*2)),maximum=checked((ushort)((temp.Length+1)*2)),buffer=name};
        u=Marshal.AllocHGlobal(Marshal.SizeOf(typeof(US)));Marshal.StructureToPtr(s,u,false);
        var oa=new OA{length=(uint)Marshal.SizeOf(typeof(OA)),root=parent.DangerousGetHandle(),name=u,attributes=0x1040};IO ios;
        int rc=NtCreateFile(out h,READ|DELETE|0x40000000|0x100000,ref oa,out ios,IntPtr.Zero,0x80,1,2,0x20|OPEN_LINK|0x40,IntPtr.Zero,0);
        if(rc<0){if(h!=null)h.Dispose();throw new IOException("Cannot create private shortcut staging file ("+RtlNtStatusToDosError(rc)+")");}
      }finally{if(u!=IntPtr.Zero)Marshal.FreeHGlobal(u);Marshal.FreeHGlobal(name);}
      bool renamed=false;FileStream stream=null;
      try{
        CheckAncestors(root);Info info;if(!GetFileInformationByHandle(h,out info)||(info.attributes&(DIR|LINK))!=0)throw new IOException("Unsafe shortcut staging file");
        stream=new FileStream(h,FileAccess.ReadWrite,4096,false);stream.Write(bytes,0,bytes.Length);stream.Flush(true);stream.Position=0;
        using(var sha=SHA256.Create()){byte[] expected=sha.ComputeHash(bytes);if(stream.Length!=bytes.Length||!sha.ComputeHash(stream).SequenceEqual(expected))throw new IOException("Shortcut staging changed");}
        CheckAncestors(root);byte[] dest=Encoding.Unicode.GetBytes(leaf);int off=(int)Marshal.OffsetOf(typeof(RenameLeaf),"first");int len=checked(off+dest.Length);IntPtr buf=Marshal.AllocHGlobal(len);
        try{
          Marshal.Copy(new byte[len],0,buf,len);Marshal.WriteIntPtr(buf,(int)Marshal.OffsetOf(typeof(RenameLeaf),"directory"),parent.DangerousGetHandle());Marshal.WriteInt32(buf,(int)Marshal.OffsetOf(typeof(RenameLeaf),"length"),dest.Length);Marshal.Copy(dest,0,IntPtr.Add(buf,off),dest.Length);
          IO ios;int rc=NtSetInformationFile(h,out ios,buf,(uint)len,10);if(rc<0){uint code=RtlNtStatusToDosError(rc);if(code==80||code==183)return false;throw new IOException("Cannot publish shortcut safely ("+code+")");}
          CheckAncestors(root);renamed=true;return true;
        }finally{Marshal.FreeHGlobal(buf);}
      }finally{
        try{if(!renamed){byte yes=1;if(!SetFileInformationByHandle(h,4,ref yes,1))throw Error("Cannot remove own shortcut staging file");}}
        finally{if(stream!=null)stream.Dispose();else h.Dispose();GC.KeepAlive(parent);}
      }
    }
    internal bool PlanPresent(Entry e){int before=files.Count;Plan(e);return files.Count==before+1;}
    // Bounded binary read through the very same verified delete-pinned handle.
    internal byte[] PlanReadBounded(Entry e,int max){
      if(e.hash==null||e.bytes<0||e.bytes>max)throw new IOException("Unverified or oversized file");
      int before=files.Count;if(!PlanPresent(e))return null;
      var s=files[before].s;s.Position=0;var data=new byte[(int)e.bytes];int n=0,k;
      while(n<data.Length&&(k=s.Read(data,n,data.Length-n))>0)n+=k;
      if(n!=data.Length||s.Length!=data.Length)throw new IOException("Short verified file");
      using(var sha=SHA256.Create())if(BitConverter.ToString(sha.ComputeHash(data)).Replace("-","").ToLowerInvariant()!=e.hash)throw new IOException("Verified file changed");
      return data;
    }
    internal bool HasPlain(string rel){string p=Full(rel),d=Path.GetDirectoryName(p);if(!Pin(d))return false;using(var h=Child(d,Path.GetFileName(p),ATTR,0)){
      if(h==null)return false;Info i;if(!GetFileInformationByHandle(h,out i)||(i.attributes&(DIR|LINK))!=0)throw new IOException("Not a regular file");return true;}}
    internal IEnumerable<string> TopFiles(){return Names(root,32000).Where(i=>(i.attrs&DIR)==0).Select(i=>i.name).ToArray();}
    internal void PersonalFile(string rel){Plan(new Entry(rel,null,-1));}
    internal void PersonalTree(string rel){
      var pending=new Stack<string>();pending.Push(rel);int n=0;
      while(pending.Count>0){
        string path=pending.Pop(),dir=Full(path);if(!Pin(dir))continue;
        if(!innerDirs.Contains(dir,StringComparer.OrdinalIgnoreCase))innerDirs.Add(dir);
        foreach(var i in Names(dir,20000)){
          if(++n>20000||(i.attrs&LINK)!=0)throw new IOException("Unsafe or excessive user data");
          string next=path+"/"+i.name;if((i.attrs&DIR)!=0)pending.Push(next);else PersonalFile(next);
        }
      }
    }
    internal void StampedRetry(string rel){
      int before=files.Count;Plan(new Entry(rel,null,-1));if(files.Count==before)return;
      var item=files[before];bool keep=false;
      if(item.s.Length>0&&item.s.Length<=80){byte[] b=new byte[(int)item.s.Length];int got=0,n;
        while(got<b.Length&&(n=item.s.Read(b,got,b.Length-got))>0)got+=n;
        if(got==b.Length){string text=Encoding.ASCII.GetString(b);var m=System.Text.RegularExpressions.Regex.Match(text,@"\Awavebar-model-retry-v1\n([0-9]{1,20}) (?:[2-9]|1[0-2])\n\z");
         ulong stamp;keep=m.Success&&UInt64.TryParse(m.Groups[1].Value,out stamp);}
      }
      if(!keep){files.RemoveAt(before);item.s.Dispose();} // invalid content isn't ours
    }
    internal void Plan(Entry e){
      string p=Full(e.rel),d=Path.GetDirectoryName(p);if(!Pin(d))return;
      // Directory candidates are strictly descendants of this install, never its root.
      for(string t=d;t.StartsWith(root+"\\",StringComparison.OrdinalIgnoreCase);t=Path.GetDirectoryName(t))
        if(!innerDirs.Contains(t,StringComparer.OrdinalIgnoreCase))innerDirs.Add(t);
      var h=Child(d,Path.GetFileName(p),READ|DELETE,0);if(h==null)return;
      try{Info i;if(!GetFileInformationByHandle(h,out i)||(i.attributes&(DIR|LINK))!=0)throw new IOException("Unsafe file: "+e.rel);
        var stream=new FileStream(h,FileAccess.Read,65536,false);
        try{if(e.hash!=null){if(stream.Length!=e.bytes)throw new IOException("Changed file: "+e.rel);string hash;
          using(var sha=SHA256.Create())hash=BitConverter.ToString(sha.ComputeHash(stream)).Replace("-","").ToLowerInvariant();
          if(hash!=e.hash)throw new IOException("Changed contents: "+e.rel);}else{e.bytes=stream.Length;}
          files.Add(new Item{s=stream,e=e});}
        catch{stream.Dispose();throw;}
      }catch{h.Dispose();throw;}
    }
    static bool StageOwner(string rel){return rel.StartsWith(".wavebar-prepare-v2-",StringComparison.Ordinal)&&rel.EndsWith("/owner",StringComparison.Ordinal)&&rel.Count(x=>x=='/')==1;}
    void RemoveOne(Item f){byte yes=1;if(!SetFileInformationByHandle(f.s.SafeFileHandle,4,ref yes,1))throw Error("Cannot remove "+f.e.rel);
       f.s.Dispose();Bytes+=f.e.bytes;Count++;}
    void EmptyDir(string d){
      SafeFileHandle original;Info was;if(!dirs.TryGetValue(d,out original)||!GetFileInformationByHandle(original,out was))return;
      original.Dispose();dirs.Remove(d);ids.Remove(d); // Actual parent and all ancestors remain pinned, deny write/delete.
      string parent=Path.GetDirectoryName(d);using(var actual=Child(parent,Path.GetFileName(d),DELETE|ATTR,1)){
         if(actual==null)return;Info now;if(!GetFileInformationByHandle(actual,out now)||(now.attributes&(DIR|LINK))!=DIR||!Identity(was,now))throw new IOException("Directory identity changed");
         byte yes=1;if(!SetFileInformationByHandle(actual,4,ref yes,1)){int code=Marshal.GetLastWin32Error();if(code!=145)throw new IOException("Could not remove verified directory ("+code+")");}
      }
    }
    internal void Commit(Func<string,bool> allowEmptyDirectory){
      foreach(var f in files.Where(x=>!StageOwner(x.e.rel)).OrderBy(x=>x.e.rel.EndsWith("/ready",StringComparison.Ordinal)?1:0))RemoveOne(f);
      var late=files.Where(x=>StageOwner(x.e.rel)).ToList();var roots=new HashSet<string>(late.Select(x=>Path.GetDirectoryName(Full(x.e.rel))),StringComparer.OrdinalIgnoreCase);
      foreach(string d in innerDirs.OrderByDescending(x=>x.Length)){if(!roots.Contains(d)&&allowEmptyDirectory(d.Substring(root.Length+1).Replace('\\','/')))EmptyDir(d);}
      foreach(var f in late){string d=Path.GetDirectoryName(Full(f.e.rel));if(Names(d,4096).Any(i=>i.name!="owner"))throw new IOException("Unrecognized staging data retained with its receipt");RemoveOne(f);if(allowEmptyDirectory(d.Substring(root.Length+1).Replace('\\','/')))EmptyDir(d);}
      files.Clear();
    }
    public void Dispose(){foreach(var f in files)f.s.Dispose();files.Clear();foreach(var d in dirs.Values)d.Dispose();dirs.Clear();}
}