using System;
using System.IO;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Threading;

internal static class TerminalCleanup {
    static Item Bytes(string p,byte[] b){return new Item(p,b.Length,Spec.Hash(b));}
    static Item Marker(string id,string n){return Bytes(n,Encoding.ASCII.GetBytes("WaveBar transaction "+id+" "+n+"\n"));}
    internal static void Collect(string tx){try{Sweep(tx);}catch(Exception){/* Unknown, incomplete, busy or altered data stays intact. */}}
    static void Sweep(string tx){var id=Path.GetFileName(tx);if(!System.Text.RegularExpressions.Regex.IsMatch(id,@"\A[0-9a-f]{32}\z"))return;
        using(var pins=new Pins()){pins.Add(tx,false);var states=new[]{"committed","recovered","aborted"}.Where(n=>IO.Exists(Path.Combine(tx,n))).ToArray();if(states.Length!=1)return;
            var state=states[0];IO.Match(Path.Combine(tx,state),Marker(id,state));bool applying=IO.Exists(Path.Combine(tx,"applying"));
            if(applying){Spec.Check(state!="aborted","conflicting terminal journal");IO.Match(Path.Combine(tx,"applying"),Marker(id,"applying"));}
            else if(state!="aborted")return; // Fail closed on partial journal cleanup/interruption.
            var a=IO.Bytes(Path.Combine(tx,"previous.json"),Spec.DocLimit);var b=IO.Bytes(Path.Combine(tx,"previous.sig"),64);
            var c=IO.Bytes(Path.Combine(tx,Spec.Manifest),Spec.DocLimit);var d=IO.Bytes(Path.Combine(tx,Spec.MSig),64);
            var old=Spec.Parse(a,b,false);var next=Spec.Parse(c,d,true);Spec.Check(Version.Parse(next.Ver)>Version.Parse(old.Ver),"bad cleanup versions");Spec.AddReceipts(old,a,b);
            Spec.CheckCleanupPathBudget(tx,old.Files.Keys,next.Files.Keys,next.Asset.Path,IO.Exists(Path.Combine(tx,"backup")),IO.Exists(Path.Combine(tx,"new")),IO.Exists(Path.Combine(tx,"discard")));
            var dirPaths=new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach(var pair in new[]{Tuple.Create("backup",old.Files),Tuple.Create("new",next.Files),Tuple.Create("discard",next.Files)}){
                var root=Path.Combine(tx,pair.Item1);if(!IO.Exists(root))continue;dirPaths.Add(root);
                foreach(var f in pair.Item2.Values){var p=Path.Combine(root,f.Path.Replace('/','\\'));
                    for(var q=Path.GetDirectoryName(p);q!=root;q=Path.GetDirectoryName(q))dirPaths.Add(q);
                    var ptr=Path.GetDirectoryName(p);while(!IO.Exists(ptr))ptr=Path.GetDirectoryName(ptr);pins.Add(ptr,false);
                    if(IO.Exists(p))IO.RemoveVerified(p,f);}}
            var archive=Path.Combine(tx,next.Asset.Path);if(IO.Exists(archive))IO.RemoveVerified(archive,next.Asset);
            var exe=Path.Combine(tx,"Update.exe");if(IO.Exists(exe))IO.RemoveVerified(exe,old.Files["Update.exe"]);
            // No executable, payload, or recovery material is discarded merely by its name.
            // These four were independently verified as signed bytes; marker removed last.
            if(applying)IO.RemoveVerified(Path.Combine(tx,"applying"),Marker(id,"applying"));
            foreach(var item in new[]{Bytes("previous.json",a),Bytes("previous.sig",b),Bytes(Spec.Manifest,c),Bytes(Spec.MSig,d)})IO.RemoveVerified(Path.Combine(tx,item.Path),item);
            IO.RemoveVerified(Path.Combine(tx,state),Marker(id,state));pins.Dispose(); // reacquire exact objects by handle for empty-only directory disposal
            foreach(string q in dirPaths.OrderByDescending(x=>x.Length))TryEmpty(q);
        }TryEmpty(tx);}
    static void TryEmpty(string p){try{using(var guard=new Pins()){guard.Add(Path.GetDirectoryName(p),false);IO.RemoveEmptyDirectory(p);}}catch(Exception){}}
    internal static int PruneRoot(string home,string self,string committedId=null){using(var pins=new Pins()){pins.Add(home,false);
        var r=Spec.Parse(IO.Bytes(Path.Combine(home,Spec.Receipt),Spec.DocLimit),IO.Bytes(Path.Combine(home,Spec.RSig),64),false);
        IO.Match(self,r.Files["Update.exe"]);IO.Match(Path.Combine(home,"WaveBar.exe"),r.Files["WaveBar.exe"]);
        var group=Path.Combine(home,".wavebar-update");if(!IO.Exists(group))return 0;pins.Add(group,false);var name=@"Local\WaveBar.Update.Install."+Spec.Hash(Encoding.UTF8.GetBytes(home.ToUpperInvariant()));
        using(var m=new Mutex(false,name)){bool own=false;try{try{own=m.WaitOne(committedId==null?0:15000);}catch(AbandonedMutexException){own=true;}if(!own)return 0;
            if(committedId==null){foreach(var tx in Directory.EnumerateDirectories(group))Collect(tx);}
            else {
                // The old worker releases the mutex before its EXE mapping has necessarily closed.
                // Sweep already verifies every marker/signature, hashes, object and ownership.
                var tx=Path.Combine(group,committedId);var marker=Path.Combine(tx,"committed");
                if(IO.Exists(marker)){
                    for(int n=0;n<5 && IO.Exists(marker);n++){if(n>0)Thread.Sleep(250);Collect(tx);}
                    if(!IO.Exists(tx)){pins.Dispose();TryEmpty(group);} // confirmed transaction gone; empty only
                }
            }
        }finally{if(own)m.ReleaseMutex();}}return 0;}}
}