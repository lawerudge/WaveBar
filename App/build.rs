// Embeds res/app.manifest. It declares Windows 10/11 compatibility, which Windows requires for
// layered child windows (the taskbar strip is one); without it the strip never shows up.
// Compile our GPL-distributed, fixed-data preparer from source. Customers
// never need a C# compiler; the built WaveBar executable embeds these bytes.
fn compile_preparer() {
    use std::{env,fs,path::PathBuf,process::Command};
    const SOURCE:&str="src/lyrics/translate/provision/prepare.cs";
    println!("cargo:rerun-if-changed=maintenance/OwnedFiles.cs");
    println!("cargo:rerun-if-changed=maintenance/LanguageMaintenance.cs");
    println!("cargo:rerun-if-changed=maintenance/runtime-content.tsv");
    const WORKER:&str="src/lyrics/translate/portable_worker.py";
    const CATALOG:&str="src/lyrics/translate/provision/model_catalog.tsv";
    const QCAT:&str="src/lyrics/translate/provision/quality_catalog.tsv";
    const QWORK:&str="src/lyrics/translate/portable_quality.py";
    println!("cargo:rerun-if-changed={QCAT}");println!("cargo:rerun-if-changed={QWORK}");
    println!("cargo:rerun-if-changed={CATALOG}");
    println!("cargo:rerun-if-changed={SOURCE}");
    println!("cargo:rerun-if-changed={WORKER}");
    println!("cargo:rerun-if-env-changed=WAVEBAR_BUILD_CSC");
    if env::var("CARGO_CFG_TARGET_OS").as_deref()!=Ok("windows"){return;}
    let csc=env::var_os("WAVEBAR_BUILD_CSC").map(PathBuf::from).or_else(|| {
        let windows=PathBuf::from(env::var_os("WINDIR")?);
        ["Framework64","Framework"].iter().map(|d|windows.join("Microsoft.NET").join(d).join("v4.0.30319").join("csc.exe"))
            .find(|p|p.is_file())
    }).expect("Building WaveBar needs Windows' .NET Framework C# compiler (or set WAVEBAR_BUILD_CSC for a compatible cross compiler).");
    let out=PathBuf::from(env::var_os("OUT_DIR").expect("Cargo OUT_DIR")).join("wavebar-prepare.exe");
    let source=fs::canonicalize(SOURCE).expect("preparer source");
    let worker=fs::canonicalize(WORKER).expect("preparer worker resource");
    let catalog=fs::canonicalize(CATALOG).expect("preparer model catalog resource");
    let qcat=fs::canonicalize(QCAT).expect("quality catalog");let qwork=fs::canonicalize(QWORK).expect("quality code");
    // Classic .NET Framework tools predate extended-length verbatim paths.
    let conventional=|p:&std::path::Path|p.to_string_lossy().trim_start_matches(r"\\?\").to_owned();
    let status=Command::new(csc).args(["/nologo","/noconfig","/optimize+","/platform:x64","/target:exe",
        "/r:System.dll","/r:System.Core.dll","/r:System.IO.Compression.dll","/r:System.IO.Compression.FileSystem.dll"])
        .arg(format!("/resource:{},worker.py",conventional(&worker)))
        .arg(format!("/resource:{},quality_catalog.tsv",conventional(&qcat)))
        .arg(format!("/resource:{},quality.py",conventional(&qwork)))
        .arg(format!("/resource:{},model_catalog.tsv",conventional(&catalog))).arg(format!("/out:{}",conventional(&out)))
        .arg(format!("/resource:{},runtime-content.tsv",conventional(&fs::canonicalize("maintenance/runtime-content.tsv").unwrap())))
        .arg(conventional(&fs::canonicalize("maintenance/OwnedFiles.cs").unwrap()))
        .arg(conventional(&fs::canonicalize("maintenance/LanguageMaintenance.cs").unwrap()))
        .arg(conventional(&source)).status().expect("launch .NET Framework compiler");
    assert!(status.success() && out.is_file(),"Offline preparer compilation failed");
}
fn main() {
    compile_preparer();
    // All user-facing version fields must use the same two-part release.
    let version = concat!(env!("CARGO_PKG_VERSION_MAJOR"), ".", env!("CARGO_PKG_VERSION_MINOR"));
    let resource = std::fs::read_to_string("res/app.rc").expect("version resource");
    for key in ["FileVersion", "ProductVersion"] {
        assert!(resource.contains(&format!("\"{key}\", \"{version}\\0\"")), "Update {key} in res/app.rc");
    }
    assert!(resource.contains(&format!("WaveBar-{version}.exe")));
    for key in ["FileDescription", "ProductName"] {
        assert!(resource.contains(&format!("\"{key}\", \"WaveBar {version}\\0\"")), "Update {key} display label in res/app.rc");
    }

    let fixed = format!("{},{},0,0", env!("CARGO_PKG_VERSION_MAJOR"), env!("CARGO_PKG_VERSION_MINOR"));
    for key in ["FILEVERSION", "PRODUCTVERSION"] {
        assert!(resource.lines().any(|line| line.trim() == format!("{key} {fixed}")), "Update {key} in res/app.rc");
    }
    assert!(std::fs::read_to_string("res/app.manifest").unwrap()
        .contains(&format!(r#"name="WaveBar" version="{version}.0.0""#)), "Update the executable manifest");
    // Chromium displays version_name while retaining its monotonic internal
    // version. Firefox ignores version_name, so its temporary add-on uses the
    // actual displayed version, independent of the desktop release number.
    for (path, extension_version) in [("res/browser/manifest.json","5.5"),("res/browser/firefox.json","1.0")] {
        println!("cargo:rerun-if-changed={path}");
        assert!(std::fs::read_to_string(path).unwrap().contains(&format!(r#""version": "{extension_version}""#)),
            "Update extension version in {path}");
    }
    assert!(std::fs::read_to_string("src/lyrics/translate/provision/prepare.cs").unwrap()
        .contains(&format!("WaveBar/{version} offline-pack-v2")), "Update the offline preparer user agent");

    println!("cargo:rerun-if-changed=res/app.manifest");
    println!("cargo:rerun-if-changed=res/app.rc");
    println!("cargo:rerun-if-changed=res/app.ico");
    println!("cargo:rerun-if-env-changed=NP_RES");
    if let Ok(res) = std::env::var("NP_RES") {
        // Cross build: a ready-made .res file.
        println!("cargo:rustc-link-arg-bins={res}");
    } else if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("res/app.rc", embed_resource::NONE).manifest_required().unwrap();
    }
}
