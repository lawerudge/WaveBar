using System;
using System.IO;
using System.Diagnostics;
using System.Linq;
using System.Collections.Generic;
using System.Security.Principal;
using System.Text.RegularExpressions;
using System.Threading;

internal static class RootRecovery {
    internal static void Sidecars(string dir,string zip){var allowed=new HashSet<string>(StringComparer.Ordinal){
        "Update.exe",Spec.Manifest,Spec.MSig,zip,"previous.json","previous.sig","applying","committed","recovered","new","backup","discard"
#if QA_FIXTURE
        ,"helper.pid","fixture-error.txt"
#endif
    };foreach(string p in Directory.EnumerateFileSystemEntries(dir)){Spec.Check(allowed.Contains(Path.GetFileName(p)),"unexpected file or sidecar beside staged helper");}}
    internal static bool IsRoot(){string p=AppDomain.CurrentDomain.BaseDirectory.TrimEnd('\\');var up=Path.GetDirectoryName(p);return up==null||Path.GetFileName(up)!=".wavebar-update";}
    internal static int Run(string[] args){bool afterUpdate=args.Length==2&&args[0]=="--prune-after-update"&&Regex.IsMatch(args[1],@"\A[0-9a-f]{32}\z");Spec.Check(afterUpdate||(args.Length==1&&args[0]=="--recover")||(args.Length==1&&args[0]=="--prune")||args.Length==0,"only interrupted update recovery is available");using(var ident=WindowsIdentity.GetCurrent()){Spec.Check(!new WindowsPrincipal(ident).IsInRole(WindowsBuiltInRole.Administrator),"do not run elevated");}
        string self=Process.GetCurrentProcess().MainModule.FileName,home=Path.GetDirectoryName(self),group=Path.Combine(home,".wavebar-update");Spec.Check(Path.GetFileName(self)=="Update.exe","unexpected helper name");
        if(afterUpdate)return TerminalCleanup.PruneRoot(home,self,args[1]);
        if(args.Length==1&&args[0]=="--prune")return TerminalCleanup.PruneRoot(home,self);
        using(var pins=new Pins()){pins.Add(group,false);var matches=new List<string>();
            foreach(var d in Directory.EnumerateDirectories(group)){if(!Regex.IsMatch(Path.GetFileName(d),@"\A[0-9a-f]{32}\z"))continue;pins.Add(d,false);
                if(IO.Exists(Path.Combine(d,"applying"))&&!IO.Exists(Path.Combine(d,"committed"))&&!IO.Exists(Path.Combine(d,"recovered")))matches.Add(d);}
            Spec.Check(matches.Count==1,"recovery requires exactly one unfinished update");string tx=matches[0];
            var prev=Spec.Parse(IO.Bytes(Path.Combine(tx,"previous.json"),Spec.DocLimit),IO.Bytes(Path.Combine(tx,"previous.sig"),64),false);
            var next=Spec.Parse(IO.Bytes(Path.Combine(tx,Spec.Manifest),Spec.DocLimit),IO.Bytes(Path.Combine(tx,Spec.MSig),64),true);
            Spec.Check(Version.Parse(next.Ver)>Version.Parse(prev.Ver),"invalid recovery version ordering");
            Spec.CheckUpdatePathBudget(home,tx,prev.Files.Keys,next.Files.Keys,next.Asset.Path);
            Sidecars(tx,next.Asset.Path); // Reject per-executable .config / .local redirection before execution.
            using(var src=IO.OpenFile(self,false)){var mine=Spec.Hash(src);Spec.Check(mine==prev.Files["Update.exe"].Hash||mine==next.Files["Update.exe"].Hash,"unrecognized root helper");}
            var stage=Path.Combine(tx,"Update.exe");using(var hold=IO.OpenFile(stage,false)){IO.Expected(hold,prev.Files["Update.exe"]);
                using(var p=Process.Start(new ProcessStartInfo(stage,"--recover"){UseShellExecute=false,WorkingDirectory=tx})){Spec.Check(p!=null,"cannot launch verified recovery worker");}}
            return 0;}}
    internal static void WaitForBootstrap(string home){foreach(var p in Process.GetProcessesByName("Update"))using(p){try{if(String.Equals(p.MainModule.FileName,Path.Combine(home,"Update.exe"),StringComparison.OrdinalIgnoreCase)){
            var held=p.Handle;Spec.Check(p.WaitForExit(15000),"root updater is still busy");}}
        catch(InvalidOperationException){if(!p.HasExited)throw;}}}
}