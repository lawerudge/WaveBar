using System;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using Microsoft.Win32;
using Microsoft.Win32.SafeHandles;
// Open one registry component at a time, never resolve a registry symbolic link.
// Mutations are made through that verified object handle, never by reopening a full path.
internal static class SafeRegistry {
 const int Read=0x20019,Set=0x2,Delete=0x10000,OpenLink=8;
 [DllImport("advapi32.dll",CharSet=CharSet.Unicode)] static extern int RegOpenKeyEx(SafeRegistryHandle parent,string name,int options,int rights,out SafeRegistryHandle result);
 [DllImport("advapi32.dll",CharSet=CharSet.Unicode)] static extern int RegQueryValueEx(SafeRegistryHandle key,string name,IntPtr reserved,out uint type,IntPtr data,ref uint length);
 [DllImport("ntdll.dll")] static extern int NtDeleteKey(SafeRegistryHandle key);
 internal static RegistryKey Open(RegistryKey hive,string path,bool write){
    RegistryKey current=null;try{
      var parts=path.Split('\\');
      for(int i=0;i<parts.Length;i++){string part=parts[i];if(part.Length==0||part=="."||part==".."||part.IndexOfAny(new[]{'/','\0'})>=0)throw new IOException("Unexpected registry path");
        int rights=Read|((write && i==parts.Length-1)?Set|Delete:0);
        SafeRegistryHandle handle;int code=RegOpenKeyEx((current??hive).Handle,part,OpenLink,rights,out handle);
        if(code==2||code==3){if(handle!=null)handle.Dispose();return null;}
        if(code!=0){if(handle!=null)handle.Dispose();throw new IOException("Registry path could not be safely opened ("+code+")");}
        uint type,n=0;code=RegQueryValueEx(handle,"SymbolicLinkValue",IntPtr.Zero,out type,IntPtr.Zero,ref n);
        if(code!=2){handle.Dispose();throw new IOException("Linked or unreadable registry component; no action taken");}
        RegistryKey next;try{next=RegistryKey.FromHandle(handle,hive.View);}catch{handle.Dispose();throw;}
        if(current!=null)current.Dispose();current=next;
      }
      var result=current;current=null;return result;
    }finally{if(current!=null)current.Dispose();}
 }
 internal static void DeleteIfEmpty(RegistryKey verified){
    if(verified.GetSubKeyNames().Length==0&&verified.GetValueNames().Length==0){
      int result=NtDeleteKey(verified.Handle);if(result!=0)throw new IOException("Cannot remove the verified empty key ("+result+")");
    }
 }
}
