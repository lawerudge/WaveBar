using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Globalization;
using System.Reflection;
using System.Security.Cryptography;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;

// The fixed per-user shortcut is optional, separately owned, and never enters package.tsv.
internal static class DesktopShortcut {
    internal const string Leaf="WaveBar 1.0.lnk", Marker=".wavebar-desktop-shortcut-v1";
    const string App="WaveBar-1.0.exe", Created="Created", Already="Already present", Conflict="Retained conflict", Unavailable="Unavailable", Removed="Removed", Absent="Not present";
    const int MaxLink=65536, MaxMarker=2048;
    static readonly UTF8Encoding Utf8=new UTF8Encoding(false,true);
    static string Hash(byte[] b){using(var h=SHA256.Create())return BitConverter.ToString(h.ComputeHash(b)).Replace("-","").ToLowerInvariant();}
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode)] static extern uint GetDriveType(string root);
    static string Local(string raw) {
        if(String.IsNullOrWhiteSpace(raw)||raw.Length<4||raw[1]!=':'||raw[2]!='\\')throw new IOException("Local shortcut directory unavailable");
        string p=Path.GetFullPath(raw).TrimEnd('\\');p=Char.ToUpperInvariant(p[0])+p.Substring(1);
        uint drive=GetDriveType(Path.GetPathRoot(p));
        if(p.Length<4||p.Length>220||(drive!=2&&drive!=3)||p.Substring(2).Contains(":"))throw new IOException("Local shortcut directory unavailable");
        return p;
    }
    static string Root(string raw){return Local(raw);} // Arbitrary portable directory name; exact target and ownership receipt checks remain.
    static bool Same(string a,string b){return String.Equals(a,b,StringComparison.OrdinalIgnoreCase);}
    static string Field(string s){return Convert.ToBase64String(Utf8.GetBytes(s));}
    static string Stamp(string root,string desktop,string sha,long bytes){return "wavebar-desktop-shortcut-v1\n"+Field(root)+"\n"+Field(desktop)+"\n"+sha+"\n"+bytes.ToString(CultureInfo.InvariantCulture)+"\n";}
    static OwnedFiles.Entry Parse(string stamp,string root,string desktop){
        if(stamp==null)return null;string[] f=stamp.Split('\n');long n;
        if(f.Length!=6||f[0]!="wavebar-desktop-shortcut-v1"||f[1]!=Field(root)||f[2]!=Field(desktop)||f[3].Length!=64||!f[3].All(c=>"0123456789abcdef".Contains(c))||!Int64.TryParse(f[4],NumberStyles.None,CultureInfo.InvariantCulture,out n)||n<76||n>MaxLink||f[5]!=""||stamp!=Stamp(root,desktop,f[3],n))return null;
        return new OwnedFiles.Entry(Leaf,f[3],n);
    }
    static OwnedFiles.Entry MarkerEntry(string stamp){byte[] b=Utf8.GetBytes(stamp);return new OwnedFiles.Entry(Marker,Hash(b),b.Length);}
    static bool TargetVerified(OwnedFiles pin){
        var assembly=Assembly.GetExecutingAssembly();string receipt=assembly.GetManifestResourceInfo("setup-package.tsv")!=null?"setup-package.tsv":"package.tsv";
        return pin.Matches(OwnedFiles.Resource(receipt).Single(e=>e.rel==App));
    }
    [ComImport,Guid("000214F9-0000-0000-C000-000000000046"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IShellLinkW {
        void GetPath([Out,MarshalAs(UnmanagedType.LPWStr)] StringBuilder path,int count,IntPtr findData,uint flags);
        void GetIDList(out IntPtr id);void SetIDList(IntPtr id);
        void GetDescription([Out,MarshalAs(UnmanagedType.LPWStr)] StringBuilder text,int count);void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string text);
        void GetWorkingDirectory([Out,MarshalAs(UnmanagedType.LPWStr)] StringBuilder path,int count);void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string path);
        void GetArguments([Out,MarshalAs(UnmanagedType.LPWStr)] StringBuilder arguments,int count);void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string arguments);
        void GetHotkey(out short key);void SetHotkey(short key);void GetShowCmd(out int cmd);void SetShowCmd(int cmd);
        void GetIconLocation([Out,MarshalAs(UnmanagedType.LPWStr)] StringBuilder path,int count,out int index);void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string path,int index);
        void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string path,uint reserved);void Resolve(IntPtr window,uint flags);void SetPath([MarshalAs(UnmanagedType.LPWStr)] string path);
    }
    [ComImport,Guid("00000109-0000-0000-C000-000000000046"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IPersistStream {void GetClassID(out Guid clsid);[PreserveSig]int IsDirty();void Load(IStream stream);void Save(IStream stream,[MarshalAs(UnmanagedType.Bool)] bool clear);void GetSizeMax(out long size);}
    [DllImport("ole32.dll",PreserveSig=false)] static extern void CreateStreamOnHGlobal(IntPtr global,[MarshalAs(UnmanagedType.Bool)] bool deleteOnRelease,out IStream stream);
    static object MakeLink(){return Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("00021401-0000-0000-C000-000000000046"),true));}
    static byte[] LinkBytes(string root){
        object link=MakeLink();IStream stream=null;IntPtr read=IntPtr.Zero;
        try{
            var shell=(IShellLinkW)link;shell.SetPath(Path.Combine(root,App));shell.SetArguments("");shell.SetWorkingDirectory(root);shell.SetDescription("WaveBar 1.0");shell.SetShowCmd(1);
            CreateStreamOnHGlobal(IntPtr.Zero,true,out stream);((IPersistStream)link).Save(stream,true);
            System.Runtime.InteropServices.ComTypes.STATSTG info;stream.Stat(out info,1);
            if(info.cbSize<76||info.cbSize>MaxLink)throw new IOException("Unexpected shortcut size");
            byte[] b=new byte[(int)info.cbSize];stream.Seek(0,0,IntPtr.Zero);read=Marshal.AllocHGlobal(4);stream.Read(b,b.Length,read);
            if(Marshal.ReadInt32(read)!=b.Length)throw new IOException("Incomplete shortcut bytes");return b;
        }finally{if(read!=IntPtr.Zero)Marshal.FreeHGlobal(read);if(stream!=null)Marshal.ReleaseComObject(stream);Marshal.ReleaseComObject(link);}
    }
    // No Resolve or file-based load: inspect only the exact pinned binary in memory.
    static bool TargetsThisApp(byte[] bytes,string root){
        if(bytes==null||bytes.Length<76||bytes.Length>MaxLink||BitConverter.ToUInt32(bytes,0)!=76||
           new Guid(bytes.Skip(4).Take(16).ToArray())!=new Guid("00021401-0000-0000-C000-000000000046"))return false;
        object link=null;IStream stream=null;
        try{
            link=MakeLink();CreateStreamOnHGlobal(IntPtr.Zero,true,out stream);
            stream.Write(bytes,bytes.Length,IntPtr.Zero);stream.Seek(0,0,IntPtr.Zero);((IPersistStream)link).Load(stream);
            var shell=(IShellLinkW)link;var target=new StringBuilder(2048);var dir=new StringBuilder(2048);var args=new StringBuilder(2048);
            shell.GetPath(target,target.Capacity,IntPtr.Zero,4); // SLGP_RAWPATH, never Resolve.
            shell.GetWorkingDirectory(dir,dir.Capacity);shell.GetArguments(args,args.Capacity);
            return Same(target.ToString(),Path.Combine(root,App))&&Same(dir.ToString(),root)&&args.Length==0;
        }catch(COMException){return false;}catch(ArgumentException){return false;}catch(InvalidOperationException){return false;}catch(NotSupportedException){return false;}
        finally{if(stream!=null)Marshal.ReleaseComObject(stream);if(link!=null)Marshal.ReleaseComObject(link);}
    }
    static void ClearExactMarker(string root,string stamp){using(var plan=new OwnedFiles(root)){if(plan.PlanPresent(MarkerEntry(stamp)))plan.Commit(d=>false);}}
#if WAVEBAR_SHORTCUT_FIXTURE
    internal static Action AfterMarkerForTest;
    internal static string[] InspectLinkForTest(byte[] bytes){object link=MakeLink();IStream stream=null;try{CreateStreamOnHGlobal(IntPtr.Zero,true,out stream);stream.Write(bytes,bytes.Length,IntPtr.Zero);stream.Seek(0,0,IntPtr.Zero);((IPersistStream)link).Load(stream);var shell=(IShellLinkW)link;var target=new StringBuilder(2048);var dir=new StringBuilder(2048);var args=new StringBuilder(2048);shell.GetPath(target,target.Capacity,IntPtr.Zero,4);shell.GetWorkingDirectory(dir,dir.Capacity);shell.GetArguments(args,args.Capacity);return new[]{target.ToString(),dir.ToString(),args.ToString()};}finally{if(stream!=null)Marshal.ReleaseComObject(stream);Marshal.ReleaseComObject(link);}}
#endif
    static string Fail(Exception e){
#if WAVEBAR_SHORTCUT_FIXTURE
        Console.WriteLine("EXPECTED/DIAGNOSTIC shortcut refusal: "+e);
#endif
        return Unavailable;
    }
    internal static string Ensure(string root,string desktopRoot){
        try{
            root=Root(root);string desktop=Local(desktopRoot);if(Same(root,desktop))return Unavailable;
            using(var appPin=new OwnedFiles(root,true))using(var deskPin=new OwnedFiles(desktop,true)){
                if(!TargetVerified(appPin))return Unavailable;
                string stamp;bool linkExists;
                try{stamp=appPin.ReadSmallPlain(Marker,MaxMarker);linkExists=deskPin.HasPlain(Leaf);}catch(IOException){return Conflict;}catch(UnauthorizedAccessException){return Conflict;}
                if(stamp!=null||linkExists){try{var entry=Parse(stamp,root,desktop);return entry!=null&&linkExists&&deskPin.Matches(entry)?Already:Conflict;}catch(IOException){return Conflict;}}
                byte[] link=LinkBytes(root);stamp=Stamp(root,desktop,Hash(link),link.Length);
                if(!appPin.PublishNewLeaf(Marker,Utf8.GetBytes(stamp)))return Conflict;
                bool made=false;
                try{
#if WAVEBAR_SHORTCUT_FIXTURE
                    if(AfterMarkerForTest!=null)AfterMarkerForTest();
#endif
                    using(var owner=new OwnedFiles(root,true)){
                        if(!owner.PlanPresent(MarkerEntry(stamp)))return Conflict;
                        try{made=deskPin.PublishNewLeaf(Leaf,link);return made?Created:Conflict;}
                        finally{if(!made)owner.Commit(d=>false);}
                    }
                }finally{if(!made)ClearExactMarker(root,stamp);}
            }
        }catch(IOException e){return Fail(e);}catch(UnauthorizedAccessException e){return Fail(e);}catch(COMException e){return Fail(e);}catch(ArgumentException e){return Fail(e);}catch(NotSupportedException e){return Fail(e);}catch(InvalidOperationException e){return Fail(e);}
    }
    internal static string RemoveOwned(string root,string desktopRoot){
        try{
            root=Root(root);string desktop=Local(desktopRoot);if(Same(root,desktop))return Unavailable;
            using(var appPin=new OwnedFiles(root))using(var deskPin=new OwnedFiles(desktop)){
                string stamp;try{stamp=appPin.ReadSmallPlain(Marker,MaxMarker);}catch(IOException){return Conflict;}
                if(stamp==null){try{return deskPin.HasPlain(Leaf)?Conflict:Absent;}catch(IOException){return Conflict;}}
                var entry=Parse(stamp,root,desktop);if(entry==null)return Conflict;
                using(var owner=new OwnedFiles(root)){
                    if(!owner.PlanPresent(MarkerEntry(stamp)))return Conflict;
                    try{
                        if(!deskPin.HasPlain(Leaf)){owner.Commit(d=>false);return Absent;}
                        if(!deskPin.Matches(entry)){owner.Commit(d=>false);return Conflict;}
                        using(var link=new OwnedFiles(desktop)){
                            if(!TargetsThisApp(link.PlanReadBounded(entry,MaxLink),root))return Conflict;
                            link.Commit(d=>false);owner.Commit(d=>false);return Removed;
                        }
                    }catch(IOException){return Conflict;}catch(UnauthorizedAccessException){return Conflict;}
                }
            }
        }catch(IOException e){return Fail(e);}catch(UnauthorizedAccessException e){return Fail(e);}catch(ArgumentException e){return Fail(e);}catch(NotSupportedException e){return Fail(e);}
    }
}
