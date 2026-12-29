using System;
using System.IO;
using System.Linq;
using System.Collections.Generic;
internal static class LanguageMaintenance {
    internal const string Bundle="translator-v2/";
    static bool IsModel(string rel){return rel.StartsWith(Bundle+"models/",StringComparison.Ordinal)||rel.StartsWith(Bundle+"quality-v1/models/",StringComparison.Ordinal);}
    internal static List<OwnedFiles.Entry> Entries(bool full){
        var list=OwnedFiles.Resource("runtime-content.tsv").Where(e=>full||IsModel(e.rel)).ToList();
        var all=Prepare.Catalog().Values.AsEnumerable();if(full)all=all.Concat(Prepare.RuntimeAssets());
        var cache=all.Select(a=>new OwnedFiles.Entry("WaveBar-offline-cache-v1/"+a.Name,a.Hash,a.Size));
        list.AddRange(cache.GroupBy(x=>x.rel,StringComparer.Ordinal).Select(g=>g.First()));return list;
    }
    // Called with the per-install preparation mutex held. The caller must stop any active translations.
    internal static void AddModels(OwnedFiles plan,bool full){foreach(var e in Entries(full))plan.Plan(e);
        foreach(var a in Prepare.Catalog().Values.Where(x=>x.Quality))plan.StampedRetry(Bundle+".wavebar-quality-retry-v1-"+a.Code+"-"+a.Hash+".txt");
        if(full)foreach(string n in new[]{"translator-v2","translator-v2/models","translator-v2/quality-v1","translator-v2/quality-v1/models","WaveBar-offline-cache-v1"})plan.PinnedDir(n,true);
        Stages(plan);}
    static void Stages(OwnedFiles plan){
      const string prefix=".wavebar-prepare-v2-";
      var runtime=OwnedFiles.Resource("runtime-content.tsv");
      var assets=Prepare.Catalog();
      foreach(string name in plan.StageNames()){
        Guid guid;if(!name.StartsWith(prefix,StringComparison.Ordinal)||!Guid.TryParseExact(name.Substring(prefix.Length),"N",out guid)||!plan.PinnedDir(name))continue;
        string owner=name+"/owner";
        if(!plan.HasPlain(owner))continue; // unmarked folder was never ours
        plan.SmallMarker(owner,"WaveBar offline staging v2 "+guid.ToString("N")+"\n");
        plan.PinnedDir(name,true);  // only after the same held receipt was proved genuine
        var expected=new HashSet<string>(StringComparer.OrdinalIgnoreCase){"owner","archive.tmp","quality-layout/ready"};
        foreach(var f in runtime.Where(e=>!IsModel(e.rel)&&!e.rel.StartsWith(Bundle+"quality-v1/",StringComparison.Ordinal)))
          expected.Add("runtime/"+f.rel.Substring(Bundle.Length));
        foreach(var a in assets.Values){
          string pre="probe-"+a.Stage+"/";expected.Add(pre+"worker.py");expected.Add(pre+"quality.py");
          string dst=(a.Quality?"quality-v1/":"")+"models/"+a.Code+"/";
          foreach(var f in runtime.Where(e=>e.rel.StartsWith(Bundle+dst,StringComparison.Ordinal)))expected.Add(pre+f.rel.Substring(Bundle.Length));
          if(a.Recipe=="marian-ja-ru-2021"){expected.Add(pre+dst+"input.npz");expected.Add(pre+dst+"vocab.yml");}
        }
        var directories=new HashSet<string>(StringComparer.OrdinalIgnoreCase){"runtime/models","quality-layout/models"};
        foreach(string file in expected){int k=file.IndexOf('/');while(k>=0){directories.Add(file.Substring(0,k));k=file.IndexOf('/',k+1);}}
        var queue=new Stack<string>();queue.Push("");int count=0;
        while(queue.Count>0){string parent=queue.Pop();foreach(string leaf in plan.Listed(name+(parent==""?"":"/"+parent))){
          string rel=parent==""?leaf:parent+"/"+leaf;if(++count>4096)throw new IOException("Oversized staging folder");
          if(rel=="owner")continue;
          if(directories.Contains(rel)){if(!plan.PinnedDir(name+"/"+rel,true))throw new IOException("Unexpected staging file");queue.Push(rel);}
          else if(expected.Contains(rel))plan.StagedPath(name+"/"+rel);
          else throw new IOException("Unrecognized staging entry; nothing removed");
        }}
      }
    }
    internal static bool ModelDirectory(string p){
        // Keep the runtime and both "models" roots: empty is valid, missing is not.
        return IsModel(p)||p=="WaveBar-offline-cache-v1"||p.StartsWith(".wavebar-prepare-v2-",StringComparison.Ordinal);
    }
    internal static int Remove(string root){
        using(var p=new OwnedFiles(root)){AddModels(p,false);p.Commit(ModelDirectory);
            Console.WriteLine("removed "+p.Count+" "+p.Bytes);return 0;}
    }
}