use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn parse_version_quad(pkg_version: &str) -> (u16, u16, u16, u16) {
    let core = pkg_version.split(['-', '+']).next().unwrap_or("0.1.0");
    let mut parts = core.split('.').filter_map(|p| p.parse::<u16>().ok());
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

fn parse_sdk_dir_version(name: &str) -> Option<(u32, u32, u32, u32)> {
    let mut parts = name.split('.').filter_map(|p| p.parse::<u32>().ok());
    Some((
        parts.next()?,
        parts.next()?,
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    ))
}

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(path_var) = env::var("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    if let (Ok(sdk_dir), Ok(sdk_ver)) = (env::var("WindowsSdkDir"), env::var("WindowsSDKVersion")) {
        let candidate = PathBuf::from(&sdk_dir)
            .join("bin")
            .join(sdk_ver.trim_end_matches('\\'))
            .join("x64")
            .join("rc.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let Ok(entries) = fs::read_dir(kits_bin) else {
        return None;
    };

    let mut candidates: Vec<((u32, u32, u32, u32), PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let ver = parse_sdk_dir_version(&name)?;
            let rc = e.path().join("x64").join("rc.exe");
            rc.is_file().then_some((ver, rc))
        })
        .collect();

    candidates.sort_by_key(|(ver, _)| *ver);
    candidates.pop().map(|(_, path)| path)
}

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let manifest = root.join("veil.exe.manifest");
    let icon = root.join("assets").join("veil.ico");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed={}", manifest.display());
    println!("cargo:rerun-if-changed={}", icon.display());

    // Preserve static Win32 manifest embedding (must not duplicate RT_MANIFEST in .rc)
    println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR missing"));
    let rc_path = out_dir.join("veil.rc");
    let res_path = out_dir.join("veil.res");

    let pkg_version = env!("CARGO_PKG_VERSION");
    let (maj, min, pat, rev) = parse_version_quad(pkg_version);
    let file_ver_str = format!("{maj}.{min}.{pat}.{rev}");
    let icon_escaped = icon.to_string_lossy().replace('\\', "\\\\");

    // Numeric Win32 VERSIONINFO constants avoid <winver.h> INCLUDE lookup failures outside vcvars.
    let rc_content = format!(
        r#"1 ICON "{icon_escaped}"

1 VERSIONINFO
FILEVERSION {maj},{min},{pat},{rev}
PRODUCTVERSION {maj},{min},{pat},{rev}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "Miguel Padrino"
            VALUE "FileDescription", "Veil - Native Windows Live Wallpaper Engine"
            VALUE "FileVersion", "{file_ver_str}"
            VALUE "InternalName", "veil"
            VALUE "LegalCopyright", "Copyright (c) Miguel Padrino. MIT License."
            VALUE "OriginalFilename", "veil.exe"
            VALUE "ProductName", "Veil"
            VALUE "ProductVersion", "{pkg_version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    );

    fs::write(&rc_path, rc_content).expect("failed to write generated veil.rc");

    let rc_exe = find_rc_exe().expect("rc.exe not found in PATH or Windows Kits 10 bin");
    let output = Command::new(&rc_exe)
        .args(["/nologo", "/fo"])
        .arg(&res_path)
        .arg(&rc_path)
        .output()
        .expect("failed to execute rc.exe");

    if !output.status.success() {
        panic!(
            "rc.exe ({}) failed:\nstdout: {}\nstderr: {}",
            rc_exe.display(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    println!("cargo:rustc-link-arg={}", res_path.display());
}
