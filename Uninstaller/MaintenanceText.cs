using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Reflection;
using System.Text;
using Microsoft.Win32;
internal static class MaintenanceText {
 static readonly Lazy<Dictionary<string,string[]>> Table=new Lazy<Dictionary<string,string[]>>(Load);
 static readonly Lazy<int> Language=new Lazy<int>(()=>{try{using(var h=RegistryKey.OpenBaseKey(RegistryHive.CurrentUser,RegistryView.Registry64)){return Selected(h,CultureInfo.CurrentUICulture.TwoLetterISOLanguageName);}}catch{return Culture(CultureInfo.CurrentUICulture.TwoLetterISOLanguageName);}});
 internal static int Culture(string name){switch(name){case "ru":return 2;case "pl":return 3;case "uk":return 4;case "de":return 5;case "zh":return 6;case "es":return 8;case "fr":return 9;default:return 1;}}
 internal static int Selected(RegistryKey hive,string fallback){using(var k=SafeRegistry.Open(hive,@"Software\NowPlayingTaskbar",false)){var value=k==null?null:k.GetValue("Language",null,RegistryValueOptions.DoNotExpandEnvironmentNames);if(value is int){int n=(int)value;if(n==1||n==2||n==3||n==4||n==5||n==6||n==8||n==9)return n;}}return Culture(fallback);}
 static Dictionary<string,string[]> Load(){var data=new Dictionary<string,string[]>();using(var f=Assembly.GetExecutingAssembly().GetManifestResourceStream("uninstall_i18n.psv"))using(var rd=new StreamReader(f,Encoding.UTF8)){string line;while((line=rd.ReadLine())!=null){if(line.Length==0)continue;var cells=line.Split('|');if(cells.Length!=7)throw new IOException("Incomplete uninstall language catalog");data.Add(cells[0],cells);}}return data;}
 internal static string Text(int lang,string ru,string en){if(lang==2)return ru;if(lang==1)return en;int n=lang<=6?lang-2:lang-3;string[] row;return Table.Value.TryGetValue(en,out row)&&n>0&&n<7?row[n]:en;}
 internal static string Get(string ru,string en){return Text(Language.Value,ru,en);}
}
