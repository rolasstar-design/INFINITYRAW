//! Envoltorio seguro sobre el shim C++ de LibRaw (csrc/raw_shim.cpp).

use std::ffi::{c_char, c_float, c_int, c_void, CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

#[repr(C)]
struct RvImage {
    data: *mut u16,
    width: c_int,
    height: c_int,
    full_width: c_int,
    full_height: c_int,
    half_size: c_int,
    iso: c_float,
    shutter: c_float,
    aperture: c_float,
    focal_len: c_float,
    camera: [c_char; 128],
    handle: *mut c_void,
}

extern "C" {
    fn rv_libraw_version() -> *const c_char;
    fn rv_decode(
        path: *const c_char,
        target_max: c_int,
        out: *mut RvImage,
        err: *mut c_char,
        err_len: c_int,
    ) -> c_int;
    fn rv_free(img: *mut RvImage);
}

/// Resultado de decodificar un RAW para el proxy (RGB16 lineal, orientado).
pub struct RawDecoded {
    pub rgb16: Vec<u16>,
    pub width: u32,
    pub height: u32,
    pub full_width: u32,
    pub full_height: u32,
    pub half_size: bool,
    pub camera: String,
    pub iso: f32,
    pub shutter: f32,
    pub aperture: f32,
    pub focal_len: f32,
}

pub fn libraw_version() -> String {
    unsafe { CStr::from_ptr(rv_libraw_version()) }
        .to_string_lossy()
        .into_owned()
}

/// Decodifica `path`. Si el sensor es grande usa media resolución, de modo que
/// el resultado sigue teniendo al menos `target_max` px en su lado mayor.
pub fn decode_for_proxy(path: &Path, target_max: u32) -> Result<RawDecoded, String> {
    let cpath = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| "la ruta contiene un byte nulo".to_string())?;
    let mut img: RvImage = unsafe { std::mem::zeroed() };
    let mut err = [0 as c_char; 256];

    let rc = unsafe {
        rv_decode(
            cpath.as_ptr(),
            target_max as c_int,
            &mut img,
            err.as_mut_ptr(),
            err.len() as c_int,
        )
    };
    if rc != 0 {
        let msg = unsafe { CStr::from_ptr(err.as_ptr()) }
            .to_string_lossy()
            .into_owned();
        return Err(format!("LibRaw: {msg}"));
    }

    let (w, h) = (img.width as usize, img.height as usize);
    // Copia única al heap de Rust; el buffer de LibRaw se libera enseguida.
    let rgb16 = unsafe { std::slice::from_raw_parts(img.data, w * h * 3) }.to_vec();
    let camera = unsafe { CStr::from_ptr(img.camera.as_ptr()) }
        .to_string_lossy()
        .trim()
        .to_string();
    let out = RawDecoded {
        rgb16,
        width: w as u32,
        height: h as u32,
        full_width: img.full_width.max(0) as u32,
        full_height: img.full_height.max(0) as u32,
        half_size: img.half_size != 0,
        camera,
        iso: img.iso,
        shutter: img.shutter,
        aperture: img.aperture,
        focal_len: img.focal_len,
    };
    unsafe { rv_free(&mut img) };
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_looks_sane() {
        let v = libraw_version();
        assert!(v.starts_with("0."), "versión inesperada: {v}");
    }

    #[test]
    fn missing_file_is_an_error_not_a_crash() {
        let r = decode_for_proxy(Path::new("/no/existe/foto.CR3"), 2048);
        assert!(r.is_err());
    }

    #[test]
    fn garbage_file_is_rejected() {
        let p = std::env::temp_dir().join("revelador_basura.arw");
        std::fs::write(&p, vec![0u8; 4096]).unwrap();
        assert!(decode_for_proxy(&p, 2048).is_err());
        let _ = std::fs::remove_file(p);
    }

    /// Prueba manual con un RAW real:
    ///   REVELADOR_TEST_RAW=/ruta/foto.CR3 cargo test --release -- --ignored --nocapture
    #[test]
    #[ignore]
    fn decode_real_file_from_env() {
        let Ok(p) = std::env::var("REVELADOR_TEST_RAW") else {
            eprintln!("define REVELADOR_TEST_RAW para ejecutar esta prueba");
            return;
        };
        let t0 = std::time::Instant::now();
        let d = decode_for_proxy(Path::new(&p), 2048).expect("decodificación");
        eprintln!(
            "{} | RAW {}x{} -> {}x{} half={} | {} ms | ISO {} {}s f/{} {}mm",
            d.camera, d.full_width, d.full_height, d.width, d.height, d.half_size,
            t0.elapsed().as_millis(), d.iso, d.shutter, d.aperture, d.focal_len
        );
        assert!(d.width.max(d.height) >= 2048 || !d.half_size);
        assert_eq!(d.rgb16.len(), (d.width * d.height * 3) as usize);
        let mx = d.rgb16.iter().copied().max().unwrap();
        let mean = d.rgb16.iter().map(|&v| v as u64).sum::<u64>() / d.rgb16.len() as u64;
        eprintln!("valor máx {mx}, media {mean}");
        #[cfg(target_os = "linux")]
        if let Ok(s) = std::fs::read_to_string("/proc/self/status") {
            for l in s.lines().filter(|l| l.starts_with("VmHWM")) {
                eprintln!("pico de RAM del proceso: {l}");
            }
        }
    }
}
