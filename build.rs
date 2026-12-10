//! Compila LibRaw (submódulo en vendor/LibRaw) + un pequeño shim C++ como
//! biblioteca ESTÁTICA y la enlaza dentro del binario.
//!
//! Resultado: el ejecutable solo depende de bibliotecas del sistema
//! (/usr/lib/libSystem, /usr/lib/libc++ y frameworks de /System).
//!
//! Es el equivalente a la variante reentrante `libraw_r` (sin LIBRAW_NOTHREADS,
//! con -pthread): cada carga usa su propia instancia de LibRaw en un hilo.
use std::fs;
use std::path::{Path, PathBuf};

fn collect_cpp(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("no se pudo leer {}: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            collect_cpp(&p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("cpp") {
            let name = p.file_name().unwrap().to_string_lossy();
            // Los *_ph.cpp son "placeholders" para paquetes de pago de LibRaw
            // (no forman parte de la lista oficial de Makefile.am).
            if name.ends_with("_ph.cpp") {
                continue;
            }
            out.push(p);
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=csrc/raw_shim.cpp");
    println!("cargo:rerun-if-changed=vendor/LibRaw/src");
    println!("cargo:rerun-if-changed=vendor/LibRaw/libraw");

    let libraw = PathBuf::from("vendor/LibRaw");
    if !libraw.join("libraw/libraw.h").exists() {
        panic!(
            "\n\nFalta vendor/LibRaw. Ejecuta:\n  \
             git submodule add https://github.com/LibRaw/LibRaw.git vendor/LibRaw\n  \
             git -C vendor/LibRaw checkout 0.22.3\n\
             (el workflow de GitHub Actions lo clona solo si no existe)\n"
        );
    }

    let mut sources = Vec::new();
    collect_cpp(&libraw.join("src"), &mut sources);
    assert!(
        sources.len() > 50,
        "vendor/LibRaw/src parece incompleto ({} .cpp)",
        sources.len()
    );

    let mut build = cc::Build::new();
    build
        .cpp(true)
        .include(&libraw)
        .files(&sources)
        .file("csrc/raw_shim.cpp")
        // Biblioteca estática: sin __declspec(dllexport) ni símbolos de DLL.
        .define("LIBRAW_NODLL", None)
        .define("_FILE_OFFSET_BITS", "64")
        // Sin OpenMP (clang de Apple no lo trae): evita depender de libomp.dylib.
        .flag_if_supported("-std=c++14")
        .flag_if_supported("-pthread")
        .opt_level(2)
        .warnings(false)
        .extra_warnings(false);

    // cc respeta MACOSX_DEPLOYMENT_TARGET (12.0 en CI) para -mmacosx-version-min.
    build.compile("raw_shim");

    // En macOS, cc enlaza automáticamente libc++ del sistema (/usr/lib/libc++.1.dylib).
}
