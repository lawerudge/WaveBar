//! Per-user opt-in startup for the portable executable. Preserve the stable value name so that
//! existing Task Manager decisions and the standalone uninstaller continue to refer to one entry.
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND};
use windows::Win32::Globalization::{CompareStringOrdinal,CSTR_EQUAL};
use windows::Win32::System::Registry::{
    HKEY, REG_SZ, RRF_NOEXPAND, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};

#[cfg(not(test))]
fn hive()->HKEY { windows::Win32::System::Registry::HKEY_CURRENT_USER }
#[cfg(test)]
thread_local! { static TEST_HIVE:std::cell::Cell<HKEY>=std::cell::Cell::new(HKEY::default()); }
#[cfg(test)]
fn hive()->HKEY { TEST_HIVE.with(|h|h.get()) } // Never read or write the actual Run key in tests.

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVAL: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const NAME: &str = "NowPlayingTaskbar";
const LIMIT: usize = 260; // Documented Windows Run command-line limit, including quotes.

pub(crate) const REPLACE: &str = "В автозагрузке уже есть другая копия WaveBar. Запускать эту копию вместо неё?";
pub(crate) const WINDOWS_STATE: &str = "Проверьте WaveBar (NowPlayingTaskbar) в разделе «Автозагрузка приложений» диспетчера задач Windows.";
pub(crate) const BLOCKED_LABEL: &str = "Запускать с Windows (отключено в Windows)";
pub(crate) const CHECK_LABEL: &str = "Запускать с Windows (проверьте в диспетчере задач)";

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(crate) enum Approval { Normal, Disabled, Unknown }
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(crate) enum Error { Save, Occupied, LongPath }
impl Error {
    pub(crate) fn message(self)->&'static str { match self {
        Self::Save => "Windows не сохранила настройку автозапуска.",
        Self::Occupied => "Запись автозагрузки занята другой командой. WaveBar её не изменил.",
        Self::LongPath => "Путь слишком длинный для автозагрузки Windows. Переместите WaveBar в папку с более коротким путём.",
    } }
}

fn command_for(path:&Path)->Result<String,Error> {
    let path=path.to_str().ok_or(Error::Save)?;
    let normal=if let Some(rest)=path.strip_prefix(r"\\?\UNC\") { format!(r"\\{rest}") }
        else { path.strip_prefix(r"\\?\").unwrap_or(path).to_owned() };
    if normal.contains(['"','\0']) || normal.starts_with(r"\\.\") || !Path::new(&normal).is_absolute() { return Err(Error::Save); }
    let value=format!("\"{normal}\"");
    if value.encode_utf16().count()>LIMIT { return Err(Error::LongPath); }
    Ok(value)
}
fn current()->Result<String,Error> { command_for(&std::env::current_exe().map_err(|_|Error::Save)?) }
fn same(a:&str,b:&str)->bool {
    unsafe { CompareStringOrdinal(&a.encode_utf16().collect::<Vec<_>>(),&b.encode_utf16().collect::<Vec<_>>(),true)==CSTR_EQUAL }
}
fn wavebar_command(value:&str)->bool {
    // Migrate only a standalone absolute WaveBar executable. Never rewrite a command with
    // arguments, scripts, launchers or an unrelated executable under our legacy value name.
    let quoted=value.strip_prefix('"').and_then(|v|v.strip_suffix('"'));
    let path=quoted.unwrap_or(value);
    if path.contains('"') || (quoted.is_none() && path.chars().any(char::is_whitespace)) { return false; }
    let path=Path::new(path);
    if !path.is_absolute(){return false;}
    let Some(name)=path.file_name().and_then(|s|s.to_str()) else {return false;};
    let lc=name.to_ascii_lowercase();
    let Some(base)=lc.strip_suffix(".exe") else {return false;};
    if base=="wavebar"{return true;}
    let Some(version)=base.strip_prefix("wavebar-") else {return false;};
    let (version,suffix)=version.split_once('-').unwrap_or((version,""));
    let suffix_ok=suffix.is_empty() || suffix=="beta" || suffix.strip_prefix("rc").is_some_and(|s|s.bytes().all(|b|b.is_ascii_digit()));
    suffix_ok && version.split('.').all(|s|!s.is_empty() && s.bytes().all(|b|b.is_ascii_digit()))
}
fn read()->Result<Option<String>,Error> {
    let mut buf=[0u16;LIMIT+1];let mut bytes=(buf.len()*2) as u32;
    let r=unsafe{ RegGetValueW(hive(),&HSTRING::from(RUN),&HSTRING::from(NAME),RRF_RT_REG_SZ|RRF_NOEXPAND,None,Some(buf.as_mut_ptr().cast()),Some(&mut bytes)) };
    if r==ERROR_FILE_NOT_FOUND || r==ERROR_PATH_NOT_FOUND{return Ok(None);}
    if r==ERROR_MORE_DATA {return Err(Error::Occupied);}
    if !r.is_ok(){return Err(Error::Save);}
    let n=bytes as usize/2;
    if bytes%2!=0 || n==0 || n>buf.len() || buf[n-1]!=0 || buf[..n-1].contains(&0){return Err(Error::Occupied);}
    String::from_utf16(&buf[..n-1]).map(Some).map_err(|_|Error::Occupied)
}
// StartupApproved is an Explorer implementation detail, never a setting for us to write.
// Recognise the common Win10/11 records; for a different format defer to the Windows UI.
pub(crate) fn approval()->Approval {
    let mut buf=[0u8;12];let mut n=buf.len() as u32;
    let r=unsafe{ RegGetValueW(hive(),&HSTRING::from(APPROVAL),&HSTRING::from(NAME),RRF_RT_REG_BINARY,None,Some(buf.as_mut_ptr().cast()),Some(&mut n)) };
    if r==ERROR_FILE_NOT_FOUND || r==ERROR_PATH_NOT_FOUND{return Approval::Normal;}
    if !r.is_ok() || n!=12{return Approval::Unknown;}
    match u32::from_le_bytes(buf[..4].try_into().unwrap()) {2|6=>Approval::Normal,3|7=>Approval::Disabled,_=>Approval::Unknown}
}
// The checkbox controls our registration; a Windows-level veto is shown separately on its label.
pub(crate) fn registered()->bool {
    current().is_ok_and(|cmd|read().is_ok_and(|v|v.is_some_and(|registered|same(&registered,&cmd))))
}

/// Synchronous, called only after an explicit click. Re-read after the confirmation popup and
/// verify Windows has actually stored/removed our exact command before reporting success.
pub(crate) fn configure(on:bool, confirm:impl FnOnce(&str)->bool)->Result<Option<Approval>,Error> {
    let cmd=current()?;
    let old=read()?;
    let own=old.as_ref().is_some_and(|v|same(v,&cmd));
    if on {
        if let Some(other)=old.as_deref().filter(|_|!own) {
            if !wavebar_command(other){return Err(Error::Occupied);}
            if !confirm(other){return Ok(None);}
            if read()?!=old{return Err(Error::Occupied);}
        }
        if !own {
            let raw:Vec<u16>=cmd.encode_utf16().chain(Some(0)).collect();
            let r=unsafe{ RegSetKeyValueW(hive(),&HSTRING::from(RUN),&HSTRING::from(NAME),REG_SZ.0,Some(raw.as_ptr().cast()),(raw.len()*2) as u32) };
            if !r.is_ok(){return Err(Error::Save);}
        }
        if !read()?.is_some_and(|v|same(&v,&cmd)) {return Err(Error::Save);}
        Ok(Some(approval()))
    }else{
        if old.is_none(){return Ok(None);}
        if !own{return Err(Error::Occupied);}
        let r=unsafe{ RegDeleteKeyValueW(hive(),&HSTRING::from(RUN),&HSTRING::from(NAME)) };
        if !r.is_ok() && r!=ERROR_FILE_NOT_FOUND && r!=ERROR_PATH_NOT_FOUND{return Err(Error::Save);}
        if read()?.is_some(){return Err(Error::Save);}
        Ok(None)
    }
}

#[cfg(test)]
pub(crate) fn with_private_hive<T>(f:impl FnOnce()->T)->T {
    use windows::Win32::System::Registry::{RegLoadAppKeyW,RegCloseKey,KEY_READ,KEY_WRITE,REG_PROCESS_APPKEY};
    use std::{fs,path::PathBuf,time::{SystemTime,UNIX_EPOCH}};
    let dir=std::env::temp_dir().join(format!("WaveBar-startup-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    let file=dir.join("private.hiv");let mut key=HKEY::default();
    assert!(unsafe{RegLoadAppKeyW(&HSTRING::from(file.as_os_str()),&mut key,(KEY_READ|KEY_WRITE).0,REG_PROCESS_APPKEY,None)}.is_ok());
    struct Guard(HKEY,PathBuf);
    impl Drop for Guard{fn drop(&mut self){
        let key=TEST_HIVE.with(|h|h.replace(self.0));
        unsafe{let _=RegCloseKey(key);}
        for n in ["private.hiv","private.hiv.LOG1","private.hiv.LOG2"] {let _=fs::remove_file(self.1.join(n));}
        let _=fs::remove_dir(&self.1);
    }}
    let _guard=Guard(TEST_HIVE.with(|h|h.replace(key)),dir);
    f()
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn exact_paths_and_documented_command_limit(){
        assert_eq!(command_for(Path::new(r"\\?\E:\Всё\Личная папка\WaveBar-1.0.exe")).unwrap(),r#""E:\Всё\Личная папка\WaveBar-1.0.exe""#);
        assert_eq!(command_for(Path::new(r"\\?\UNC\server\folder\WaveBar.exe")).unwrap(),r#""\\server\folder\WaveBar.exe""#);
        assert_eq!(command_for(Path::new("rel.exe")),Err(Error::Save));
        let p=|n|format!("E:\\{}.exe","ж".repeat(n));
        assert_eq!(command_for(Path::new(&p(251))).unwrap().encode_utf16().count(),260);
        assert_eq!(command_for(Path::new(&p(252))),Err(Error::LongPath));
        assert!(!same(r#""E:\WaveBar.exe" --extra"#,r#""E:\WaveBar.exe""#));
        assert!(same(r#""E:\Всё\WaveBar.exe""#,r#""e:\всё\wavebar.exe""#));
        for other in [r#""D:\старое место\WaveBar-5.4-RC.exe""#,r#"D:\old\WaveBar.exe"#]{assert!(wavebar_command(other));}
        for other in [r#""D:\Other.exe" "E:\WaveBar.exe""#,r#""D:\WaveBar-1.0.exe" --other"#,r#"D:\App\not-WaveBar.exe"#,r#""WaveBar.exe""#,r#"D:\old\WaveBar.exe.bak"#,r#"D:\a b\WaveBar.exe"#]{assert!(!wavebar_command(other));}
    }
    #[test] fn private_registration_preserves_windows_and_other_copies(){
        use windows::Win32::System::Registry::REG_BINARY;
        with_private_hive(||{
            let seed=|cmd:&str|{
                let v:Vec<u16>=cmd.encode_utf16().chain(Some(0)).collect();
                assert!(unsafe{RegSetKeyValueW(hive(),&HSTRING::from(RUN),&HSTRING::from(NAME),REG_SZ.0,Some(v.as_ptr().cast()),(v.len()*2) as u32)}.is_ok());
            };
            assert_eq!(read(),Ok(None));
            assert_eq!(configure(true,|_|panic!("new registration needs no migration")),Ok(Some(Approval::Normal)));
            assert_eq!(read(),Ok(Some(current().unwrap())));assert!(registered());
            let disabled=[3u32,0x76543210,0x12345678];
            assert!(unsafe{RegSetKeyValueW(hive(),&HSTRING::from(APPROVAL),&HSTRING::from(NAME),REG_BINARY.0,Some(disabled.as_ptr().cast()),12)}.is_ok());
            assert_eq!(configure(false,|_|unreachable!()),Ok(None));assert_eq!(read(),Ok(None));
            assert_eq!(approval(),Approval::Disabled);
            assert_eq!(configure(true,|_|unreachable!()),Ok(Some(Approval::Disabled)));
            let mut observed=[0u32;3];let mut bytes=12;
            assert!(unsafe{RegGetValueW(hive(),&HSTRING::from(APPROVAL),&HSTRING::from(NAME),RRF_RT_REG_BINARY,None,Some(observed.as_mut_ptr().cast()),Some(&mut bytes))}.is_ok());
            assert_eq!(observed,disabled,"system disable value is wholly unchanged");
            let other=r#""E:\Другой диск\WaveBar-5.4-RC.exe""#;
            seed(other);assert_eq!(configure(false,|_|unreachable!()),Err(Error::Occupied));
            assert_eq!(configure(true,|s|{assert_eq!(s,other);false}),Ok(None));
            assert_eq!(read(),Ok(Some(other.into())));
            assert_eq!(configure(true,|_|true),Ok(Some(Approval::Disabled)));
            seed(r#""E:\Foreign.exe""#);
            assert_eq!(configure(true,|_|panic!("foreign command is never offered for replacement")),Err(Error::Occupied));
            assert_eq!(read(),Ok(Some(r#""E:\Foreign.exe""#.into())));
            seed(other);
            assert_eq!(configure(true,|_|{seed(r#""E:\Changed.exe""#);true}),Err(Error::Occupied));
            assert_eq!(read(),Ok(Some(r#""E:\Changed.exe""#.into())));
        });
    }
}
