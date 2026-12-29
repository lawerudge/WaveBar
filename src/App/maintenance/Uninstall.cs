using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Collections.Generic;
using System.Diagnostics;
using System.Reflection;
using System.Security.Cryptography;
using System.Threading;
using System.Windows.Forms;
using Microsoft.Win32;

internal static class Uninstall {
 internal const string App="WaveBar-1.0.exe";
 internal const string KeyBase=@"Software\Microsoft\Windows\CurrentVersion\Uninstall\WaveBar-1.0";
 static bool Same(string a,string b){return String.Equals(a,b,StringComparison.OrdinalIgnoreCase);}
 internal static string Command(string root){return "\""+Path.Combine(root,"Uninstall.exe")+"\" --from-windows";}
 internal static bool IsOwnArp(string root,string install,string cmd){return Same(install,root)&&Same(cmd,Command(root));}
 static string Tr(string ru,string en){return MaintenanceText.Get(ru,en);}
 static bool Notice(string msg,bool confirm){
   using(var form=new Form{Text="WaveBar 1.0",StartPosition=FormStartPosition.CenterScreen,FormBorderStyle=FormBorderStyle.FixedDialog,MaximizeBox=false,MinimizeBox=false,AutoSize=true,AutoSizeMode=AutoSizeMode.GrowAndShrink,ShowInTaskbar=true}){
     var panel=new FlowLayoutPanel{FlowDirection=FlowDirection.TopDown,WrapContents=false,AutoSize=true,Padding=new Padding(20)};form.Controls.Add(panel);
     panel.Controls.Add(new Label{Text=msg,AutoSize=true,MaximumSize=new System.Drawing.Size(440,0)});
     var row=new FlowLayoutPanel{FlowDirection=FlowDirection.RightToLeft,AutoSize=true,Padding=new Padding(0,12,0,0)};panel.Controls.Add(row);
     var close=new Button{Text=confirm?Tr("Отмена","Cancel"):"OK",AutoSize=true,DialogResult=DialogResult.Cancel};row.Controls.Add(close);
     form.AcceptButton=close;form.CancelButton=close;if(confirm)row.Controls.Add(new Button{Text=Tr("Удалить","Uninstall"),AutoSize=true,DialogResult=DialogResult.Yes});
     return form.ShowDialog()==DialogResult.Yes;
   }}
 static void Show(string msg){Notice(msg,false);}
 internal static string KeyFor(string root){ulong h=0xcbf29ce484222325UL;unchecked{foreach(char c in root){char v=c>='A'&&c<='Z'?(char)(c+32):c;h=(h^(ulong)v)*0x100000001b3UL;}}return KeyBase+"-"+h.ToString("x16");}
 static string Root(){
   string me=Assembly.GetExecutingAssembly().Location;string root=Path.GetDirectoryName(me);
   if(String.IsNullOrEmpty(root)||!Same(Path.GetFileName(me),"Uninstall.exe"))throw new IOException("Unexpected installation folder");
   using(var check=new OwnedFiles(root)){} return root;
 }
 static void Unregister(string root,bool commit){
   // Shared data/settings, native-host registration, other versions and foreign autostart values are never removed.
   using(var baseKey=RegistryKey.OpenBaseKey(RegistryHive.CurrentUser,RegistryView.Registry64)){
     string key=KeyFor(root);
     using(var k=SafeRegistry.Open(baseKey,key,true)){
       if(commit&&k!=null&&IsOwnArp(root,k.GetValue("InstallLocation") as string,k.GetValue("UninstallString") as string)){
          foreach(string n in new[]{"DisplayName","DisplayVersion","Publisher","InstallLocation","DisplayIcon","UninstallString","NoModify","NoRepair"})k.DeleteValue(n,false);
          SafeRegistry.DeleteIfEmpty(k);
       }
     }
     using(var settings=SafeRegistry.Open(baseKey,@"Software\NowPlayingTaskbar",true)){
       if(settings!=null){string localName="ModelDownloadPauseV1_"+key.Substring(key.Length-16);
          if(commit&&settings.GetValue(localName) is int)settings.DeleteValue(localName,false);}
     }
     using(var run=SafeRegistry.Open(baseKey,@"Software\Microsoft\Windows\CurrentVersion\Run",true)){
       if(commit&&run!=null && Same(run.GetValue("NowPlayingTaskbar") as string,"\""+Path.Combine(root,App)+"\""))run.DeleteValue("NowPlayingTaskbar",false);
     }
   }
 }
 internal static void PackagePlan(OwnedFiles plan,bool includeMain=true){
   foreach(var f in OwnedFiles.Resource("package.tsv"))if(includeMain||f.rel!=App)plan.Plan(f);
   LanguageMaintenance.AddModels(plan,true);
 }
 internal static Form MakeForm(string root) {
   var f=new Form{Text="WaveBar 1.0",AutoSize=true,AutoSizeMode=AutoSizeMode.GrowAndShrink,AutoScaleMode=AutoScaleMode.Dpi,
      FormBorderStyle=FormBorderStyle.FixedDialog,MaximizeBox=false,MinimizeBox=false,StartPosition=FormStartPosition.CenterScreen};
   var layout=new TableLayoutPanel{AutoSize=true,ColumnCount=1,RowCount=4,Padding=new Padding(18),Dock=DockStyle.Fill};
   layout.Controls.Add(new Label{AutoSize=true,MaximumSize=new System.Drawing.Size(440,0),Text=Tr("Удалить приложение и его языковые пакеты?","Remove the application and its language packs?")});
   layout.Controls.Add(new Label{AutoSize=true,MaximumSize=new System.Drawing.Size(440,0),Margin=new Padding(3,8,3,12),Text=root});
   layout.Controls.Add(new CheckBox{Name="purge",AutoSize=true,MaximumSize=new System.Drawing.Size(440,0),Checked=false,Text=Tr("Также удалить личные данные WaveBar: пресеты, настройки, шрифты и тексты (общие для всех версий)","Also delete personal WaveBar data: presets, settings, fonts and lyrics (shared by all versions)")});
   var row=new FlowLayoutPanel{AutoSize=true,FlowDirection=FlowDirection.RightToLeft,Dock=DockStyle.Fill,Margin=new Padding(0,12,0,0)};
   var cancel=new Button{Text=Tr("Отмена","Cancel"),AutoSize=true,DialogResult=DialogResult.Cancel};
   var remove=new Button{Text=Tr("Удалить","Uninstall"),AutoSize=true,DialogResult=DialogResult.OK};row.Controls.Add(cancel);row.Controls.Add(remove);layout.Controls.Add(row);
   f.Controls.Add(layout);f.AcceptButton=cancel;f.CancelButton=cancel;return f;
 }
 // Only fixtures call the plan directly; the shipped executable never accepts an external installation path.
 [STAThread] static int Main(string[] args){
  try{
   string root=Root();
   if(args.Length>1||(args.Length==1&&args[0]!="--from-windows"))return 2;
   using(var rootAnchor=new OwnedFiles(root)){
   var app=OwnedFiles.Resource("package.tsv").Single(f=>f.rel==App);
   string binary=Path.Combine(root,App);
   if(!File.Exists(binary)||(File.GetAttributes(binary)&FileAttributes.ReparsePoint)!=0||new FileInfo(binary).Length!=app.bytes)throw new IOException("Application identity is missing or changed");
   using(var sha=SHA256.Create())using(var stream=File.OpenRead(binary)){if(BitConverter.ToString(sha.ComputeHash(stream)).Replace("-","").ToLowerInvariant()!=app.hash)throw new IOException("This is not the matching application build");}
   bool purge=false;using(var form=MakeForm(root)){
     if(form.ShowDialog()!=DialogResult.OK)return 0;
     purge=((CheckBox)form.Controls.Find("purge",true).Single()).Checked;
   }
   if(purge && !Notice(Tr("Профили, настройки, импортированные шрифты и тексты общие для всех версий WaveBar в этой учётной записи. Удалить их без корзины?","Profiles, settings, imported fonts and lyrics are shared by all WaveBar versions for this Windows account. Permanently delete them?"),
      true))return 0;
   bool first;using(var guard=new Mutex(false,@"Local\NowPlayingTaskbar.Single",out first)){
   if(!first){Show(Tr("Закройте все открытые версии WaveBar и повторите удаление.","Close all open WaveBar versions and retry."));return 3;}
   using(var h=SHA256.Create()){
    string tag=BitConverter.ToString(h.ComputeHash(Encoding.UTF8.GetBytes(root.ToUpperInvariant()))).Replace("-","").ToLowerInvariant().Substring(0,24);
    using(var mutex=new Mutex(false,@"Local\WaveBar-Prepare-v2-"+tag)){
     bool held=false;try{try{held=mutex.WaitOne(0);}catch(AbandonedMutexException){held=true;}
      if(!held){Show(Tr("Загрузка ещё идёт. Закройте WaveBar и повторите удаление.","A download is running. Close WaveBar and retry."));return 3;}
      string known=Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
      if(String.IsNullOrEmpty(known)||!Path.IsPathRooted(known))throw new IOException("User-data folder unavailable");
      string localRoot=Path.Combine(known,"WaveBar");
      using(var shared=purge&&Directory.Exists(localRoot)?new OwnedFiles(localRoot):null)
      using(var identity=new OwnedFiles(root))
      using(var p=new OwnedFiles(root)){
        identity.Plan(app); // Keep the validated main image until every other file/registry step succeeds.
        PackagePlan(p,false);
        if(purge){PersonalData.CollectPortable(p);if(shared!=null)PersonalData.CollectLocal(shared);}
        // Plan and hold all verified files first. Registry refuses any linked path before deleting application files.
        if(purge)using(var hive=RegistryKey.OpenBaseKey(RegistryHive.CurrentUser,RegistryView.Registry64)){PersonalData.ClearSettings(hive,localRoot);}
        Unregister(root,false);
        p.Commit(d=>true);if(shared!=null)shared.Commit(d=>true);
        Unregister(root,true);
        identity.Commit(d=>false);
      }
     }finally{if(held)mutex.ReleaseMutex();}
    }
   }
   }
   if(purge)Show(Tr("WaveBar и выбранные личные данные удалены. Закройте это окно. Оставшийся Uninstall.exe можно удалить вручную.","WaveBar and the selected personal data were removed. Close this window. You can delete the remaining Uninstall.exe manually."));
   else Show(Tr("WaveBar удалён. Личные данные сохранены. Закройте это окно. Оставшийся Uninstall.exe можно удалить вручную.","WaveBar was removed. Personal data was kept. Close this window. You can delete the remaining Uninstall.exe manually."));
   return 0;}
  }catch(Exception e){Show(Tr("Удаление не завершено. Закройте WaveBar и повторно запустите Uninstall.exe из папки приложения. Изменённые и посторонние файлы не удаляются.","Removal did not finish. Close WaveBar and retry Uninstall.exe from its folder. Changed or unrecognized files are not removed.")+"\n\n"+e.Message);return 1;}
 }
}