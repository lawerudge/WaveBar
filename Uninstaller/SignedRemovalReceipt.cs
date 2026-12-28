// The signed receipt is created after the standalone uninstaller, so it cannot be in its own embedded catalog.
// Trust only the signed inventory of this exact build, then recheck the two confirmed bytes on pinned handles.
using System;
using System.Collections.Generic;
using System.IO;
using System.Security.Cryptography;
using System.Runtime.Serialization;
using System.Xml;

internal static class SignedRemovalReceipt {
    internal static void AddIfOwned(OwnedFiles plan,List<OwnedFiles.Entry> embedded) {
        byte[] bytes,sig;
        try {
            bytes=plan.ReadSmallBytes(Spec.Receipt,Spec.DocLimit);
            sig=plan.ReadSmallBytes(Spec.RSig,64);
            if(bytes==null||sig==null||sig.Length!=64)return;
            var record=Spec.Parse(bytes,sig,false);
            if(record.Ver!="1.2.0"||record.Files.Count!=embedded.Count+1)return;
            foreach(var e in embedded) {
                Item x;
                if(!record.Files.TryGetValue(e.rel,out x)||x.Path!=e.rel||x.Size!=e.bytes||x.Hash!=e.hash)return;
            }
            Item self;
            if(!record.Files.TryGetValue("Uninstall.exe",out self)||self.Path!="Uninstall.exe"||
               !plan.Matches(new OwnedFiles.Entry(self.Path,self.Hash,self.Size)))return;
        } catch(InvalidDataException){return;}
          catch(IOException){return;}
          catch(UnauthorizedAccessException){return;}
          catch(CryptographicException){return;}
          catch(SerializationException){return;}
          catch(XmlException){return;}
          catch(ArgumentException){return;}
          catch(FormatException){return;}
          catch(OverflowException){return;}
        // If a file changed after validation, fail without committing the plan. Do not silently schedule one half.
        if(!plan.PlanPresent(new OwnedFiles.Entry(Spec.Receipt,Spec.Hash(bytes),bytes.Length))||
           !plan.PlanPresent(new OwnedFiles.Entry(Spec.RSig,Spec.Hash(sig),sig.Length)))
            throw new IOException("Verified update receipt changed during uninstall planning.");
    }
}
