using System;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Collections.Generic;
using System.Security.Cryptography;
using System.Text;
internal sealed class Package: IDisposable {
    readonly FileStream fs; readonly ZipArchive zip; readonly Inventory inv; readonly string prefix;
    internal Inventory Installed;
    static ushort U16(byte[] b,int at){return BitConverter.ToUInt16(b,at);}
    static uint U32(byte[] b,int at){return BitConverter.ToUInt32(b,at);}
    static byte[] Take(Stream s,int n){var b=new byte[n];for(int i=0;i<n;){int x=s.Read(b,i,n-i);if(x==0)throw new EndOfStreamException();i+=x;}return b;}
    // Basic ZIP32 only. Reject split/encrypted/ZIP64, metadata aliases, odd transports and hidden local entries.
    void DirectoryGuard(){fs.Position=fs.Length-22;var e=Take(fs,22);Spec.Check(U32(e,0)==0x06054b50&&U16(e,4)==0&&U16(e,6)==0&&U16(e,8)==U16(e,10)&&U16(e,20)==0,"unexpected ZIP end");
        int count=U16(e,10);long start=U32(e,16);long end=fs.Length-22;Spec.Check(count>0&&count<=Spec.FileCount*2&&start+U32(e,12)==end&&U32(e,12)<=8*1024*1024,"invalid central directory");fs.Position=start;
        var ranges=new List<Tuple<long,long>>();
        for(int i=0;i<count;i++){var c=Take(fs,46);int nl=U16(c,28),extra=U16(c,30),co=U16(c,32),flags=U16(c,8),method=U16(c,10); uint cs=U32(c,20),us=U32(c,24);long loc=U32(c,42);
            Spec.Check(U32(c,0)==0x02014b50&&U16(c,34)==0&&(flags&~0x0806)==0&&(method==0||method==8)&&nl>0&&nl<=240&&co==0&&cs<=Spec.ZipLimit&&us<=Spec.FileLimit&&us<=1024L*1024+(long)cs*1000,"unsafe ZIP entry");var name=Take(fs,nl);
            Spec.Check(name.All(v=>v>=32&&v<=126),"noncanonical ZIP name");CheckExtras(Take(fs,extra));long next=fs.Position;fs.Position=loc;var local=Take(fs,30);
            Spec.Check(U32(local,0)==0x04034b50&&U16(local,6)==flags&&U16(local,8)==method&&U32(local,14)==U32(c,16)&&U32(local,18)==cs&&U32(local,22)==us&&U16(local,26)==nl,"local/central ZIP mismatch");
            Spec.Check(Take(fs,nl).SequenceEqual(name),"local ZIP alias");CheckExtras(Take(fs,U16(local,28)));long fin=fs.Position+cs;Spec.Check(fin<=start,"invalid ZIP compressed range");ranges.Add(Tuple.Create(loc,fin));fs.Position=next;}
        Spec.Check(fs.Position==end,"bad ZIP index length");long off=0;foreach(var r in ranges.OrderBy(x=>x.Item1)){Spec.Check(off==r.Item1,"overlap/extra data in ZIP");off=r.Item2;}Spec.Check(off==start,"unknown ZIP content");fs.Position=0;}
    static void CheckExtras(byte[] b){int i=0;while(i<b.Length){Spec.Check(i+4<=b.Length,"ZIP extra truncated");int k=U16(b,i),n=U16(b,i+2);Spec.Check((k==0x5455||k==0x000a)&&n<=128&&i+4+n<=b.Length,"unsupported ZIP extra");i+=4+n;}}
    internal Package(string p,Inventory i){inv=i;prefix="WaveBar-"+i.Compact+"/";fs=IO.OpenFile(p,false);try{IO.Expected(fs,i.Asset);Spec.Check(fs.Length>=22,"truncated ZIP");DirectoryGuard();zip=new ZipArchive(fs,ZipArchiveMode.Read,true);Pass(null,null);}catch{if(zip!=null)zip.Dispose();fs.Dispose();throw;}}
    internal void Pass(Pins dirs,string dest){var seen=new HashSet<string>(StringComparer.OrdinalIgnoreCase); var list=new HashSet<string>(StringComparer.Ordinal);byte[] receipt=null,sig=null;var allowedDirs=new HashSet<string>(StringComparer.Ordinal){prefix};foreach(var r in inv.Files.Values){string path=prefix+r.Path;for(int j=prefix.Length;j<path.Length;j++)if(path[j]=='/')allowedDirs.Add(path.Substring(0,j+1));}
        foreach(var e in zip.Entries){string full=e.FullName;int attr=e.ExternalAttributes;int unix=(int)((uint)attr>>28);
            Spec.Check((attr&0x400)==0&&full.StartsWith(prefix,StringComparison.Ordinal)&&list.Add(full),"linked/duplicate ZIP entry");
            if(full.EndsWith("/",StringComparison.Ordinal)){Spec.Check((unix==0||unix==4)&&allowedDirs.Contains(full)&&e.Length==0,"unexpected ZIP directory");continue;}
            string name=full.Substring(prefix.Length);Item f;Spec.Check((unix==0||unix==8)&&(attr&16)==0&&inv.Files.TryGetValue(name,out f),"unexpected ZIP file");f=inv.Files[name];Spec.Check(f.Path==name&&seen.Add(name)&&e.Length==f.Size,"ZIP inventory mismatch");bool rec=name==Spec.Receipt||name==Spec.RSig;
            using(var src=e.Open())using(var hash=SHA256.Create())using(var cap=rec?new MemoryStream():null)using(var output=dest==null?null:new FileStream(dirs.File(dest,name,true),FileMode.CreateNew,FileAccess.Write,FileShare.None)){byte[] b=new byte[65536];int n;long bytes=0;
                while((n=src.Read(b,0,b.Length))>0){bytes+=n;Spec.Check(bytes<=f.Size&&(!rec||bytes<=Spec.DocLimit),"decompression exceeded signed size");hash.TransformBlock(b,0,n,b,0);if(output!=null)output.Write(b,0,n);if(cap!=null)cap.Write(b,0,n);}
                hash.TransformFinalBlock(new byte[0],0,0);Spec.Check(bytes==f.Size&&BitConverter.ToString(hash.Hash).Replace("-","").ToLowerInvariant()==f.Hash,"ZIP file digest mismatch");if(output!=null)output.Flush(true);if(name==Spec.Receipt)receipt=cap.ToArray();if(name==Spec.RSig)sig=cap.ToArray();}}
        Spec.Check(seen.Count==inv.Files.Count&&receipt!=null&&sig!=null,"missing managed ZIP file");Installed=Spec.Parse(receipt,sig,false);Spec.Check(Installed.Ver==inv.Ver,"inner/outer version mismatch");Spec.AddReceipts(Installed,receipt,sig);Spec.Check(Installed.Files.Count==inv.Files.Count&&Installed.Files.Values.All(x=>x.Same(inv.Files.ContainsKey(x.Path)?inv.Files[x.Path]:null)),"inner/outer inventory mismatch");}
    public void Dispose(){zip.Dispose();fs.Dispose();}
}