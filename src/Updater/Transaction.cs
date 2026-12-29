using System;
using System.IO;
using System.Linq;
using System.Collections.Generic;
using System.Diagnostics;
using System.Threading;
using System.Security.Principal;
using System.Text;
using System.Text.RegularExpressions;

#if WAVEBAR_FIXTURE_V2
[assembly:System.Reflection.AssemblyVersion("1.2.0.0")]
#endif
#if !QA_FIXTURE
[assembly:System.Reflection.AssemblyVersion("1.2.1.0")]
[assembly:System.Reflection.AssemblyFileVersion("1.2.1.0")]
[assembly:System.Reflection.AssemblyInformationalVersion("1.2.1")]
[assembly:System.Reflection.AssemblyProduct("WaveBar 1.2.1")]
[assembly:System.Reflection.AssemblyTitle("WaveBar 1.2.1 Updater")]
[assembly:System.Reflection.AssemblyDescription("WaveBar 1.2.1 Updater")]
#endif
internal sealed class Transaction : IDisposable {
    readonly Pins pin=new Pins(); readonly string self,home,tx,group,id,stage,backup;
    HelperProgress progress; bool verifiedCleanup,ownsWork;
    Inventory old,next; IDictionary<string,Item> before,after;
    string J(string n){return Path.Combine(tx,n);}
    internal Transaction(){self=Process.GetCurrentProcess().MainModule.FileName;tx=Path.GetDirectoryName(self);id=Path.GetFileName(tx);group=Path.GetDirectoryName(tx);home=Path.GetDirectoryName(group);
        Spec.Check(Path.GetFileName(self)=="Update.exe"&&Regex.IsMatch(id,@"\A[0-9a-f]{32}\z")&&Path.GetFileName(group)==".wavebar-update","run only a staged verified helper");
        Spec.Check(Path.IsPathRooted(home)&&home.Length>3&&home[1]==':'&&!home.Contains("~")&&(new DriveInfo(Path.GetPathRoot(home)).DriveType==DriveType.Fixed||new DriveInfo(Path.GetPathRoot(home)).DriveType==DriveType.Removable)&&new DriveInfo(Path.GetPathRoot(home)).DriveFormat=="NTFS","need a local NTFS app directory");
        string[] disallowed={Environment.GetFolderPath(Environment.SpecialFolder.Windows),Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86),Path.GetTempPath()};
        foreach(string d in disallowed.Where(x=>!String.IsNullOrEmpty(x))){var p=Path.GetFullPath(d).TrimEnd('\\');Spec.Check(!String.Equals(home,p,StringComparison.OrdinalIgnoreCase)&&!home.StartsWith(p+"\\",StringComparison.OrdinalIgnoreCase),"unsupported installation root");}
        foreach(var f in new[]{Environment.SpecialFolder.UserProfile,Environment.SpecialFolder.MyDocuments,Environment.SpecialFolder.DesktopDirectory,Environment.SpecialFolder.LocalApplicationData,Environment.SpecialFolder.ApplicationData})Spec.Check(!String.Equals(home,Environment.GetFolderPath(f),StringComparison.OrdinalIgnoreCase),"not an application subdirectory");
        using(var user=WindowsIdentity.GetCurrent()){Spec.Check(!new WindowsPrincipal(user).IsInRole(WindowsBuiltInRole.Administrator),"do not run elevated");}
        pin.Add(tx,false);stage=J("new");backup=J("backup");}
    internal string LockName(){return @"Local\WaveBar.Update.Install."+Spec.Hash(Encoding.UTF8.GetBytes(home.ToUpperInvariant()));}
    string EventName(string part){return @"Local\WaveBar.Update."+part+"."+id;}
    static Item One(IDictionary<string,Item> cat,string path){Item i;return cat.TryGetValue(path,out i)?i:null;}
    static bool Is(Item a,Item b){return a==null?b==null:a.Same(b);}
    static string Rel(string root,string r){return Path.Combine(root,r.Replace('/','\\'));}
    void ParentPins(string root,string rel){var p=Path.GetDirectoryName(Rel(root,rel));while(!IO.Exists(p))p=Path.GetDirectoryName(p);pin.Add(p,false);}
    void LoadOld(string where,string a,string b){var r=IO.Bytes(Path.Combine(where,a),Spec.DocLimit);var s=IO.Bytes(Path.Combine(where,b),64);old=Spec.Parse(r,s,false);Spec.AddReceipts(old,r,s);before=old.Files;IO.Match(self,before["Update.exe"]);}
    void LoadNew(){next=Spec.Parse(IO.Bytes(J(Spec.Manifest),Spec.DocLimit),IO.Bytes(J(Spec.MSig),64),true);after=next.Files;Spec.Check(Version.Parse(next.Ver)>Version.Parse(old.Ver),"target is not a newer stable release");}
    string[] Keys(){return before.Keys.Union(after.Keys,StringComparer.OrdinalIgnoreCase).OrderBy(n=>n=="WaveBar.exe"?3:n=="Update.exe"?2:n==Spec.Receipt||n==Spec.RSig?1:0).ThenBy(n=>n,StringComparer.Ordinal).ToArray();}
    void Preflight(){foreach(var r in Keys()){ParentPins(home,r);string p=Rel(home,r);Item oldFile=One(before,r);if(oldFile==null){Spec.Check(!IO.Exists(p),"unmanaged file collides: "+r);}else IO.Match(p,oldFile);}}
    void CheckOther(){foreach(var d in Directory.EnumerateDirectories(group)){var n=Path.GetFileName(d);if(n==id||!Regex.IsMatch(n,@"\A[0-9a-f]{32}\z"))continue;pin.Add(d,false);
        Spec.Check(!IO.Exists(Path.Combine(d,"applying"))||IO.Exists(Path.Combine(d,"committed"))||IO.Exists(Path.Combine(d,"recovered")),"another interrupted transaction needs recovery");TerminalCleanup.Collect(d);}}
    void Mark(string name){IO.WriteNew(J(name),Encoding.ASCII.GetBytes("WaveBar transaction "+id+" "+name+"\n"));}
    void RecordPrevious(){
        IO.WriteNew(J("previous.json"),IO.Bytes(Path.Combine(home,Spec.Receipt),Spec.DocLimit));IO.WriteNew(J("previous.sig"),IO.Bytes(Path.Combine(home,Spec.RSig),64));
        IO.Match(J("previous.json"),before[Spec.Receipt]);IO.Match(J("previous.sig"),before[Spec.RSig]);verifiedCleanup=true;
    }
    void CheckInitialBudget(){
        try{Spec.CheckUpdatePathBudget(home,tx,before.Keys,after.Keys,next.Asset.Path);}
        catch(InvalidDataException){
            // Deny the apply, but avoid keeping a large authenticated download.
            // No extraction, commit, backup or rename is allowed in this path.
            // A tampered or ambiguous transaction is retained untouched.
            try{
                Spec.Check(!IO.Exists(J("discard"))&&!IO.Exists(J("previous.json"))&&!IO.Exists(J("previous.sig"))&&!IO.Exists(J("committed"))&&!IO.Exists(J("recovered"))&&!IO.Exists(J("aborted")),"transaction is not fresh");
                using(var verified=new Package(J(next.Asset.Path),next)){
                    RecordPrevious();
                    // Prior signed terminal sessions can now retire their safe
                    // metadata too. Never force cleanup of an unfinished one.
                    CheckOther();
                }
            }catch(Exception){/* retain unverified or conflicting data */}
            throw;
        }
    }
    void CheckParent(Process p,int pid,long created){Spec.Check(IO.Parent()==pid&&!p.HasExited&&p.StartTime.ToUniversalTime().ToFileTimeUtc()==created&&String.Equals(p.MainModule.FileName,Path.Combine(home,"WaveBar.exe"),StringComparison.OrdinalIgnoreCase),"parent is not the expected running application");}
    void Apply(){
#if QA_FIXTURE
        int done=0;
#endif
        var changed=Keys().Where(k=>!Is(One(before,k),One(after,k))).ToArray();int actual=0;if(progress!=null)progress.Report(0,changed.Length);foreach(var r in changed){Item a=One(before,r),b=One(after,r);string dest=pin.File(home,r,true);if(a!=null)IO.Move(dest,pin.File(backup,r,true),a);
#if QA_FIXTURE
            if(a!=null&&b!=null&&Environment.GetEnvironmentVariable("WAVEBAR_QA_CRASH_GAP")==r)Environment.Exit(96);
#endif
            if(b!=null)IO.Move(pin.File(stage,r,false),dest,b);if(progress!=null)progress.Report(++actual,changed.Length);
#if QA_FIXTURE
            int wanted;if(int.TryParse(Environment.GetEnvironmentVariable("WAVEBAR_QA_FAIL_AFTER"),out wanted)&&++done==wanted)throw new IOException("injected fixture failure");
#endif
        }foreach(var b in after.Values)IO.Match(pin.File(home,b.Path,false),b);}
    void Undo(){if(progress!=null)progress.Restoring();foreach(var r in Keys().Reverse()){Item a=One(before,r),b=One(after,r);ParentPins(home,r);ParentPins(backup,r);string dest=Rel(home,r),bk=Rel(backup,r);if(Is(a,b)){if(a!=null)IO.Match(dest,a);continue;}
            if(IO.Exists(bk)){Spec.Check(a!=null,"unexpected backup");IO.Match(bk,a);if(IO.Exists(dest)){Spec.Check(b!=null,"changed file during rollback");IO.Move(dest,pin.File(J("discard"),r,true),b);}IO.Move(bk,pin.File(home,r,true),a);}
            else if(a!=null)IO.Match(dest,a);
            else if(IO.Exists(dest)){// Only a missing staged object denotes a completed rename; never remove a pre-existing identical user file.
                ParentPins(stage,r); Spec.Check(!IO.Exists(Rel(stage,r)),"external file appeared during rollback");IO.Move(dest,pin.File(J("discard"),r,true),b);}}
        foreach(var a in before.Values)IO.Match(pin.File(home,a.Path,false),a);Mark("recovered");}
    void Retire(){// No recursive deletion. Only exact signed obsolete/staged bytes under this transaction.
        foreach(var q in new[]{Tuple.Create(backup,before),Tuple.Create(stage,after),Tuple.Create(J("discard"),after)}){if(!ownsWork||!IO.Exists(q.Item1))continue;
            foreach(var f in q.Item2.Values){ParentPins(q.Item1,f.Path);var p=Rel(q.Item1,f.Path);if(IO.Exists(p))IO.RemoveVerified(p,f);}}
        if(IO.Exists(J(next.Asset.Path)))IO.RemoveVerified(J(next.Asset.Path),next.Asset);
    }
    void TryRetire(){try{Retire();}catch(Exception){/* Never overwrite changes or undo a healthy commit to clean a cache. */}}
    bool RelaunchAndCheck(){if(progress!=null)progress.Restarting();bool fresh;using(var healthy=new EventWaitHandle(false,EventResetMode.ManualReset,EventName("Healthy"),out fresh)){
        Spec.Check(fresh,"health signal already exists");var app=after["WaveBar.exe"];using(var hold=IO.OpenFile(pin.File(home,app.Path,false),false)){IO.Expected(hold,app);
        var si=new ProcessStartInfo(Path.Combine(home,app.Path),"--update-health "+id){UseShellExecute=false,WorkingDirectory=home};
        si.EnvironmentVariables.Remove("WAVEBAR_UPDATE_VIEW_V1");si.EnvironmentVariables.Remove("WAVEBAR_UPDATE_DISPLAY_V1");if(progress!=null)progress.AttachRestartGeometry(si);
        using(var p=Process.Start(si)){Spec.Check(p!=null,"could not launch new application");var sw=Stopwatch.StartNew();while(sw.ElapsedMilliseconds<45000){if(p.HasExited)return false;if(healthy.WaitOne(120)&&!p.HasExited)return true;}
            if(!p.HasExited)throw new Pending("No health acknowledgement. Close the new app normally before recovery.");return false;}}}}
    internal int Run(string[] args){try{return RunInner(args);}finally{
        if(verifiedCleanup){try{bool apply=IO.Exists(J("applying"));if(!apply||IO.Exists(J("committed"))||IO.Exists(J("recovered"))){
            if(!apply&&!IO.Exists(J("aborted")))Mark("aborted");TryRetire();}}catch(Exception){/* retention is safer than an unsafe cleanup */}}}}
    int RunInner(string[] args){if(args.Length==1&&args[0]=="--recover"){Spec.Check(IO.Exists(J("applying"))&&!IO.Exists(J("committed"))&&!IO.Exists(J("recovered")),"no interrupted transaction");
            RootRecovery.WaitForBootstrap(home);LoadOld(tx,"previous.json","previous.sig");LoadNew();Spec.CheckUpdatePathBudget(home,tx,before.Keys,after.Keys,next.Asset.Path);using(var pkg=new Package(J(next.Asset.Path),next)){verifiedCleanup=true;ownsWork=true;BlockRunning();Undo();}return 0;}
        Spec.Check(args.Length==3&&args[0]=="--apply","invalid handoff");int pid;long t;
        Spec.Check(int.TryParse(args[1],out pid)&&pid>0,"invalid PID");Spec.Check(long.TryParse(args[2],out t)&&t>0,"invalid creation time");
        using(var parent=Process.GetProcessById(pid))using(var ready=EventWaitHandle.OpenExisting(EventName("Ready")))using(var commit=EventWaitHandle.OpenExisting(EventName("Commit")))using(var cancel=EventWaitHandle.OpenExisting(EventName("Cancel"))){
            var held=parent.Handle;CheckParent(parent,pid,t);Spec.Check(!IO.Exists(stage)&&!IO.Exists(backup)&&!IO.Exists(J("applying")),"transaction is not fresh");LoadOld(home,Spec.Receipt,Spec.RSig);LoadNew();CheckInitialBudget();CheckOther();
            using(var pkg=new Package(J(next.Asset.Path),next)){
                RecordPrevious();
                Preflight();Spec.Check(!cancel.WaitOne(0)&&!parent.HasExited,"cancelled before staging");IO.FreshDir(stage);IO.FreshDir(backup);ownsWork=true;pin.Add(stage,false);pin.Add(backup,false);pkg.Pass(pin,stage);
                Spec.Check(!cancel.WaitOne(0)&&!parent.HasExited,"cancelled before handoff");progress=HelperProgress.CaptureOwner(pid);ready.Set();
                var wait=Stopwatch.StartNew();while(!commit.WaitOne(50)){Spec.Check(!cancel.WaitOne(0)&&!parent.HasExited&&wait.ElapsedMilliseconds<60000,"consent was not committed");} if(progress!=null)progress.RefreshOwner(); if(!parent.WaitForExit(60000))throw new Pending("WaveBar is still open; nothing was replaced.");
                Spec.Check(!cancel.WaitOne(0),"cancelled before replacement");Preflight();BlockRunning();Mark("applying");if(progress!=null)progress.ShowAfterExit();
                try{Apply();if(!RelaunchAndCheck())throw new IOException("new application exited without a healthy startup");Mark("committed");}
                catch(Pending){throw;}catch{BlockRunning();Undo();throw;}}return 0;}}
    void BlockRunning(){// OS locks are authoritative too. Never terminate any process.
        foreach(var p in Process.GetProcessesByName("WaveBar"))using(p){try{if(String.Equals(p.MainModule.FileName,Path.Combine(home,"WaveBar.exe"),StringComparison.OrdinalIgnoreCase))throw new Pending("Close WaveBar normally before attempting recovery.");}catch(InvalidOperationException){if(!p.HasExited)throw;}}}
    public void Dispose(){if(progress!=null)progress.Dispose();pin.Dispose();}
}
internal sealed class Pending:IOException{internal Pending(string m):base(m){}}
internal static class Program {
    [STAThread]static int Main(string[] args){try{if(RootRecovery.IsRoot())return RootRecovery.Run(args);using(var t=new Transaction())using(var mutex=new Mutex(false,t.LockName())){bool locked=false;try{try{locked=mutex.WaitOne(0);}catch(AbandonedMutexException){locked=true;}
        Spec.Check(locked,"another update is in progress");return t.Run(args);}finally{if(locked)mutex.ReleaseMutex();}}}
        catch(Pending x){Report(x);return 3;}catch(Exception x){Report(x);return 2;}}
    static void Report(Exception x){
#if QA_FIXTURE
        try{File.WriteAllText(Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"fixture-error.txt"),x.ToString());}catch{}
#endif
        Console.Error.WriteLine(x.Message);}
}