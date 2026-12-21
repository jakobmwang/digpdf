//! Links digpdf to pdfium: pdfium-binaries' build chromium/7999, pinned so that every build draws and measures each
//! page alike. DIGPDF_PDFIUM_DIR names the folder of pdfium-binaries' package for the target (its lib/ and bin/, and
//! its VERSION); without it, the package for this machine where tools/dist.py puts it (target/pdfium/, `python3
//! rust/tools/dist.py pdfium`).
//!
//! The program finds pdfium beside itself, wherever it is put: on Linux by the run path $ORIGIN, on macOS by
//! @executable_path, on Windows by the system's own search, which looks first in the program's folder. A build from
//! target/pdfium finds it there as well. The pdfium version is known to the program (DIGPDF_PDFIUM_VERSION): the
//! reference shapes packed in src/references.bin are used with the version they were drawn with.
//!
//! In WebAssembly nothing is linked: pdfium is pdfium-binaries' package »wasm«, a module of its own whose functions
//! digpdf imports (web.rs), and only its version is taken from the package.
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=DIGPDF_PDFIUM_DIR");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let (dir, in_place) = match std::env::var("DIGPDF_PDFIUM_DIR") {
        Ok(d) => (PathBuf::from(d), false),
        Err(_) => {
            // the package tools/dist.py downloads for this machine: target/pdfium/chromium-N/NAME
            let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
            let system = match (os.as_str(), env.as_str()) {
                _ if arch == "wasm32" => "wasm",
                ("windows", _) => "win",
                ("macos", _) => "mac",
                (_, "musl") => "linux-musl",
                _ => "linux",
            };
            let name = if system == "wasm" { system.to_string() } else { format!("{system}-{}", if arch == "aarch64" { "arm64" } else { "x64" }) };
            let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/pdfium");
            let mut found: Vec<PathBuf> =
                std::fs::read_dir(&base).into_iter().flatten().flatten().map(|e| e.path().join(&name)).filter(|p| p.join("VERSION").exists()).collect();
            found.sort();
            let dir = found
                .pop()
                .unwrap_or_else(|| panic!("no pdfium package {name} under {}: run `python3 rust/tools/dist.py pdfium`, or set DIGPDF_PDFIUM_DIR", base.display()));
            (dir, true)
        }
    };
    let dir = dir.canonicalize().expect("the folder of pdfium");
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        println!("cargo:rustc-env=DIGPDF_PDFIUM_VERSION={}", version(&dir));
        // pdfium's memory is digpdf's (web.rs): digpdf's data at 4 MiB, above pdfium's own data, its stack after its
        // data, and where they end (__heap_base) told, for web/digpdf.mjs to reserve that much of pdfium's heap
        for arg in ["--import-memory", "--global-base=4194304", "-zstack-size=8388608", "--no-stack-first", "--export=__heap_base"] {
            println!("cargo:rustc-link-arg={arg}");
        }
        return;
    }
    let file = match os.as_str() {
        "windows" => "pdfium.dll",
        "macos" => "libpdfium.dylib",
        _ => "libpdfium.so",
    };
    let library = [dir.join("lib").join(file), dir.join("bin").join(file), dir.join(file)]
        .into_iter()
        .find(|p| p.exists())
        .unwrap_or_else(|| panic!("no {file} in {}", dir.display()));
    println!("cargo:rerun-if-changed={}", library.display());
    let folder = library.parent().unwrap().to_path_buf();
    match os.as_str() {
        "macos" => {
            // pdfium-binaries' libpdfium.dylib names itself ./libpdfium.dylib, which the loader looks for in the folder
            // the program is started from: it is linked against a copy that names itself @rpath/libpdfium.dylib, and
            // the program looks beside itself. The library shipped is the one as it is.
            let copy = out.join("link");
            std::fs::create_dir_all(&copy).expect("a folder to link from");
            let named = renamed_dylib(&std::fs::read(&library).expect("libpdfium.dylib"), "@rpath/libpdfium.dylib");
            std::fs::write(copy.join(file), named).expect("the copy linked against");
            println!("cargo:rustc-link-search=native={}", copy.display());
            println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path");
        }
        "windows" => {
            if env == "msvc" {
                // the import library pdfium-binaries ships as pdfium.dll.lib, under the name the linker asks for
                let lib = dir.join("lib").join("pdfium.dll.lib");
                std::fs::copy(&lib, out.join("pdfium.lib")).expect("pdfium.dll.lib");
                println!("cargo:rustc-link-search=native={}", out.display());
            } else {
                // the GNU linker links against the DLL itself
                println!("cargo:rustc-link-search=native={}", folder.display());
            }
        }
        _ => {
            println!("cargo:rustc-link-search=native={}", folder.display());
            println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
            if in_place {
                println!("cargo:rustc-link-arg=-Wl,-rpath,{}", folder.display());
            }
        }
    }
    println!("cargo:rustc-env=DIGPDF_PDFIUM_VERSION={}", version(&dir));
}

/// The pdfium build's number (chromium/7999 is 7999): from pdfium-binaries' VERSION (BUILD=7999), or pypdfium2's
/// version.json ("build": 7999).
fn version(dir: &Path) -> u64 {
    for f in [dir.join("VERSION"), dir.join("version.json")] {
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        // only the file that is there: cargo takes a watched file that is missing as changed, at every build
        println!("cargo:rerun-if-changed={}", f.display());
        for line in text.lines() {
            let line = line.trim().trim_end_matches(',');
            let value = line.strip_prefix("BUILD=").or_else(|| line.strip_prefix("\"build\":"));
            if let Some(v) = value {
                return v.trim().parse().expect("the pdfium build's number");
            }
        }
    }
    panic!("no pdfium version in {}", dir.display())
}

/// A Mach-O dynamic library whose own name (LC_ID_DYLIB) is name, where the load command has room for it.
fn renamed_dylib(data: &[u8], name: &str) -> Vec<u8> {
    let u32_at = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    let mut out = data.to_vec();
    assert_eq!(u32_at(data, 0), 0xfeedfacf, "a 64-bit Mach-O library");
    let ncmds = u32_at(data, 16) as usize;
    let mut at = 32;
    for _ in 0..ncmds {
        let (cmd, size) = (u32_at(data, at), u32_at(data, at + 4) as usize);
        if cmd == 0xd {
            let start = at + u32_at(data, at + 8) as usize;
            let room = at + size - start;
            assert!(name.len() < room, "room for the library's name");
            out[start..at + size].fill(0);
            out[start..start + name.len()].copy_from_slice(name.as_bytes());
            return out;
        }
        at += size;
    }
    panic!("the library names itself nowhere")
}
