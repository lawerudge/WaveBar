//! Imported faces are private to WaveBar. Only normalized local font bytes
//! are retained, so moving a user's original file cannot break their settings.
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock, RwLock},
};
use windows::Win32::Graphics::{
    DirectWrite::*,
    Gdi::{AddFontMemResourceEx, RemoveFontMemResourceEx},
};

use super::{Catalog, FontName};
const LIMIT: usize = 32 * 1024 * 1024;
const MAX_FACES: usize = 128;
struct Import {
    key:u64,
    families:Vec<u32>,
    handle:usize,
    bytes:usize,
}
struct Collection {
    fonts: Catalog,
    bytes: usize,
    ids: Vec<Import>,
}
static COLLECTION: OnceLock<RwLock<Collection>> = OnceLock::new();
fn dir() -> PathBuf {
    crate::storage::root().join("Fonts")
}
fn read(path: &Path) -> Result<Vec<u8>, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    if !f.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Выберите файл шрифта".into());
    }
    let mut buf = Vec::new();
    f.take((LIMIT + 1) as u64).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    if buf.len() > LIMIT {
        return Err("Шрифт больше 32 МБ".into());
    }
    Ok(buf)
}
fn unpack(buf: Vec<u8>) -> Option<Vec<u8>> {
    if !(buf.starts_with(b"wOFF") || buf.starts_with(b"wOF2")) {
        return Some(buf);
    }
    let declared = u32::from_be_bytes(buf.get(16..20)?.try_into().ok()?) as usize;
    if !(12..=LIMIT).contains(&declared) {
        return None;
    }
    unsafe {
        let factory: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let ptr = buf.as_ptr().cast();
        let kind = factory.AnalyzeContainerType(ptr, buf.len() as u32);
        let stream = factory.UnpackFontFile(kind, ptr, buf.len() as u32).ok()?;
        let len = stream.GetFileSize().ok()?;
        if !(12..=LIMIT as u64).contains(&len) {
            return None;
        }
        let (mut fragment, mut context) = (std::ptr::null_mut(), std::ptr::null_mut());
        stream.ReadFileFragment(&mut fragment, 0, len, &mut context).ok()?;
        let bytes =
            (!fragment.is_null()).then(|| std::slice::from_raw_parts(fragment.cast::<u8>(), len as usize).to_vec());
        stream.ReleaseFileFragment(context);
        bytes
    }
}
fn names(data: &[u8]) -> Vec<String> {
    let mut families = Vec::new();
    use read_fonts::{FileRef, TableProvider, types::NameId};
    let Ok(file) = FileRef::new(data) else {return families};
    for face in file.fonts().take(MAX_FACES).flatten() {
        let Ok(table)=face.name() else {continue};
        let name=table.name_record().iter().take(4096)
            .filter(|s| s.name_id()==NameId::FAMILY_NAME && s.is_unicode() && s.length()<=64)
            .filter_map(|s|Some((s.language_id()==0x409,s.string(table.string_data()).ok()?.to_string())))
            .filter(|(_, name)| {
                !name.trim().is_empty() && name.encode_utf16().count() < 32 && !name.chars().any(char::is_control)
            })
            .max_by_key(|(en, _)| *en);
        if let Some((_, name)) = name {
            if !families.contains(&name) {
                families.push(name);
            }
        }
    }
    families
}
fn hash(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf29ce484222325, |v, b| (v ^ *b as u64).wrapping_mul(0x100000001b3))
}
impl Collection {
    fn add(&mut self, bytes: &[u8], save: Option<&Path>) -> Result<u32, String> {
        let key = hash(bytes);
        if let Some(file)=self.ids.iter().find(|v|v.key==key){
            return Ok(file.families[0]);
        }
        let mut families = names(bytes);
        if families.is_empty() {
            return Err("Нет поддерживаемых семейств шрифтов в файле.".into());
        }
        if self.bytes + bytes.len() > 128 * 1024 * 1024
            || self.fonts.len() + families.len() > super::standard().len() + MAX_FACES
            || self.ids.len() >= 128
        {
            return Err("Достигнут лимит библиотеки шрифтов (128 МБ или 128 файлов / семейств).".into());
        }
        let mut count = 0;
        let handle = unsafe { AddFontMemResourceEx(bytes.as_ptr().cast(), bytes.len() as u32, None, &raw mut count) };
        if handle.0.is_null() {
            return Err("Windows не удалось загрузить шрифт.".into());
        }
        families.retain(|name| crate::face_exists(name));
        let result = (|| -> Result<(), String> {
            if families.is_empty() {
                return Err("Семейство недоступно для отрисовки Windows.".into());
            }
            if let Some(folder) = save {
                use std::io::Write;
                std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
                let path = folder.join(format!("{key:016x}.sfnt"));
                if !path.exists() {
                    let mut file = std::fs::File::create_new(&path).map_err(|e| e.to_string())?;
                    if let Err(e) = file.write_all(bytes) {
                        drop(file);
                        let _ = std::fs::remove_file(path);
                        return Err(e.to_string());
                    }
                } else if read(&path)? != bytes {
                    return Err("Конфликт имён файлов шрифтов.".into());
                }
            }
            Ok(())
        })();
        if let Err(err) = result {
            unsafe {
                let _ = RemoveFontMemResourceEx(handle);
            }
            return Err(err);
        }
        let mut fonts = self.fonts.to_vec();
        let mut ids=Vec::new();
        for family in families {
            let id = 0x40000000 | ((hash(family.as_bytes()) as u32) & 0x3fffffff);
            if !fonts.iter().any(|e| e.0 == id) {
                // Old picker snapshots may still reference this name. Their
                // Arc ownership is independent from GDI's registration lifetime.
                fonts.push((id, FontName::Imported(Arc::<str>::from(family))));
            }
            ids.push(id);
        }
        self.fonts = fonts.into();
        self.bytes += bytes.len();
        let id=ids[0];
        self.ids.push(Import{key, families:ids,handle:handle.0 as usize,bytes:bytes.len()});
        Ok(id)
    }
}
impl Collection {
    fn remove(&mut self,folder:&Path,id:u32)->Result<(),String>{
        use std::os::windows::fs::MetadataExt;
        let regular=|p:&Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes()&0x400==0);
        if id<0x40000000 || !self.ids.iter().any(|v|v.families.contains(&id))
            || !regular(folder) || !folder.parent().is_some_and(regular) {
            return Err("Удаление недоступно".into());
        }
        let mut pending=Vec::new();
        // Preflight every face/weight. Only the exact private, hashed copies
        // created by add() qualify, never an original chosen in a file dialog.
        for (i,font) in self.ids.iter().enumerate().rev().filter(|(_,v)|v.families.contains(&id)){
            let path=folder.join(format!("{:016x}.sfnt",font.key));
            if !regular(&path) || hash(&read(&path)?)!=font.key {return Err("Удаление недоступно".into())}
            pending.push((i,path));
        }
        for (i,path) in pending {
            std::fs::remove_file(path).map_err(|e|e.to_string())?;
            let font=self.ids.remove(i);
            unsafe{let _=RemoveFontMemResourceEx(windows::Win32::Foundation::HANDLE(font.handle as *mut _));}
            self.bytes-=font.bytes;
            self.fonts=self.fonts.iter().filter(|(face,_)|*face<0x40000000 ||
                self.ids.iter().any(|v|v.families.contains(face))).cloned().collect::<Vec<_>>().into();
        }
        Ok(())
    }
}

pub fn removal_names(id:u32)->String{
    let c=collection().read().unwrap_or_else(|e|e.into_inner());
    c.fonts.iter().filter(|(face,_)|c.ids.iter().any(|file|file.families.contains(&id)&&file.families.contains(face)))
        .map(|(_,name)|name.as_ref()).collect::<Vec<_>>().join(", ")
}

pub fn remove(id:u32)->Result<(),String>{
    collection().write().unwrap_or_else(|e|e.into_inner()).remove(&dir(),id)
}

fn initial_catalog()->Catalog {
    super::standard().iter().map(|(id,name)|(*id,FontName::Static(*name)))
        .collect::<Vec<_>>().into()
}
fn collection() -> &'static RwLock<Collection> {
    COLLECTION.get_or_init(|| {
        let mut c = Collection { fonts: initial_catalog(), bytes: 0, ids: Vec::new() };
        if let Ok(files) = std::fs::read_dir(dir()) {
            let mut paths: Vec<_> = files
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|s| s == "sfnt"))
                .take(128)
                .collect();
            paths.sort();
            for path in paths {
                if let Ok(bytes) = read(&path) {
                    if path.file_stem().and_then(|s| s.to_str()) == Some(&format!("{:016x}", hash(&bytes))) {
                        let _ = c.add(&bytes, None);
                    }
                }
            }
        }
        RwLock::new(c)
    })
}
pub fn catalog() -> Catalog {
    collection().read().unwrap_or_else(|e|e.into_inner()).fonts.clone()
}
pub fn import(path: &Path) -> Result<u32, String> {
    let bytes = unpack(read(path)?).ok_or("Windows не удалось распаковать WOFF / WOFF2.")?;
    collection().write().unwrap_or_else(|e|e.into_inner()).add(&bytes, Some(&dir()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Uses a local test fixture for each supported font container"]
    fn verify_font_containers() {
        let mut collection = Collection { fonts: initial_catalog(), bytes: 0, ids: vec![] };
        for var in ["TTF", "OTF", "TTC", "OTC", "WOFF", "WOFF2"] {
            let path = PathBuf::from(std::env::var(format!("WB_TEST_{var}")).unwrap());
            let bytes = unpack(read(&path).unwrap()).expect(var);
            assert!(!names(&bytes).is_empty(), "{var}");
            collection.add(&bytes, None).expect(var);
            println!("{var} loaded");
        }
    }
    #[test]
    fn import_is_private_stable_and_repeatable() {
        let folder = std::env::temp_dir().join(format!("wb-font-{}", std::process::id()));
        let mut c = Collection { fonts: initial_catalog(), bytes: 0, ids: vec![] };
        let data = super::super::BUNDLED[1].files[0];
        let id = c.add(data, Some(&folder)).unwrap();
        assert_eq!(id, c.add(data, Some(&folder)).unwrap());
        assert_eq!(c.ids.len(), 1);
        assert!(c.add(b"not a font", None).is_err());
        assert!(unpack(b"wOF2".to_vec()).is_none());
        let file = folder.join(format!("{:016x}.sfnt", hash(data)));
        assert_eq!(read(&file).unwrap(), data);
        assert!(c.remove(&folder,22).is_err());
        assert_eq!(read(&file).unwrap(),data);
        let snapshot=c.fonts.clone();
        let FontName::Imported(name)=&snapshot.iter().find(|entry|entry.0==id).unwrap().1 else{panic!("private family must own its name")};
        let name_ref=Arc::downgrade(name);
        let expected=name.to_string();
        c.remove(&folder,id).unwrap();
        assert_eq!(name.as_ref(),expected.as_str(),"an old catalog snapshot is still valid");
        assert!(name_ref.upgrade().is_some());
        drop(snapshot);
        assert!(name_ref.upgrade().is_none(),"retired family name must not remain allocated");
        assert!(!file.exists() && c.bytes==0 && c.ids.is_empty());
        assert!(c.fonts.iter().all(|(f,_)|*f!=id));
        assert_eq!(c.add(data,Some(&folder)).unwrap(),id);
        c.remove(&folder,id).unwrap();
        let _ = std::fs::remove_dir(folder);
    }

    #[test]
    #[ignore="Long native GDI and on-disk retention test (isolated QA profile only)"]
    fn repeated_private_name_retention_is_bounded() {
        use windows::Win32::Graphics::Gdi::{DT_SINGLELINE,DT_LEFT,DT_VCENTER};
        let folder=std::env::temp_dir().join(format!("wb-font-retention-{}",std::process::id()));
        assert!(!folder.exists(),"test requires a disposable empty directory");
        let mut c=Collection{fonts:initial_catalog(),bytes:0,ids:vec![]};
        let original=c.fonts.clone();
        let samples=[("Latin 123","Different Latin"),("Пример","Другой"),("中文","汉字")];
        let flags=DT_SINGLELINE|DT_LEFT|DT_VCENTER;
        // A fallback-capable host should preserve distinct glyphs in each script.
        // On systems without the requisite CJK fonts, record the missing premise.
        let reference=crate::make_font(24,500,crate::text_face());
        let distinct=samples.map(|(x,y)|crate::cover(reference,x,260,32,flags)!=crate::cover(reference,y,260,32,flags));
        crate::del_font(reference);
        let fixtures=[super::super::BUNDLED[1].files[0],super::super::BUNDLED[2].files[0],super::super::BUNDLED[3].files[0]];
        let mut expected_ids=[None;3];
        let mut gdi_samples=Vec::new();
        for tick in 0..1000 {
            let at=tick%fixtures.len();let bytes=fixtures[at];
            let id=c.add(bytes,Some(&folder)).expect("native private install");
            if let Some(old)=expected_ids[at]{assert_eq!(id,old)}else{expected_ids[at]=Some(id)}
            assert_eq!(c.add(bytes,Some(&folder)).unwrap(),id,"duplicate import");
            assert_eq!(c.ids.len(),1);
            let snapshot=c.fonts.clone();
            let retired:Vec<_>=snapshot.iter().filter(|(k,_)|*k>=0x40000000).map(|(k,n)|{
                let FontName::Imported(name)=n else{panic!("private name ownership")};
                (*k,Arc::downgrade(name),name.to_string())
            }).collect();
            assert!(!retired.is_empty());
            if tick<3 || tick>=997 {
                let name=&snapshot.iter().find(|entry|entry.0==id).unwrap().1;
                assert!(crate::face_exists(name.as_ref()));
                let f=crate::make_font(24,500,name.as_ref());
                for ((x,y),supported) in samples.into_iter().zip(distinct){
                    let a=crate::cover(f,x,260,32,flags);let b=crate::cover(f,y,260,32,flags);
                    assert!(a.iter().any(|v|*v!=0),"empty raster for {x}");
                    if supported {assert_ne!(a,b,"distinct supported glyphs became identical: {x}/{y}");}
                    else {eprintln!("Fallback premise not met on this host: {x}/{y}");}
                }
                crate::del_font(f);
            }
            c.remove(&folder,id).expect("native private removal");
            assert_eq!(c.fonts.as_ref(),original.as_ref(),"built-in picker order changed");
            assert!(c.ids.is_empty() && c.bytes==0);
            assert!(!folder.join(format!("{:016x}.sfnt",hash(bytes))).exists());
            for (id,weak,name) in &retired{
                assert!(weak.upgrade().is_some(),"old snapshot still owns name {name}");
                assert_eq!(snapshot.iter().find(|entry|entry.0==*id).unwrap().1.as_ref(),name.as_str());
            }
            drop(snapshot);
            for (_,weak,name) in retired{
                assert!(weak.upgrade().is_none(),"retained name on iteration {tick}: {name}");
            }
            if tick%100==99 {
                use windows::Win32::System::Threading::{GetCurrentProcess,GetGuiResources,GR_GDIOBJECTS};
                let resources=unsafe{GetGuiResources(GetCurrentProcess(),GR_GDIOBJECTS)};
                gdi_samples.push(resources);
                eprintln!("FONT_GDI cycle={} objects={resources}",tick+1);
            }
        }
        assert_eq!(gdi_samples.len(),10);
        // Sampled GDI objects are a separate signal, not proof of a release
        // for every private-font registration. A zero count may be valid.
        assert!(gdi_samples[9]<=gdi_samples[0].saturating_add(16),"GDI object growth after warmup: {gdi_samples:?}");
        assert!(std::fs::read_dir(&folder).unwrap().next().is_none());
        std::fs::remove_dir(&folder).unwrap(); // specific, empty QA directory
    }
}
