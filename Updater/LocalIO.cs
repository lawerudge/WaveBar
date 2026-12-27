using System;
using System.IO;
using System.Text;
using System.Linq;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
using System.ComponentModel;

internal static class IO {
    const uint ATTR=0x80, READ=0x80000000, DELETE=0x10000, DIR=0x02000000, NOREPARSE=0x00200000, RD=1, WR=2, DELSHARE=4;
    [StructLayout(LayoutKind.Sequential)] internal struct Info{internal uint Attr,CrL,CrH,AcL,AcH,WrL,WrH,Vol,SizeH,SizeL,Links,IndexH,IndexL;}
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern SafeFileHandle CreateFileW(string path,uint access,uint share,IntPtr security,uint disposition,uint flags,IntPtr template);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern uint GetFinalPathNameByHandleW(SafeFileHandle h,StringBuilder name,int cap,uint flags);
    [DllImport("kernel32.dll",SetLastError=true)] static extern bool GetFileInformationByHandle(SafeFileHandle h,out Info info);
    [DllImport("kernel32.dll",SetLastError=true)] static extern bool SetFileInformationByHandle(SafeFileHandle h,int cls,IntPtr data,uint size);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern bool CreateDirectoryW(string p,IntPtr sec);
    [DllImport("ntdll.dll")] static extern int NtQueryInformationProcess(IntPtr h,int cls,IntPtr[] data,int len,out int used);
    internal static int Parent(){int used;var buf=new IntPtr[6];using(var p=Process.GetCurrentProcess()){Spec.Check(NtQueryInformationProcess(p.Handle,0,buf,buf.Length*IntPtr.Size,out used)==0,"cannot verify parent");return buf[5].ToInt32();}}
    internal static void FreshDir(string path){if(!CreateDirectoryW(path,IntPtr.Zero))throw new Win32Exception(Marshal.GetLastWin32Error(),"cannot reserve fresh directory: "+Path.GetFileName(path));}
    static SafeFileHandle Open(string p,uint access,uint share,bool dir){var h=CreateFileW(p,access,share,IntPtr.Zero,3,NOREPARSE|(dir?DIR:0),IntPtr.Zero);if(h.IsInvalid){var e=Marshal.GetLastWin32Error();h.Dispose();throw new Win32Exception(e,"cannot lock "+Path.GetFileName(p));}try{Info i;Spec.Check(GetFileInformationByHandle(h,out i)&&(i.Attr&0x400)==0&&(dir?((i.Attr&16)!=0):((i.Attr&16)==0&&i.Links==1)),"linked or unexpected object");var sb=new StringBuilder(32768);var n=GetFinalPathNameByHandleW(h,sb,sb.Capacity,0);var expected=@"\\?\"+Path.GetFullPath(p).TrimEnd('\\');Spec.Check(n>0&&n<sb.Capacity&&String.Equals(sb.ToString().TrimEnd('\\'),expected,StringComparison.OrdinalIgnoreCase),"noncanonical path");return h;}catch{h.Dispose();throw;}}
    internal static SafeFileHandle PinDir(string path){return Open(path,ATTR,RD|WR,true);}
    internal static FileStream OpenFile(string path,bool mutate){return new FileStream(Open(path,READ|(mutate?DELETE:0),RD,false),FileAccess.Read);}
    internal static byte[] Bytes(string path,int lim){using(var f=OpenFile(path,false)){Spec.Check(f.Length<=lim,"oversize file");return Spec.Read(f,lim);}}
    internal static void Expected(FileStream f,Item r){f.Position=0;Spec.Check(f.Length==r.Size&&Spec.Hash(f)==r.Hash,"unexpected content: "+r.Path);f.Position=0;}
    internal static void Match(string p,Item r){using(var f=OpenFile(p,false))Expected(f,r);}
    internal static void Move(string from,string to,Item r){using(var f=OpenFile(from,true)){Expected(f,r);var name=Encoding.Unicode.GetBytes(to);var root=IntPtr.Size==8?8:4;int len=root+IntPtr.Size, off=len+4;var data=Marshal.AllocHGlobal(off+name.Length+8);try{for(int j=0;j<off+name.Length+8;j++)Marshal.WriteByte(data,j,0); Marshal.WriteInt32(data,len,name.Length);Marshal.Copy(name,0,IntPtr.Add(data,off),name.Length);
            // FileRenameInfo with ReplaceIfExists=false: never clobber any competing file.
            if(!SetFileInformationByHandle(f.SafeFileHandle,3,data,(uint)(off+name.Length+8)))throw new Win32Exception(Marshal.GetLastWin32Error(),"cannot move verified file: "+r.Path);
        }finally{Marshal.FreeHGlobal(data);}}}
    internal static void RemoveEmptyDirectory(string p){using(var dir=Open(p,ATTR|DELETE,RD|WR,true)){var d=Marshal.AllocHGlobal(4);try{Marshal.WriteInt32(d,1);if(!SetFileInformationByHandle(dir,4,d,4))throw new Win32Exception(Marshal.GetLastWin32Error(),"directory not empty or busy");}finally{Marshal.FreeHGlobal(d);}}}
    internal static void RemoveVerified(string path,Item expected){using(var f=OpenFile(path,true)){Expected(f,expected);var d=Marshal.AllocHGlobal(4);try{Marshal.WriteInt32(d,1);if(!SetFileInformationByHandle(f.SafeFileHandle,4,d,4))throw new Win32Exception(Marshal.GetLastWin32Error(),"cannot retire verified transaction file");}finally{Marshal.FreeHGlobal(d);}}}
    internal static void WriteNew(string path,byte[] b){using(var f=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.None)){f.Write(b,0,b.Length);f.Flush(true);}}
    internal static bool Exists(string path){try{File.GetAttributes(path);return true;}catch(FileNotFoundException){return false;}catch(DirectoryNotFoundException){return false;}}
}
internal sealed class Pins : IDisposable {
    Dictionary<string,SafeFileHandle> dirs=new Dictionary<string,SafeFileHandle>(StringComparer.OrdinalIgnoreCase);
    internal void Add(string p,bool create){p=Path.GetFullPath(p);if(dirs.ContainsKey(p))return;var up=Path.GetDirectoryName(p);if(up!=null)Add(up,create);if(create&&!IO.Exists(p))IO.FreshDir(p);dirs.Add(p,IO.PinDir(p));}
    internal string File(string root,string relative,bool create){string p=Path.Combine(root,relative.Replace('/','\\'));Add(Path.GetDirectoryName(p),create);return p;}
    public void Dispose(){foreach(var x in dirs.Values)x.Dispose();dirs.Clear();}
}