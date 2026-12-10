//! Carga de archivos (RAW vía LibRaw, JPG/PNG vía `image`) y generación del proxy.
//!
//! El proxy es lo ÚNICO que se conserva en memoria durante la edición:
//! como máximo `PROXY_MAX` px por el lado mayor, RGBA de 16 bits (~22 MB a 2048x1365).

use crate::raw;
use image::{DynamicImage, ImageBuffer, ImageDecoder, ImageReader, Rgb};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::Instant;

pub const PROXY_MAX: u32 = 2048;

pub const EXTENSIONS: &[&str] = &["arw", "cr2", "cr3", "png", "jpg", "jpeg"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Raw,
    Raster,
}

pub fn kind_of(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "arw" | "cr2" | "cr3" => Some(Kind::Raw),
        "png" | "jpg" | "jpeg" => Some(Kind::Raster),
        _ => None,
    }
}

/// Proxy listo para subir a la GPU.
pub struct Proxy {
    pub width: u32,
    pub height: u32,
    /// RGBA, 16 bits por canal, fila 0 = parte superior.
    pub rgba16: Vec<u16>,
    /// true: datos lineales (RAW); false: ya codificados en sRGB (JPG/PNG).
    pub linear: bool,
}

pub struct Loaded {
    pub path: PathBuf,
    pub proxy: Proxy,
    pub info: Vec<String>,
    pub millis: u128,
}

pub type LoadResult = Result<Loaded, (PathBuf, String)>;

/// Lanza la carga en un hilo y devuelve el canal por el que llegará el resultado.
pub fn spawn_load(path: PathBuf, ctx: eframe::egui::Context) -> Receiver<LoadResult> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let res = load(&path).map_err(|e| (path.clone(), e));
        let _ = tx.send(res);
        ctx.request_repaint();
    });
    rx
}

pub fn load(path: &Path) -> Result<Loaded, String> {
    let t0 = Instant::now();
    let kind = kind_of(path).ok_or_else(|| "formato no soportado".to_string())?;
    let mut info = Vec::new();

    let (img, linear) = match kind {
        Kind::Raw => {
            let d = raw::decode_for_proxy(path, PROXY_MAX)?;
            info.push(format!("Cámara: {}", d.camera));
            info.push(format!("Resolución: {} x {} px", d.full_width, d.full_height));
            let mut exif = Vec::new();
            if d.iso > 0.0 {
                exif.push(format!("ISO {:.0}", d.iso));
            }
            if d.shutter > 0.0 {
                exif.push(if d.shutter < 1.0 {
                    format!("1/{:.0} s", 1.0 / d.shutter)
                } else {
                    format!("{:.1} s", d.shutter)
                });
            }
            if d.aperture > 0.0 {
                exif.push(format!("f/{:.1}", d.aperture));
            }
            if d.focal_len > 0.0 {
                exif.push(format!("{:.0} mm", d.focal_len));
            }
            if !exif.is_empty() {
                info.push(exif.join("  ·  "));
            }
            info.push(format!(
                "Decodificado a {} x {} ({})",
                d.width,
                d.height,
                if d.half_size { "media resolución" } else { "completa" }
            ));
            let buf = ImageBuffer::<Rgb<u16>, Vec<u16>>::from_raw(d.width, d.height, d.rgb16)
                .ok_or("buffer RGB inconsistente")?;
            (DynamicImage::ImageRgb16(buf), true)
        }
        Kind::Raster => {
            let mut dec = ImageReader::open(path)
                .map_err(|e| format!("no se pudo abrir: {e}"))?
                .with_guessed_format()
                .map_err(|e| format!("formato desconocido: {e}"))?
                .into_decoder()
                .map_err(|e| format!("no se pudo decodificar: {e}"))?;
            let orientation = dec.orientation().ok();
            let (w, h) = dec.dimensions();
            let mut img =
                DynamicImage::from_decoder(dec).map_err(|e| format!("error de decodificación: {e}"))?;
            if let Some(o) = orientation {
                img.apply_orientation(o);
            }
            info.push(format!("Resolución: {w} x {h} px"));
            (img, false)
        }
    };

    let proxy = make_proxy(img, PROXY_MAX, linear);
    info.push(format!("Proxy: {} x {} px", proxy.width, proxy.height));
    Ok(Loaded {
        path: path.to_path_buf(),
        proxy,
        info,
        millis: t0.elapsed().as_millis(),
    })
}

/// Reduce (nunca amplía) a `max_dim` px por el lado mayor y convierte a RGBA16.
pub fn make_proxy(img: DynamicImage, max_dim: u32, linear: bool) -> Proxy {
    let img = if img.width().max(img.height()) > max_dim {
        // `thumbnail` conserva la proporción y promedia por áreas: buena calidad
        // para reducciones grandes y sin copias extra del tipo de pixel original.
        img.thumbnail(max_dim, max_dim)
    } else {
        img
    };
    let rgba = img.into_rgba16();
    Proxy {
        width: rgba.width(),
        height: rgba.height(),
        rgba16: rgba.into_raw(),
        linear,
    }
}

/// Archivos soportados de la carpeta de `path`, ordenados por nombre, y la
/// posición de `path` dentro de la lista.
pub fn siblings(path: &Path) -> (Vec<PathBuf>, usize) {
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_file() && kind_of(p).is_some())
                .collect()
        })
        .unwrap_or_default();
    files.sort_by_key(|p| p.file_name().map(|n| n.to_ascii_lowercase()));
    let idx = files.iter().position(|p| p == path).unwrap_or(0);
    if files.is_empty() {
        files.push(path.to_path_buf());
    }
    (files, idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_larger_than_proxy_is_downscaled_keeping_aspect() {
        let p = std::env::temp_dir().join("revelador_test_4000x3000.png");
        let img = image::RgbImage::from_fn(4000, 3000, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 128])
        });
        img.save(&p).unwrap();
        let l = load(&p).unwrap();
        assert_eq!(l.proxy.width, 2048);
        assert_eq!(l.proxy.height, 1536);
        assert_eq!(l.proxy.rgba16.len(), 2048 * 1536 * 4);
        assert!(!l.proxy.linear);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn small_jpg_is_not_upscaled() {
        let p = std::env::temp_dir().join("revelador_test_640x480.jpg");
        image::RgbImage::from_pixel(640, 480, image::Rgb([10, 200, 90]))
            .save(&p)
            .unwrap();
        let l = load(&p).unwrap();
        assert_eq!((l.proxy.width, l.proxy.height), (640, 480));
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn extensions_are_case_insensitive() {
        assert_eq!(kind_of(Path::new("A.ARW")), Some(Kind::Raw));
        assert_eq!(kind_of(Path::new("b.Cr3")), Some(Kind::Raw));
        assert_eq!(kind_of(Path::new("c.JPG")), Some(Kind::Raster));
        assert_eq!(kind_of(Path::new("d.txt")), None);
    }
}
