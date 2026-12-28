use std::{env, fs, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=assets/RedGit.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let ico = fs::canonicalize("assets/RedGit.ico").unwrap();
    let mut kits: Vec<_> = fs::read_dir(
        PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap_or_default())
            .join("Windows Kits/10/bin"),
    )
    .into_iter()
    .flatten()
    .flatten()
    .map(|v| v.path().join("x64/rc.exe"))
    .filter(|p| p.is_file())
    .collect();
    kits.sort();
    let rc = kits.pop().unwrap_or_else(|| "rc.exe".into());
    let script = out.join("RedGit.rc");
    let res = out.join("RedGit.res");
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    fs::write(
        &script,
        format!(
            r#"1 ICON "{}"
1 VERSIONINFO
FILEVERSION {},0
PRODUCTVERSION {},0
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "RedGit"
      VALUE "FileVersion", "{version}"
      VALUE "ProductName", "RedGit"
      VALUE "ProductVersion", "{version}"
      VALUE "OriginalFilename", "RedGit.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
            ico.to_string_lossy()
                .trim_start_matches(r"\\?\")
                .replace('\\', "/"),
            version.replace('.', ","),
            version.replace('.', ",")
        ),
    )
    .unwrap();
    let gnu = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
    let compiled = if gnu {
        Command::new("windres")
            .args(["-O", "coff", "-i"])
            .arg(&script)
            .arg("-o")
            .arg(&res)
            .status()
    } else {
        Command::new(rc)
            .args(["/nologo", "/c", "65001", "/fo"])
            .arg(&res)
            .arg(&script)
            .status()
    };
    if compiled.is_ok_and(|s| s.success()) {
        println!("cargo:rustc-link-arg-bin=RedGit={}", res.display());
    } else {
        println!("cargo:warning=No Windows resource compiler, building without Explorer icon.")
    }
}
