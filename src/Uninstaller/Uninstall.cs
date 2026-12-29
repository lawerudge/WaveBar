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
using System.Drawing;
using System.Drawing.Drawing2D;
using Microsoft.Win32;

[assembly:System.Reflection.AssemblyVersion("1.2.1.0")]
[assembly:System.Reflection.AssemblyFileVersion("1.2.1.0")]
[assembly:System.Reflection.AssemblyInformationalVersion("1.2.1")]
[assembly:System.Reflection.AssemblyProduct("WaveBar 1.2.1")]
[assembly:System.Reflection.AssemblyTitle("WaveBar 1.2.1 Uninstaller")]
[assembly:System.Reflection.AssemblyDescription("WaveBar 1.2.1 Uninstaller")]

internal static class Uninstall {
 internal const string App="WaveBar.exe";
 internal const string KeyBase=@"Software\Microsoft\Windows\CurrentVersion\Uninstall\WaveBar-Portable";
 static bool Same(string a,string b){return String.Equals(a,b,StringComparison.OrdinalIgnoreCase);}
 internal static string Command(string root){return "\""+Path.Combine(root,"Uninstall.exe")+"\" --from-windows";}
 internal static bool IsOwnArp(string root,string install,string cmd){return Same(install,root)&&Same(cmd,Command(root));}
 static string Tr(string ru,string en){return MaintenanceText.Get(ru,en);}
 static bool Notice(string msg,bool confirm){using(var form=UninstallDialog.NoticeWindow(msg,confirm,Tr)){return form.ShowDialog()==DialogResult.Yes;}}
 static void Show(string msg){Notice(msg,false);}
 internal static string KeyFor(string root){ulong h=0xcbf29ce484222325UL;unchecked{foreach(char c in root){char v=c>='A'&&c<='Z'?(char)(c+32):c;h=(h^(ulong)v)*0x100000001b3UL;}}return KeyBase+"-"+h.ToString("x16");}
 static string Root(){
   string me=Assembly.GetExecutingAssembly().Location;string root=Path.GetDirectoryName(me);
   if(String.IsNullOrEmpty(root)||!Same(Path.GetFileName(me),"Uninstall.exe"))throw new IOException("Unexpected installation folder");
   using(var check=new OwnedFiles(root)){} return root;
 }
 static void Unregister(RegistryKey baseKey,string root,bool commit,bool removeLocalModels){
   // Shared data/settings, native-host registration, other versions and foreign autostart values are never removed here.
   {
     string key=KeyFor(root);
     using(var k=SafeRegistry.Open(baseKey,key,true)){
       if(commit&&k!=null&&IsOwnArp(root,k.GetValue("InstallLocation") as string,k.GetValue("UninstallString") as string)){
          foreach(string n in new[]{"DisplayName","DisplayVersion","Publisher","InstallLocation","DisplayIcon","UninstallString","NoModify","NoRepair"})k.DeleteValue(n,false);
          SafeRegistry.DeleteIfEmpty(k);
       }
     }
     if(removeLocalModels)using(var settings=SafeRegistry.Open(baseKey,@"Software\NowPlayingTaskbar",true)){
       if(settings!=null){string localName="ModelDownloadPauseV1_"+key.Substring(key.Length-16);
          if(commit&&settings.GetValue(localName) is int)settings.DeleteValue(localName,false);}
     }
     using(var run=SafeRegistry.Open(baseKey,@"Software\Microsoft\Windows\CurrentVersion\Run",true)){
       if(commit&&run!=null && Same(run.GetValue("NowPlayingTaskbar") as string,"\""+Path.Combine(root,App)+"\""))run.DeleteValue("NowPlayingTaskbar",false);
     }
   }
 }
 internal static void PackagePlan(OwnedFiles plan,bool includeMain=true,bool removeLocalModels=false){
   var embedded=OwnedFiles.Resource("package.tsv");
   SignedRemovalReceipt.AddIfOwned(plan,embedded);
   foreach(var f in embedded)if(includeMain||f.rel!=App)plan.Plan(f);
   if(removeLocalModels)LanguageMaintenance.AddModels(plan,true);
 }
 // Exact removal engine shared by the real UI and private native fixture. The
 // caller verifies the matching app, holds application/Prepare locks, and has
 // explicit confirmation for purge. All paths/hive are explicit for isolation.
 internal sealed class RemovalResult {internal string Shortcut,RegistryWarning,BrowserWarning;}
 internal static RemovalResult RemoveSelected(string root,bool removeLocalModels,bool purge,string localRoot,string desktop,RegistryKey hive,Action<string> inject=null,Action<string> afterRegistryDelete=null){
   var app=OwnedFiles.Resource("package.tsv").Single(f=>f.rel==App);var result=new RemovalResult();
   using(var shared=purge&&Directory.Exists(localRoot)?new OwnedFiles(localRoot):null)
   using(var identity=new OwnedFiles(root))
   using(var p=new OwnedFiles(root))
   using(var settings=purge?PersonalData.PrepareSettings(hive,localRoot):null){
      if(!identity.PlanPresent(app))throw new IOException("Application identity is missing or changed"); // Keep validated main image until other file/record steps finish.
      PackagePlan(p,false,removeLocalModels);
      if(purge){PersonalData.CollectPortable(p);if(shared!=null)PersonalData.CollectLocal(shared);settings.Validate();}
      Unregister(hive,root,false,removeLocalModels);
      if(inject!=null)inject("before-files");
      p.Commit(d=>true);if(inject!=null)inject("after-package-files");
      if(shared!=null)shared.Commit(d=>true);if(inject!=null)inject("after-shared-files");
      // Personal registry changes are intentionally last, after file removals.
      // If value deletion fails, restore only removed values on the same safe handles.
      if(settings!=null)result.RegistryWarning=settings.Commit(afterRegistryDelete);
      // Optional app-owned browser data is independent of shared personal purge;
      // only the install-local receipt and its exact native host may be removed.
      result.BrowserWarning=BrowserMaintenance.RemoveOwned(root,hive);
      result.Shortcut=DesktopShortcut.RemoveOwned(root,desktop);
      Unregister(hive,root,true,removeLocalModels);identity.Commit(d=>false);
   }
   return result;
 }
 internal static Form MakeForm(string root){return UninstallDialog.MainWindow(root,Tr);}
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
   string shortcutNote="";bool removeLocalModels=false,purge=false;using(var form=MakeForm(root)){
     if(form.ShowDialog()!=DialogResult.OK)return 0;
     var models=form.Controls.Find("models",true).OfType<CheckBox>().SingleOrDefault();
     removeLocalModels=models!=null&&models.Checked;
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
       using(var hive=RegistryKey.OpenBaseKey(RegistryHive.CurrentUser,RegistryView.Registry64)){
         var result=RemoveSelected(root,removeLocalModels,purge,localRoot,Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),hive);
         if(result.Shortcut=="Retained conflict"||result.Shortcut=="Unavailable")shortcutNote="\n\n"+Tr("Ярлык на рабочем столе не удалён: принадлежность WaveBar не подтверждена или он недоступен.","The desktop shortcut was retained: its ownership could not be verified or it is unavailable.");
         if(!String.IsNullOrEmpty(result.RegistryWarning))shortcutNote+="\n\n"+result.RegistryWarning;
         if(!String.IsNullOrEmpty(result.BrowserWarning))shortcutNote+="\n\n"+result.BrowserWarning;
         shortcutNote+="\n\n"+Tr("Старые общие файлы расширения браузера и регистрации сохранены для предыдущих версий WaveBar. Если WaveBar Music больше не нужен, удалите расширение вручную в браузере.","Legacy shared browser files and host registrations were kept for older WaveBar versions. If WaveBar Music is no longer needed, remove the extension manually in the browser.");
       }
     }finally{if(held)mutex.ReleaseMutex();}
    }
   }
   }
   if(purge)Show(Tr("WaveBar и выбранные личные данные удалены. Закройте это окно. Оставшийся Uninstall.exe можно удалить вручную.","WaveBar and the selected personal data were removed. Close this window. You can delete the remaining Uninstall.exe manually.")+shortcutNote);
   else Show(Tr("WaveBar удалён. Личные данные сохранены. Закройте это окно. Оставшийся Uninstall.exe можно удалить вручную.","WaveBar was removed. Personal data was kept. Close this window. You can delete the remaining Uninstall.exe manually.")+shortcutNote);
   return 0;}
  }catch(Exception e){Show(Tr("Удаление не завершено. Закройте WaveBar и повторно запустите Uninstall.exe из папки приложения. Изменённые и посторонние файлы не удаляются.","Removal did not finish. Close WaveBar and retry Uninstall.exe from its folder. Changed or unrecognized files are not removed.")+"\n\n"+e.Message);return 1;}
 }
}

/* Presentation only. Uninstall.Main remains the sole owner of removal choices,
   confirmation and the guarded file/registry plan. */
internal sealed class UninstallDialog:Form {
    static readonly Color Canvas=Color.FromArgb(7,11,16),Rail=Color.FromArgb(12,17,25),PanelInk=Color.FromArgb(16,23,32),Field=Color.FromArgb(9,14,20),Border=Color.FromArgb(36,52,66),Ink=Color.FromArgb(239,247,251),Muted=Color.FromArgb(159,178,190),Aqua=Color.FromArgb(32,230,197),Rose=Color.FromArgb(255,132,142),Amber=Color.FromArgb(231,188,119);
    // Exact approved WaveBar artwork, reduced to a 96px PNG for this small window.
    const string LogoPng="iVBORw0KGgoAAAANSUhEUgAAAGAAAABgCAYAAADimHc4AAAAAXNSR0IArs4c6QAAAARnQU1BAACxjwv8YQUAAAAJcEhZcwAADsMAAA7DAcdvqGQAACEYSURBVHhe7XwHkBzHlWVjBjPTXd3VZrzt7oHHOHhLOMIDhCdog0vpjgKN9m612gjtxZ1ErUQuVwqScqfT7nLd7cVytXGMEwGSIjwIQ8IDM5gBQAIk4UFgQHJBAyKrAeT/uPhZLiu7ejDADBWxEZMRP7oqK83P9/L/n5lVM4FAX+pLfakv9aW+1Jf6Ul/qS32pL/Wl/4ipoTAWS90djae+r8fTv9UT6bci8dSeSDy9X0+k9+mJ1N5IPLU3Qr/m9T661xNpS1J79XjaKaPbZelXlEvtjSbq9wiJ1+8223bELGP9Ur2olW+2We+UkcXRyStq2T3UlinpnXo8vVlPpF+OJNL/LZJI3hUIBPqpSPxBUyIxIBYtrv9+NJE+Hi0ecDNaPPCm+ds9iZV0tzyV627ZP4QMvBlN1N/U4+kOvTj9J4HAoCIVm689RWKpFXqi/mTMViaRJsHuS70lbl5UyY8m6hVR27DredvpWm5V9lbP06jHxa8YN41fj6c6wrHkTBWjry3pifRz9uwVysiiKps1KPs610CziSHpDsjZBKl17LbV/G6KPEZpzESEmISx1HdVrHo96fHUSwJ8c9Y7CkW6JMCWHgKQJb3Qjp/OucbimWwpS+yy9eaEjKV+pGLWa0lPJP9KmBy5G48yiuQaWC7JKttDkrLay/EsVzkHYP9xReIpMeHMSSeTkBYkhOPJP1ax63GKxNNLY8SwBT4pka3YLQhQn6uDu5XI5fzqdNWm2rdaPlc5CXA7z7x3x29eW/fCM9SDrqcnqBjecaLVjh5PXTAjv9m5o4CjlM+A1LyuxA8s9bn0mzUBRL4JhOeZXxtdiacfuT0v4G6eT3+JATcjsVR7IBDor2J5R0mPJf8ySo1KHecGXDZPV9R7b14OwGRRCPK054Clzk65XRlAb9vZbZnl7bacNq1+ZAy8ZVxrseLBf1KxvO1Esz8ST/27Hk87BNidZA+sG0B6RJ1VbhtekLztOoDY+blmtgSmt75fW25Z7zilfqQ6KuFZZRP1ZAVHAoFAnorpbSU9nn7Umf0xFXyvdJkvuQmPss6M9hl4FrBmHe+A1b5uQYpUThX/We1XxkcsbCRdb+rx+pvRaP14FdPbSno8+apg0+nMBVq+tpV3f93nThmxXFUH5A+IFzDvwFUQ/Nrw1rf1UnXzttOlOJPPJ98Wq1+7bREL4umnVUy7n2prQ5FY6rzpfmyFs4F1gZfFW+72BuwFzxyYDLzaVnb7av1syZWfQySQnXv/MmDeO8H4dRXWbiddrx8Siae44/8VM8tSIEtUouw8RemsenJduT+/fruTbz1TQcyqo4g8u7Pq+hCiCLkgazV0Z0nXk5Mj5uzPigG3HoANgHst52eXl5+54gHQ53m25GjL1t0DpFze57kf8Op1V2VN3E4EAtPvbDlKB0wuAeYgwlmd+NybnUsD9Blol6KC6hWXFFluUdcBSCLDrucHpHztd9/VM6ft+pvhKBEQKFCx7VYKx5KzVAvwJcBHvCDZCvkMWBWRb4OkAmk/S2M4WI2hQCkEA8UQ6leGWqjGnxgC3NO3okMuEO9UpLGSC+odAmIpEtGBhwCfTt08dabJIKh1FQI8bbj16HxI61+BWl4ZlraMh9qHVkLqiUehetkiSNQ3YjBQgmFNIsJuQ9VNFYdYn2dyme6UlfoTMaA3CAg7BNgdy+AqwGWBKNfzERtkNd/z3PwNBYqxdMwkGL76NzDhyk6Yhu0wAw/BTGyFKZc2wNAXvgd6cT1qBZUSSDL5aj/yhPHpu9uiTiyVgDE9IUBEcicGOOLMbFWZ2xUVGPteBofAL8HypYth3Jf7YBIehwnXD8B4tpdPMvbwu4zdfDrshXl4BCbs+T8YqRyEWlG1F3ifNr3Ey5NKJeoWk0ytZ/1KLuiOg/BsQYAThH0Uu4U4LitL1PbMa7m8fU1uJzF6Mo66ehDG4REYx/bDuKv7YNzVvXwi28Mnsz18KpFgvA2zsR3GbvobCBVVYVhPKoSmrTZ9CHGe9VRk0gUBJ3tiASYBMXsj1hMCzAGaorbjgqOCEI6mUMsvx4Fr/wHG4AkYzQ7CGOMgH8MO8LFX9/EJbK8gYArbzaexnXxG5m2Yg61Q9+h9GAyUOoBQn7b4k5Ldt5+4Y/Ap73gFDwE9Woa6BGTNWNsUswfiire8qrxZ3lvfm59CrbAS4yMnQnPmEIy43g6jWCuMZgdILAL28UlsL7+L7eZT2S4+jb3DZ+F+GLPhNxjqXyEIdNt3+/LrN5fefmKXd+tJbWYRcKdBOFo/RybAH2BbVIW8yvqLDIz6zGyffH/lIw/DaDwBI4w2GMlaYRQ7AGOu7idXJAiYKAjYIwiYSlYAu2D86TWgVw7GcLjWQ4BMgtyPF3T3uTqGXGPzYOEhIN0LLkgsRX1mhY9LylbSO7NlV+Cdkd5B2tfBQDFWf3sVjMZT0GK0QYtxiI9krXwsxQF2gI9n+/lEto9PZnv5FIuA6XwnTOpcC7H6RqD9gQ2Q6n5UXUxxdfQds6KfOlYvEQK7nhFgnmeoBHiBk4FWFfUMXBXJD8til6f2aOlZ+eS3cCSegiZ2CJpYOx/BDvHRgoSDgoAJhumGJrPd/C5BwC6Y3LkOYmmbAAVkKybYfcn9ecG3RR6zlwT5Vx2bHhenoT1ahkoxQO3EVDYXAepsVsGV7508n5kpCHhqlUmA0cGJgBZGVtDGxxABV/cCBeLxbA+fJAjYxafx3TC5cz3E6pvEDjmLAKVPN88e061EBd07RlsEAVEi4I5jQJ0nBqjiEmAr7wXfFamOVoPhfqUYDiQwHCjFcKhGaiu7fSKg4slVOIJcEGuHZouAEayNj2IHyRXxcWwfH8f28AlsDxEAU/kemHxpAxGQZQEe3eNp1ILVWBQox6JAKRblVaAWrsvSQ9bPGZMI7tmgy+UEdj2KAV0SoIAtKZRFAM2yUDVGAnGM1jVh9J4VEHv0MYgtuQ/1VDNqgTiGtVpS2G3fsgbTAh7HFjxN7gearrbzZouAMRSM2QE+hu3nY9k+ThuzibQa4nth8qWNWQTIbYcKqjAYKMOSoSOwbvlCrH9kBdTNmw3R8oFYSBOD9hCOdZiTKGtcikfIwsgkoHcsQFXA7lQmQFbWJIL8bT2G80oxUjEE47/8BZZefA/K8FOoxMtQgx9D9aXDUPrCcxCOpUArqBBk2QNwLeBb2ISnoYEd4Y2sg5MVjGTtfBRr46PZQT5aWMF+Pp5WRFd3wxS+FyZ0boRoutHjguw2iwIlWNIwCsf923O44LM3YSlugxVCNsHCEy9Dw3cfhWD/CgyFaFLI45Z16wJ8awyuC7pTC6AYEKsn8D0W4JkFBLwA35790qwh5Qn8xokYf68NEngN4ngJijPnoMw4AxWZ01CF56EOv4Tqt9+ASOlADAerpDYsAp5aZRJgHOEN7DBvMTooBkALa+MjWCsXewKbAHJDfB+M79xEBIAWNFdBArw4gV+KNfPn4txP18Ni3AcL+Ft8obEBFrF1sDizji/HzfAAvg2T//WHGArWoKbV+RKgikyyS0RPl6FkATF/F+QBWiHAISlUjeGywai/fwhimIGo8RHEjPOQMM5CCTsD5cZpqDJOQXXmFCTxC6hY/c9AJ532EYJMQCOegQZ2mIQ3MZMAWg3ZsYDcEMUCEQf4PhjbuQl0hwCrrYJKLGkZi7O/2AwLcDfMZVv4fLaJL2Ab+D1sPV/M1vGlJJm18BC+AyNf/K+mO7LGZ5Pg/mYT4UPA12EBshKyYrJSKeHztRd/jmEEiBgXQTcuQMz4CBLGeSgxzvIydhoqjdO8lp2E2msnoQ47IbpoOWp5pS5ogWIsf2oVNuAZGCYIkK3AJID2BWQFphvayycLAjZKBJiTJJhXjiPX/Azm4UGYzd6COWwLn8c28wVsE1/INvDFbD1fwtbzZWwtLL++DlbcWAuV4ydisH+lxwJUa8hJRHxAjwmYJRPgguzjgqJeUiLhWgyXD8bguWOo4eegGRchIhFQbJyDUnJDxmmoZiehxjgBtfgJlL/8t6DRCsmadYKAJ1fhcDwrCBguCDgirKBFxIJDfBRrFWdDtDGbwPbAJL4fxnZu9rigUGEVxoeNxKlXNsHMGztgJtvKZ7EtfC7bLKxgIdvIF7ENJgEGkfAmPIDbYeTP/wQL6T2DMsm8ky0HEb0ZA/zBz1ZICIGXX4bhqfOxCD+D0LWPQTM6BQHkhuLCDZ0jKxBuqJLcEFkBXoDK1g2gEXmROtFOKJDA8icfxwY8B8OMozBcckMuAW18rNiYHeDjjf18Ej8IYy/ZBFSbsz9QhpWLF+DduAdmGFsFAbPZW5zckG0Fi9hGvpht4EvZer6crYWVuBlmvP1rCBVWe9yiHwF+eT2PAZYFeFZBnpmugC7f9ytFbeFKLMKvIJj5GEJGJ4QlNxQ3zjlWUG6coljAa/EcVB1/G7TigeIMx7SABJY/RQScFwQMY0eg0ThCKyFoZh1iV2yuhlo5nZJSMJ7AD8IYEYSb0LYAOhmtXrkUZuJeh4BZEgkLjE38Ho8VrONEwMxDfweansRwJGmN0wVZBtz/t+cEzA47FuAHelcElKA2/14PARq7CGHjAuhOMCYrOAPlmTPcJOA8VB7fAVqJRYBtAU89gcPwPAwlCzCIgMMkwgpGCCugQNzKR7ED5pKUt/JR5IKcnbBJQNW9S/Fui4AZbCs3rWArn0cEsC38HrZJWMASsgJyQ7gJZh76BxBjswnIIaobMn97kwAVYAF6tiJmfooIAG3uCkFAUeaTbALYOXM1ZJylJSmnYFyD56H8GFnAAA8BZU89jkPwPAwRBByFBiKAdUATBWOLAArEI9lBPoo2ZbyNj+iCgOnGNpjBtvG72VY+x9jG57GtfD57i9/DNvPFbCNfYpBs4MtwC8xs/Xug3bEfAbndT7113XMCZgkCoikpBvjMfJscyrevA1EMLnkACvGaRYAZB8gNRZhwQzzByA2dhVJrNVSNF3ipcEFZBAARMNg4SlbAh9F+QLIC+WhCrIZ4K4zs3GJuxCQXZBKwD2YYO/jdbAefxbbz2cY2PtfYxucbW/lCw7aCjXyxsVEQcPexfxYEuPsBL9jyryoWAT0Lwh4LkAEOVmEkEMNwQBdgu0J5EfEb+t3voIAIMD6BoEFu6JIVjC9CzLhgBWMi4AxUGmcEAWXH33FjAL0NCxRj2VNPwGA8D4PYURjCjvCh7IgTjGln3MQO8WayAoMs4AAfIyzgLWsZagdhImAZ3o37YUbmbYcAkjnGdj7P2Crc0EK2WZCwyNjIF2U2wLIbWyD14GLMC4SxIFCMBYESsTcoCJRiYaAMCwJlWBioQC0iH12YVhCJiWVoL1iAIMBunNb3CYwkmzH4zW9j0Y9/ioXP/gQKn/kpFj7zEyx69idQ9NxPoXDLRihEBoWZf4ci41MPAXYwjhrnRTA2V0NnoAovQOkxIsBrAaVPPYGD8CMYyN4lKxAWMFzsikk6eMPVdt7E2ngLazV3xjfaoEUQ0OQlYOVSnI77YbrxDp/BiITtfJZBVrCdzzW28vnGW3whkWBYJFBQvr4JFnzxGoz7p/8BTT9eBc3PPgktzz4BLc8+DiOfewJanv7PWL9sLoYjKQz2rxLnWdkWcKdnQURAVIDvEBAJFGPoocew/4WLmIcI/Syha5J8ROiPCAV4Awoyl6HQ+NQiwLQCTZBAe4KLELWsgFZDZcZZqMQLUHJ8J4RUAp58AgfjBRhomAQMZSYB5p6ggzewdt7ADjkkjOKHoNmXgGU4jQjIvMOnsbf5dLaDzzTICrbx2cZWPs94i883KCBv5gutvQHtkJfc2Mjvxe38PtwO9+FWuB83w0O4ER7GDfAwrodHcR3M3/lzSAxpxGD/ai8BsdSHPfkqwiLAigH5JajNXgF5CNgPEfOuXYW8DMlXQvIzVyA/8yX0Nz6HgsznUGBchgLDtgCTBGEFmUsQMToFARQLio3zgoAKvAjFNgF0bC0IiFsEXISBxnsw2HhXEEBWMIx1wHDjsCChURBwiLewgyAIuLRVIaAMq1Yux2l4AKYab8NU5lrBTLZNkDCHSKDjCcN0RUTCPWwDX2Ss50uM9XypsY4vM37PV7A3+L3sNX4/W8MfNNbwB4xX4Y9wPSw6/NcQKR6AIREvbAvo4Ut5y//fFBuR/FLsv36jAL9f5iqa4LskCAIMIuALKDA+swggK7BIyHwKIcyAhtdBv/EJ6BSM2UdABJTSagg7IXF8pycGWBYAgoDMMRjE3oUhgoTDMBzfhyY8A42ZDmg2D+eghd4ZCwK2EQHivN8Jwvcth6l4EKYYO7lLAAXkrXw2vgML8SAswJ0wT1iBHQ828kXGBrEqWsrW8uXsTb6C/Z7fy17n97PX+UPGGv6QsZo/YPwOHsUNMOhby4FiA3mMXgrCFgGhGtTKh2L++XPYDwHzMowIkEj4CvKNK9BfyBfCCvpbJBQan0HRtctQhAxC/+8V0H79a9CvXgL9+id2MOZiU4aXIH5sl08MeBIGYScMMI7DQINIOArD4EMYcGgt1PzmOWi62gbN1zqgyWjnzUY7HwXt0NgpLMAkwHJBFfcuNQnI7ORTmOmGRByA3XzK6dUw/MXvwtT2f8WFuBuEFUixgM6JZAJWsjf4A+x1/iB7jT/E1vCH2Kv8EVwHk/7xe0CBmfrsHQKi6ZsaEaDVoFYyCPNPn7IswCQg3yHBdEOCAOGGTBKEK6JYgAjBX/0v0AIahAP5oP3Zn6OODKIZWhHR+dA5KCEC3tsJoXg9yAQkHl8FaeyEeuN9qDeOwcAbx2HglcOgt0yAgkAAkj/7MTTjCWikV5ZGB2+BI3x451aIJBvMsyCLgMoVy2AatsFdmV3i3fFUIuD6Tj79y228ZNxkyAsUQbR8ME7t+C3cg7thAdsMjhVYp6XLJBLuFyS8xh8kV8Re5d/ADTD+b/4UaIXkuCC9JzEgWjeHVkFEgKanxGvEgldWY8B1QaZcYx43JAjIfAkFGXJFl6GAgvL+3UBLV42kqBLD1Q0Y/vhDiMCnYkUUJxL4BUh88i6EqxtA619uEaBhyV/9CFJ4CVLGcUizYzAIz0Dttlcg2K9UfJCbmD4bG+E9aMp0gAjI18gSDkJizCQg4AmMokAU0999HKbjYZhs7OZT2E7xIddMbOPNr7wABYG42PEW0vH35Gkw7/oOWMB3wALhjqzTUnJD4qBunSDhXkHC6/wBtobfb6yGR3EzDHp4KRT2K5eCcLoHBFgWYAViDBeUYWj0DOz31RWThGuWG7pmWcK1q5BPVmCTcP2KWBH1v3AOQk13YTivBDVa20fqxAe0oZ1bMIxfQsS2gsx5XoqXIfqTZ0ALRFALhDAyfAxWnz8IyRunIWm8z1PsGAzEC1D1j78ACtB0xq8PGYXDPt8PjTeOgh2QR+IxqH/5ZxDsV4xFAR31mqE45t3VcBdv5YIAw/yEZSa2QerPvgWFgYTQjcZJ6/1B/+UbsAgPwELcabojtgkWsY2whG0Ak4S1fIWxlq80fs8fuPYG/yPcDrO2/wJow6aFzV1zz5ehYXcZKpQTO9w4hmYvx/z3T5iuSJE8VyAfr0PBxk0QapiA4UAxarG0SYCeRDpyDv7f32IIDXtfwBO0IspQLOiExLpXIP73v4LyC21Qgx9BLfsA6ogA4zjU037hmf8uCBBHDRVDcMipbdiIx+iYgjcatC9ohVF4GIbt+BcY+NKzMPLDN+AubINJbCdMMnbzu4xdgoTpuA8qlizCokCZqZvQjyyhFNOP3oezTq6BJbgXluAeWIa7YAXugnvxHViJO+A+3CGOrB/Gt2DW2hchWjMUgoXWCyCxbO/5MnR2OCpYFAQIESQUY7hsCAYffAwLn30BC174pZDCF36FhS/+Cgue/yUWfu9pDE1fhGF6z5tfboKvW20QmXRU8fwLWITXrM2Z9a6AnYXia+d4Kb0bwMtQQQd0xgleY3zIa40PeJLcEF6A+KrHgOKDOCYIJ3Fw25vQiO/DcNYODUY7bzTaeIvRysfgURiP78F4bIUJbDdMZLvA/KB3N59ynVzRdkiMGC82UVqUJoglFgkUE9L3LcehTz+FTS/8KTQ/T/IdGPH8d5Ck8fursHbuLAG8Cb67ERPuu0cxIGwSoNkWYINHCtLME5+W2McPsljHEnllYotuDsoFX0gghsHHvo2FmJGOqs/TKSkvNs7ykswZXmqc5mXGKU4EVAsCPoS6zPuQxNMQnb8E6LNFsqZQXgXWr/8XaMSTMJx1QIPRwRsNa2NmtPIRxkE+2jC/nJhIL2wsAqbifj72wzUQLhkoznpIT/O4xT3vohfz5pEDHUMUg30cYQodSZRgUT86ipDPw1wL0PSefBtqEWBagAuiiAc2EVKH3jLSbPKI9Ty/DEMT52DBjcsQuv6x44ai7BzE2VlIsNNABJQbp3iVcZJXCys4wWtvnICaK0chMnyc+IqC2goGElD30ovQiOdoYybcEO2MG1kruSKxOx5pH1UTCYb5ERetiBpf+59QRH/iJKxT1VXW2dXdFe/YPeALAgbcDOs9iwEmAdZZkFcJr3Lmc69yfgo711otavEBWHS8HYP4hTieCDPzqDpqnOMxdkaQUGac5hXsJFQJK/iA1+BZqDy8BYRlkfuJJs0T028/AeK1pTiiIALM4wkioVmcEVlH1db3Q/TyfioehtT3nhQB2NH/VkTQc8eVuuOXcfAh4M5ckBatm2suQ62zIF9QVWW6IdYAyE2FXnoJi/C6+b5AnBF9BGQFMXYW4uwMFLNTUMbojdlJqGEfiG+JSl6iFZC7aqHP0KNjp8Kg60dh2I13zcM6cUZ0iDc4VkBuiD5f2cfH0gdc1/bCxOt7ID5mMobyK5UJZY9HAV/WXeChjs0s61iE2Af0xALs42jFBanKuJ2rCkkzhvYRykBoWRqasRgL8QqSG3LeG7PzEgGnBQGVRMC1k1CNF0Cfswg1euXptJVEragKk7tXwxA8CUPEOZF5RmSS0CaOq0ez/TD66j4Ye3UPTMYOaN72T+IDLDNOyWNSiJDH6Rmzeu8lzYwBPTmO9o0BOYBWxVZMIiCrDL1lyivFojdft6yA3phRLKBXlqYVuG7oBFTjp1C2bQ3QjPeAJjZsxVj6jW/iIDwHg4zD9O5YkDBcOiklNzSa7YOxGfo7syNQvmyp+ErObMMalzxR5DGo41LvnXyJAFrACAu4YwLq5tgEqLPXc+0HsprvJ1SufymGGiZi0WcXMIRXnFeW4l0BLUmNM1DKTkI5dkLF1dMQGTNVfLyVNREidRjsX45161/GYXgRhmYO82HGYUEC7QuaWSvQimi0sR8m4ocw+N9+bgbfiBe0rPH5jUct4+TbwNvS02WotQ8wl6FdKKgqoyqsSEgZDG3u6AV+8PJHEMZrEOGXrK/ozkLiOm3MvoDSr86Avvx+y/dLekjthAorUa8ajsmdr0EDdkID7QsyRMAhaMq081F4lI/DUzB00/+GcLwexKeHMvhSW2rbWfeqOPkyCYKAnrigujnWHsAkQFXATzlVunout0H7h5YpGF79Koa/ugAR/Byi+Jn4iCu2djWEx003d75+4NtC6/b+5qav5vlnYNBHu6ERPxDSjO9By9kdUPfMn0NIqxVfR9OmqVsE5BK1nD8BPQjC4eRsTU9TI+IwLqszNU9I0ievC3FISKOWV45avxIM07nRykdAu+8RCI+cKvLFvyOwwVf7tgdutxOqxaJAHPWaBiyevwhKH3wYiufdg5GqYUhLTnphYh6LqO1JJKj6+Yn8TB6Hh4CeHMYRAWQBfgSoCgjxAz/pdTm3lCSKDRYFRzo/sgNuVjkbeOlaeU4uhk5D6cQ01K9c7GqdOvKM70p82u3yuWeDalvAnb4Rs4KwfRSR1bkiIV8Cuime2eTjFuRyPqBnkazOTtGWz5JSSI6+stqi8d1ijLLuPV4F2UGY3FBXCuaQOyFEAOkZhE/syQJXrqu0KddR68pl1LwsIUv2J0BdVJhE98YqSLggywLk2dNtpX0UvJU47frMStu81TpdiQA9u53b0d8UG3x/ErJE9OEE4TsjQNPq5voGYXVAnk598rujsK/I/dgB0/rNKtuF+JX3y7uluFZAv7KFO5PM0dF2QakPAoFAvoptt1JIT0+QCZA7oeuuXUxXz+y2vGUcF+IHjiDdS7ypg0/Zr12yx+ZgIeserb8Z0lMdKq7dTsFEdV1IT2ayLKCHYgPXE/BsAnO2o5Bol8lZvgcit+15Fh1wMxRNv6niejspPxRJHrOsIGtQ/pLDPSkiK5sLFL+8rvK7FlevO6vvL1ltSRiFiQA99awK6m0lTU/+rbWc8rgBFUBVsa5EBryrmSndQ67+/OrdluRyeT5i9uPj9/3vbxJu9HWhiultpWCkdpq1CnJWQmrHtyN+4KvXXunaovwIUO97T0zwzT69G8ysPs0N7LlAIBVUMb3d1C8USbZbEd1HKZ/Ouym3qmc+t60unUVcrvpqvk2Smp9LQhETYL/2XPBdMty67mSht2EhPfWMCuYdpVAktdxyQ9J+oCufeuvVSlcgunku+H5l5TZygayWUftSy7riT4DfvSnSmKPpm6FI6nIkUlWqYnnHKRhJvUFR3bfDLgYo5+UCSRW1jkqA2o7f9a36UEWtk6u+Ws4Ud5KQ0A44FKl7UsWwRykcrq8I6qkLTkB2XIK6Y3XB8ipqlvcDSL7P9Vx9lquOKm7//m2p12pZ0x1l1zevvZOQhFY+mp5creLXKymk19DG7KpLgqqYPBNU5bzEyIPLBYAqnrpSu2q+/EzWQ+3HW17VV32utultWwgtOyPJQ8XFg6Iqdr2WisKpu0N6+nProElRWlUue1BdD05tK/s+G2g3OKvte3VQ21P77+I5vbb00VW6v2nO/NR+8hQqZr2ewuHaZurMe1BnibNX8O4b/AhRSfCCkVu8wMkil+tOe1099+rpd+2s9cXMT70cCJRFVKy+zlQYCqd+rOmpz8OxgTedY2tnpeSC5R2kPDuzn2Xfe4FRwfCS51dPeeY54pbalidOlnj6tI7nCXgKtqlj4WjqYRWcP1gyz4tSPwrpqUOanuSaTlYxQIgwS+tXFjnPLuuKWV9+ptaVxZtngmJK7jZy6dHVM3NcNMkE6F9pemqLpqe+2RsbrV5LhXr1kFAktSykp7+jRZI/0KLJH2rR5NNaNE2/P9Qiyb+wfq3r9A+DkeQPSKw8EvPerPsXop1I8mmpLl1TPfr9gWg7kqZyTwfdNsQz595sR9RTfs02nD4cPe16UvnU90Ph5B9r0fTcUKi2Rh17X+pLfakv9aW+1Jf6Ul/qS/+B0v8HJsxocEkQ+cIAAAAASUVORK5CYII=";
    readonly Func<string,string,string> translate;
    readonly bool isMain,confirm,fixture;
    readonly string folder,message;
    readonly float fixtureScale;
    readonly Rectangle fixtureWork;
    readonly Panel viewport,content;
    readonly ScrollGutter gutter;
    readonly DarkButton cancel,remove,exit;
    readonly Label title,subtitle,pathTitle,optionsTitle,noticeText,keep;
    readonly DarkCard pathCard,optionsCard,warningCard;
    readonly DarkCheck models,purge;
    readonly TextBox path;
    readonly Label warning;
    readonly ToolTip hint=new ToolTip();
    readonly Image logo;
    Font normal,medium,small,headline,captionFont;
    float scale=1;
    int offset,total,headerHeight,footerHeight;
    bool fitting,ready;
    internal int ContentHeight{get{return total;}}
    internal int ViewHeight{get{return viewport.Height;}}
    internal int Offset{get{return offset;}}
    internal int Range{get{return Math.Max(0,total-viewport.Height);}}
    internal float UiScale{get{return scale;}}
    string T(string ru,string en){return translate(ru,en);}
    int S(float d){return Math.Max(1,(int)Math.Round(d*scale));}
    static GraphicsPath Round(RectangleF r,float q){
       var p=new GraphicsPath();float d=Math.Min(Math.Max(1,2*q),Math.Min(r.Width,r.Height));if(r.Width<=1||r.Height<=1){p.AddRectangle(r);return p;}
       p.AddArc(r.Left,r.Top,d,d,180,90);p.AddArc(r.Right-d,r.Top,d,d,270,90);p.AddArc(r.Right-d,r.Bottom-d,d,d,0,90);p.AddArc(r.Left,r.Bottom-d,d,d,90,90);p.CloseFigure();return p;
    }
    static void FillRound(Graphics g,RectangleF r,float radius,Color bg,Color? edge=null,float penWidth=1){using(var p=Round(r,radius))using(var b=new SolidBrush(bg)){g.FillPath(b,p);if(edge.HasValue)using(var pen=new Pen(edge.Value,penWidth))g.DrawPath(pen,p);}}
    static Label LabelText(string t,Color fg,Color bg=default(Color)){return new Label{Text=t,ForeColor=fg,BackColor=bg.IsEmpty?Canvas:bg,AutoSize=false,UseMnemonic=false,TextAlign=ContentAlignment.TopLeft,Margin=new Padding(0),Padding=new Padding(0),AccessibleRole=AccessibleRole.StaticText};}
    static Font Px(float size,bool semibold=false,float k=1){return new Font(semibold?"Segoe UI Semibold":"Segoe UI",size*k,FontStyle.Regular,GraphicsUnit.Pixel);}
    static Image Logo(){try{using(var input=new MemoryStream(Convert.FromBase64String(LogoPng)))using(var image=Image.FromStream(input)){return new Bitmap(image);}}catch{return null;}}
    internal static UninstallDialog MainWindow(string folder,Func<string,string,string> t,float testScale=0,Rectangle testArea=default(Rectangle)){return new UninstallDialog(folder,null,false,t,testScale,testArea);}
    internal static UninstallDialog NoticeWindow(string message,bool confirm,Func<string,string,string> t,float testScale=0,Rectangle testArea=default(Rectangle)){return new UninstallDialog(null,message,confirm,t,testScale,testArea);}
    UninstallDialog(string root,string msg,bool confirmShared,Func<string,string,string> t,float testScale,Rectangle testArea){
       if(t==null)throw new ArgumentNullException("translate");
       folder=root;message=msg;isMain=root!=null;confirm=confirmShared;translate=t;fixture=testScale>0;fixtureScale=testScale;fixtureWork=testArea;
       logo=Logo();
       Text="WaveBar 1.2.1";AccessibleName=Text;ShowInTaskbar=true;FormBorderStyle=FormBorderStyle.None;MaximizeBox=false;MinimizeBox=false;AutoScaleMode=AutoScaleMode.None;StartPosition=FormStartPosition.CenterScreen;BackColor=Canvas;ForeColor=Ink;KeyPreview=false;
       SetStyle(ControlStyles.AllPaintingInWmPaint|ControlStyles.OptimizedDoubleBuffer|ControlStyles.ResizeRedraw|ControlStyles.UserPaint,true);
       viewport=new Panel{AutoScroll=false,BackColor=Canvas,TabStop=false};content=new Panel{BackColor=Canvas,AutoScroll=false,TabStop=false};
       viewport.Controls.Add(content);Controls.Add(viewport);
       gutter=new ScrollGutter(this,T("Прокрутка содержимого","Scroll content"));Controls.Add(gutter);
       exit=new DarkButton("×",false,true){Name="close",DialogResult=DialogResult.Cancel,AccessibleName=T("Закрыть окно","Close window"),TabStop=false};
       exit.Click+=delegate{DialogResult=DialogResult.Cancel;Close();};Controls.Add(exit);
       cancel=new DarkButton(isMain||confirm?T("Отмена","Cancel"):"OK",false,false){Name="cancel",DialogResult=DialogResult.Cancel,TabIndex=10};
       remove=new DarkButton(T("Удалить","Uninstall"),true,false){Name="remove",DialogResult=isMain?DialogResult.OK:DialogResult.Yes,TabIndex=11};
       Controls.Add(cancel);if(isMain||confirm)Controls.Add(remove);else remove.Visible=false;
       AcceptButton=cancel;CancelButton=cancel;
       title=LabelText(isMain?T("Удаление WaveBar","Uninstall WaveBar"):confirm?T("Удаление личных данных","Delete personal data"):T("Уведомление WaveBar","WaveBar notification"),confirm?Rose:Ink);content.Controls.Add(title);
       if(isMain){
         subtitle=LabelText(T("Удалить WaveBar из этой папки?","Remove WaveBar from this folder?"),Muted);content.Controls.Add(subtitle);
         pathCard=new DarkCard(PanelInk,Border);content.Controls.Add(pathCard);
         pathTitle=LabelText(T("Папка приложения","Application folder"),Muted,PanelInk);pathCard.Controls.Add(pathTitle);
         path=new TextBox{Name="path",Text=root,ReadOnly=true,Multiline=true,WordWrap=true,ScrollBars=ScrollBars.None,BorderStyle=BorderStyle.None,ForeColor=Ink,BackColor=PanelInk,TabIndex=0,TabStop=true,HideSelection=false,AccessibleName=T("Папка приложения","Application folder"),AccessibleDescription=root};pathCard.Controls.Add(path);hint.SetToolTip(path,root);
         optionsCard=new DarkCard(PanelInk,Border);content.Controls.Add(optionsCard);
         optionsTitle=LabelText(T("Дополнительное удаление","Optional removal"),Muted,PanelInk);optionsCard.Controls.Add(optionsTitle);
         models=new DarkCheck(T("Удалить загруженные языковые модели из этой папки","Remove downloaded language models from this folder")){Name="models",Checked=false,TabIndex=1};optionsCard.Controls.Add(models);
         purge=new DarkCheck(T("Также удалить личные данные WaveBar: пресеты, настройки, шрифты и тексты","Also delete personal WaveBar data: presets, settings, fonts and lyrics")){Name="purge",Checked=false,TabIndex=2};optionsCard.Controls.Add(purge);
         warningCard=new DarkCard(Color.FromArgb(47,37,24),Color.FromArgb(80,63,38));optionsCard.Controls.Add(warningCard);
         warning=LabelText(T("Общие для всех версий WaveBar. Потребуется отдельное подтверждение.","Shared by all WaveBar versions. Separate confirmation is required."),Amber,warningCard.BackColor);warningCard.Controls.Add(warning);warning.AccessibleDescription=warning.Text;purge.AccessibleDescription=warning.Text;
         keep=LabelText(T("По умолчанию модели и личные данные сохраняются.","Models and personal data are kept by default."),Muted);content.Controls.Add(keep);
       }else{
         noticeText=LabelText(message??String.Empty,Ink);content.Controls.Add(noticeText);
       }
       Wire(viewport);
       ready=true;
       var area=fixture?fixtureWork:Screen.PrimaryScreen.WorkingArea;
       float k=fixture?fixtureScale:ReadScale();
       ApplyLayout(area,k,true);
    }
    float ReadScale(){try{using(var g=CreateGraphics())return Math.Max(.75f,g.DpiX/96f);}catch{return 1;}}
    void Wire(Control c){
      c.MouseWheel+=delegate(object sender,MouseEventArgs e){SetOffset(offset-Math.Sign(e.Delta)*S(52));var h=e as HandledMouseEventArgs;if(h!=null)h.Handled=true;};
      if(c!=content&&c!=viewport)c.Enter+=delegate{Reveal(c);};
      foreach(Control x in c.Controls)Wire(x);
    }
    void Reveal(Control c){if(!c.CanFocus||!c.IsHandleCreated||!viewport.IsHandleCreated)return;
      Point q=viewport.PointToClient(c.PointToScreen(Point.Empty));if(q.Y<0)SetOffset(offset+q.Y-S(6));else if(q.Y+c.Height>viewport.Height)SetOffset(offset+q.Y+c.Height-viewport.Height+S(6));
    }
    internal void SetOffset(int y){offset=Math.Max(0,Math.Min(Range,y));content.Location=new Point(0,-offset);gutter.Invalidate();}
    static int Measured(string t,Font f,int w){return TextRenderer.MeasureText(t,f,new Size(Math.Max(1,w),100000),TextFormatFlags.NoPadding|TextFormatFlags.WordBreak|TextFormatFlags.NoPrefix).Height;}
    int PutLabel(Label label,int x,int y,int w,Font f,int min=1){label.Font=f;int h=Math.Max(min,Measured(label.Text,f,w)+S(3));label.SetBounds(x,y,w,h);return h;}
    void Fonts(){var old=new[]{normal,medium,small,headline,captionFont};normal=Px(14,false,scale);medium=Px(14,true,scale);small=Px(12,true,scale);headline=Px(23,true,scale);captionFont=Px(14,true,scale);Font=normal;cancel.Font=medium;remove.Font=medium;exit.Font=medium;
        // Reflow assigns the new font to all labels and controls immediately.
        foreach(Control v in Walk(content)){if(v is Label)v.Font=normal;else if(v is CheckBox||v is TextBox)v.Font=normal;}
        foreach(var f in old)if(f!=null)f.Dispose();
    }
    static IEnumerable<Control> Walk(Control c){foreach(Control x in c.Controls){yield return x;foreach(var v in Walk(x))yield return v;}}
    int CheckLayout(DarkCheck c,int x,int y,int w){c.Font=normal;c.ScaleFactor=scale;int h=Math.Max(S(28),Measured(c.Text,normal,Math.Max(S(24),w-S(30)))+S(5));c.SetBounds(x,y,w,h);return h;}
    internal void ApplyLayout(Rectangle area,float k,bool center){
      if(fitting||!ready||area.Width<=0||area.Height<=0)return;fitting=true;SuspendLayout();content.SuspendLayout();viewport.SuspendLayout();
      try{
       scale=Math.Max(.75f,k);Fonts();
       int margin=S(12),prefW=S(isMain?560:520),prefH=S(isMain?500:confirm?250:318);
       int w=Math.Min(prefW,Math.Max(S(220),area.Width-margin*2)),h=Math.Min(prefH,Math.Max(S(180),area.Height-margin*2));
       // Very small screens still keep the dialog inside the available work area.
       w=Math.Min(w,Math.Max(1,area.Width-2));h=Math.Min(h,Math.Max(1,area.Height-2));
       int pad=S(24),footer=S(62),header=S(46);
       headerHeight=header;footerHeight=footer;
       MinimumSize=Size.Empty;MaximumSize=Size.Empty;ClientSize=new Size(w,h);Size fixedSize=Size;MinimumSize=fixedSize;MaximumSize=fixedSize;
       exit.ScaleFactor=scale;exit.SetBounds(w-S(42),S(7),S(34),S(32));
       cancel.ScaleFactor=remove.ScaleFactor=scale;
       int footY=h-footer+S(12),btnH=S(34);
       int bw=Math.Max(S(96),TextRenderer.MeasureText(cancel.Text,medium).Width+S(24));
       int rw=(isMain||confirm)?Math.Max(S(102),TextRenderer.MeasureText(remove.Text,medium).Width+S(24)):0;
       int gap=S(12);int available=Math.Max(2,w-pad*2-gap);
       if(rw>0&&rw+bw>available){bw=available/2;rw=available-bw;}
       cancel.SetBounds(w-pad-rw-(rw>0?gap:0)-bw,footY,bw,btnH);
       if(rw>0)remove.SetBounds(w-pad-rw,footY,rw,btnH);
       int vy=header,vh=Math.Max(1,h-footer-header),gw=S(12);
       viewport.SetBounds(0,vy,Math.Max(1,w-gw),vh);gutter.ScaleFactor=scale;gutter.SetBounds(w-gw,vy,gw,vh);
       int cw=viewport.Width;content.Width=cw;
       // Normal viewport keeps the same 24dip left/right margins, independent of gutter.
       int contentW=Math.Max(1,cw-S(24)-S(12));int x=S(24);int y=S(14);
       y+=PutLabel(title,x,y,contentW,headline,S(33))+S(7);
       if(isMain){
         y+=PutLabel(subtitle,x,y,contentW,normal,S(23))+S(12);
         int ix=S(14),inner=Math.Max(1,contentW-2*ix),top=S(10);
         pathCard.ScaleFactor=scale;
         top+=PutLabel(pathTitle,ix,top,inner,small,S(18))+S(3);
         path.Font=medium;int ph=Math.Max(S(23),Math.Min(S(74),Measured(folder,medium,inner-S(8))+S(5)));path.SetBounds(ix,top,inner,ph);
         top+=ph+S(10);pathCard.SetBounds(x,y,contentW,top);y+=top+S(12);
         optionsCard.ScaleFactor=warningCard.ScaleFactor=scale;
         top=S(10);top+=PutLabel(optionsTitle,ix,top,inner,medium,S(23))+S(5);
         top+=CheckLayout(models,ix,top,inner)+S(9);
         top+=CheckLayout(purge,ix,top,inner)+S(7);
         int wx=S(10),ww=Math.Max(1,inner-2*wx);
         int warnH=PutLabel(warning,wx,S(5),ww,small,S(18))+S(10);
         warningCard.SetBounds(ix,top,inner,warnH);top+=warnH+S(11);
         optionsCard.SetBounds(x,y,contentW,top);y+=top+S(8);
         y+=PutLabel(keep,x,y,contentW,small,S(20));
       }else{
         y+=PutLabel(noticeText,x,y,contentW,normal,S(36));
       }
       total=y+S(8);content.Height=total;gutter.TabStop=Range>0;gutter.Visible=Range>0;SetOffset(offset);
       var old=Region;using(var r=Round(new RectangleF(0,0,w,h),S(12)))Region=new Region(r);if(old!=null)old.Dispose();
       if(center)Location=new Point(area.Left+(area.Width-w)/2,area.Top+(area.Height-h)/2);
       Invalidate();
      }finally{viewport.ResumeLayout(false);content.ResumeLayout(false);ResumeLayout(false);fitting=false;}
    }
    protected override void OnLoad(EventArgs e){base.OnLoad(e);if(!fixture)ApplyLayout(Screen.FromControl(this).WorkingArea,ReadScale(),true);}
    protected override void OnShown(EventArgs e){base.OnShown(e);ActiveControl=cancel;cancel.Focus();}
    protected override void OnPaintBackground(PaintEventArgs e){
       e.Graphics.Clear(Canvas);var g=e.Graphics;g.SmoothingMode=SmoothingMode.AntiAlias;using(var b=new SolidBrush(Rail))g.FillRectangle(b,0,0,Width,headerHeight);
       using(var pen=new Pen(Border,Math.Max(1,scale))){g.DrawLine(pen,S(20),headerHeight-1,Width-S(20),headerHeight-1);g.DrawLine(pen,S(24),Height-footerHeight,Width-S(24),Height-footerHeight);}
       if(logo!=null){g.InterpolationMode=InterpolationMode.HighQualityBicubic;int side=S(28);g.DrawImage(logo,new Rectangle(S(16),(headerHeight-side)/2,side,side));}
       TextRenderer.DrawText(g,Text,captionFont,new Rectangle(S(53),0,Math.Max(1,Width-S(106)),headerHeight),Ink,TextFormatFlags.SingleLine|TextFormatFlags.NoPadding|TextFormatFlags.VerticalCenter|TextFormatFlags.EndEllipsis);
       using(var p=Round(new RectangleF(.5f,.5f,Math.Max(1,Width-1),Math.Max(1,Height-1)),S(12)))using(var pen=new Pen(Border,Math.Max(1f,scale)))g.DrawPath(pen,p);
    }
    protected override void WndProc(ref Message m){
       const int WM_NCHITTEST=0x84,WM_SYSCOMMAND=0x112,WM_DPICHANGED=0x02e0;
       if(m.Msg==WM_SYSCOMMAND){int c=(int)m.WParam&0xfff0;if(c==0xf000||c==0xf030){m.Result=IntPtr.Zero;return;}}
       base.WndProc(ref m);
       if(m.Msg==WM_NCHITTEST&&ready){long l=m.LParam.ToInt64();var p=PointToClient(new Point(unchecked((short)(l&65535)),unchecked((short)((l>>16)&65535))));
         if(p.Y>=S(3)&&p.Y<headerHeight&&p.X>=S(3)&&p.X<Width-S(3)&&!exit.Bounds.Contains(p))m.Result=new IntPtr(2);
         else if(p.X>=0&&p.X<Width&&p.Y>=0&&p.Y<Height)m.Result=new IntPtr(1);
       }
       if(m.Msg==WM_DPICHANGED&&!fixture&&ready&&!fitting){int dpi=(int)(m.WParam.ToInt64()&65535);if(dpi>0)ApplyLayout(Screen.FromControl(this).WorkingArea,dpi/96f,false);}
    }
    protected override void Dispose(bool b){if(b){hint.Dispose();if(logo!=null)logo.Dispose();if(normal!=null)normal.Dispose();if(medium!=null)medium.Dispose();if(small!=null)small.Dispose();if(headline!=null)headline.Dispose();if(captionFont!=null)captionFont.Dispose();}base.Dispose(b);}
    sealed class DarkCard:Panel{
       readonly Color fill,edge;internal float ScaleFactor=1;
       internal DarkCard(Color f,Color e){fill=f;edge=e;BackColor=f;SetStyle(ControlStyles.AllPaintingInWmPaint|ControlStyles.OptimizedDoubleBuffer|ControlStyles.ResizeRedraw|ControlStyles.UserPaint,true);}
       protected override void OnPaintBackground(PaintEventArgs e){e.Graphics.Clear(Parent==null?Canvas:Parent.BackColor);e.Graphics.SmoothingMode=SmoothingMode.AntiAlias;FillRound(e.Graphics,new RectangleF(.5f,.5f,Math.Max(1,Width-1),Math.Max(1,Height-1)),10*ScaleFactor,fill,edge,Math.Max(1,ScaleFactor));}
    }
    sealed class DarkCheck:CheckBox{
       internal float ScaleFactor=1;bool hover;
       internal DarkCheck(string t){Text=t;BackColor=PanelInk;ForeColor=Ink;AutoSize=false;CheckAlign=ContentAlignment.MiddleLeft;UseVisualStyleBackColor=false;UseMnemonic=false;AccessibleName=t;AccessibleRole=AccessibleRole.CheckButton;SetStyle(ControlStyles.AllPaintingInWmPaint|ControlStyles.OptimizedDoubleBuffer|ControlStyles.UserPaint|ControlStyles.ResizeRedraw,true);}
       protected override void OnPaint(PaintEventArgs e){var g=e.Graphics;g.Clear(PanelInk);g.SmoothingMode=SmoothingMode.AntiAlias;float k=ScaleFactor,side=18*k,y=3*k;
          var r=new RectangleF(1*k,y,side,side);FillRound(g,r,4*k,Checked?Aqua:Field,Checked||hover?Aqua:Border,Math.Max(1,k));
          if(Checked)using(var pen=new Pen(Color.FromArgb(0,36,32),2*k)){pen.StartCap=LineCap.Round;pen.EndCap=LineCap.Round;pen.LineJoin=LineJoin.Round;g.DrawLines(pen,new[]{new PointF(5*k,y+9*k),new PointF(8*k,y+12.5f*k),new PointF(15*k,y+5.5f*k)});}
          int x=(int)Math.Ceiling(30*k);var textRect=new Rectangle(x,0,Math.Max(1,Width-x),Height);
          TextRenderer.DrawText(g,Text,Font,textRect,Ink,TextFormatFlags.NoPadding|TextFormatFlags.NoPrefix|TextFormatFlags.WordBreak);
          if(Focused&&ShowFocusCues)ControlPaint.DrawFocusRectangle(g,Rectangle.Inflate(textRect,-1,-1),Ink,PanelInk);
       }
       protected override void OnMouseEnter(EventArgs e){hover=true;Invalidate();base.OnMouseEnter(e);}
       protected override void OnMouseLeave(EventArgs e){hover=false;Invalidate();base.OnMouseLeave(e);}
       protected override void OnCheckedChanged(EventArgs e){Invalidate();base.OnCheckedChanged(e);}
       protected override void OnGotFocus(EventArgs e){Invalidate();base.OnGotFocus(e);}
       protected override void OnLostFocus(EventArgs e){Invalidate();base.OnLostFocus(e);}
    }
    sealed class DarkButton:Button{
       readonly bool destructive,caption;internal float ScaleFactor=1;bool hover,down;
       internal DarkButton(string t,bool red,bool cap){Text=t;destructive=red;caption=cap;UseVisualStyleBackColor=false;FlatStyle=FlatStyle.Flat;FlatAppearance.BorderSize=0;UseMnemonic=false;ForeColor=Ink;AccessibleName=t;AccessibleRole=AccessibleRole.PushButton;
       SetStyle(ControlStyles.UserPaint|ControlStyles.AllPaintingInWmPaint|ControlStyles.OptimizedDoubleBuffer|ControlStyles.ResizeRedraw,true);}
       protected override void OnPaint(PaintEventArgs e){var g=e.Graphics;g.Clear(caption?Rail:Canvas);g.SmoothingMode=SmoothingMode.AntiAlias;float k=ScaleFactor;
          Color bg=caption?(hover?Color.FromArgb(59,28,37):Rail):destructive?(down?Color.FromArgb(89,34,47):hover?Color.FromArgb(74,34,45):Color.FromArgb(59,28,37)):(down?Color.FromArgb(21,46,48):hover?PanelInk:Field);
          Color edge=destructive?Color.FromArgb(135,64,76):Aqua;
          if(caption){FillRound(g,new RectangleF(1,1,Math.Max(1,Width-2),Math.Max(1,Height-2)),7*k,bg);using(var p=new Pen(hover?Rose:Muted,Math.Max(1,1.5f*k))){float x=Width/2f,y=Height/2f,r=5*k;p.StartCap=LineCap.Round;p.EndCap=LineCap.Round;g.DrawLine(p,x-r,y-r,x+r,y+r);g.DrawLine(p,x+r,y-r,x-r,y+r);}return;}
          FillRound(g,new RectangleF(1,1,Math.Max(1,Width-2),Math.Max(1,Height-2)),9*k,bg,Focused&&ShowFocusCues?Aqua:edge,Math.Max(1,k));
          TextRenderer.DrawText(g,Text,Font,ClientRectangle,destructive?Rose:Ink,TextFormatFlags.HorizontalCenter|TextFormatFlags.VerticalCenter|TextFormatFlags.SingleLine|TextFormatFlags.NoPrefix|TextFormatFlags.EndEllipsis);
          if(Focused&&ShowFocusCues){var r=Rectangle.Inflate(ClientRectangle,-3,-3);if(r.Width>0&&r.Height>0)ControlPaint.DrawFocusRectangle(g,r,destructive?Rose:Ink,bg);}
       }
       protected override void OnMouseEnter(EventArgs e){hover=true;Invalidate();base.OnMouseEnter(e);}
       protected override void OnMouseLeave(EventArgs e){hover=down=false;Invalidate();base.OnMouseLeave(e);}
       protected override void OnMouseDown(MouseEventArgs e){down=e.Button==MouseButtons.Left;Invalidate();base.OnMouseDown(e);}
       protected override void OnMouseUp(MouseEventArgs e){down=false;Invalidate();base.OnMouseUp(e);}
       protected override void OnGotFocus(EventArgs e){Invalidate();base.OnGotFocus(e);}
       protected override void OnLostFocus(EventArgs e){Invalidate();base.OnLostFocus(e);}
    }
    sealed class ScrollGutter:Control{
       readonly UninstallDialog owner;internal float ScaleFactor=1;bool hover,drag;int grab;
       internal ScrollGutter(UninstallDialog f,string label){owner=f;AccessibleName=label;AccessibleRole=AccessibleRole.ScrollBar;SetStyle(ControlStyles.UserPaint|ControlStyles.AllPaintingInWmPaint|ControlStyles.OptimizedDoubleBuffer|ControlStyles.Selectable,true);}
       Rectangle Thumb(){int space=Math.Max(1,Height-8),range=owner.Range;if(range==0)return Rectangle.Empty;int n=Math.Min(space,Math.Max(22,(int)Math.Round((double)owner.ViewHeight/Math.Max(1,owner.ContentHeight)*space)));int y=4+(int)Math.Round((space-n)*(double)owner.Offset/Math.Max(1,range));int width=Math.Max(3,(int)Math.Round((hover||drag?6:4)*ScaleFactor));return new Rectangle((Width-width)/2,y,width,n);}
       void MoveThumb(int y){var r=Thumb();int travel=Math.Max(1,Height-8-r.Height);owner.SetOffset((int)Math.Round(Math.Min(1d,Math.Max(0d,(double)(y-grab-4)/travel))*owner.Range));}
       protected override void OnPaint(PaintEventArgs e){e.Graphics.Clear(Canvas);var r=Thumb();if(r.IsEmpty)return;e.Graphics.SmoothingMode=SmoothingMode.AntiAlias;FillRound(e.Graphics,r,r.Width/2f,drag?Aqua:hover?Muted:Color.FromArgb(50,76,88));}
       protected override void OnMouseEnter(EventArgs e){hover=true;Invalidate();base.OnMouseEnter(e);}
       protected override void OnMouseLeave(EventArgs e){hover=false;Invalidate();base.OnMouseLeave(e);}
       protected override void OnMouseDown(MouseEventArgs e){base.OnMouseDown(e);if(e.Button!=MouseButtons.Left||owner.Range==0)return;Focus();var t=Thumb();grab=t.Contains(e.Location)?e.Y-t.Top:t.Height/2;drag=true;Capture=true;MoveThumb(e.Y);}
       protected override void OnMouseMove(MouseEventArgs e){if(drag)MoveThumb(e.Y);base.OnMouseMove(e);}
       protected override void OnMouseUp(MouseEventArgs e){drag=false;Capture=false;Invalidate();base.OnMouseUp(e);}
       protected override void OnMouseCaptureChanged(EventArgs e){if(!Capture){drag=false;Invalidate();}base.OnMouseCaptureChanged(e);}
       protected override void OnMouseWheel(MouseEventArgs e){owner.SetOffset(owner.Offset-Math.Sign(e.Delta)*owner.S(52));base.OnMouseWheel(e);}
       protected override bool IsInputKey(Keys k){var a=k&Keys.KeyCode;return a==Keys.Up||a==Keys.Down||a==Keys.PageUp||a==Keys.PageDown||a==Keys.Home||a==Keys.End||base.IsInputKey(k);}
       protected override void OnKeyDown(KeyEventArgs e){int q=owner.Offset;switch(e.KeyCode){case Keys.Up:q-=owner.S(35);break;case Keys.Down:q+=owner.S(35);break;case Keys.PageUp:q-=Height;break;case Keys.PageDown:q+=Height;break;case Keys.Home:q=0;break;case Keys.End:q=owner.Range;break;default:base.OnKeyDown(e);return;}owner.SetOffset(q);e.Handled=true;}
    }
}

