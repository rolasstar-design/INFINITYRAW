// Shim C mínimo sobre la API C++ de LibRaw.
// Evita declarar a mano las estructuras de LibRaw en Rust (layout frágil):
// Rust solo ve la struct RvImage y tres funciones extern "C".
#include <libraw/libraw.h>

#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstring>

extern "C" {

struct RvImage {
    uint16_t *data;     // RGB intercalado, 16 bits, LINEAL (primarios sRGB), ya orientado
    int width;          // dimensiones de `data`
    int height;
    int full_width;     // dimensiones del RAW completo (orientado)
    int full_height;
    int half_size;      // 1 si se decodificó a media resolución
    float iso;
    float shutter;      // segundos
    float aperture;
    float focal_len;
    char camera[128];   // "Marca Modelo"
    void *handle;       // libraw_processed_image_t* (no tocar desde Rust)
};

static void set_err(char *err, int err_len, const char *msg) {
    if (err && err_len > 0) {
        std::snprintf(err, (size_t)err_len, "%s", msg);
    }
}

const char *rv_libraw_version(void) { return LibRaw::version(); }

// Decodifica un RAW pensado para generar un proxy de vista previa.
//  - Si el lado mayor del sensor es >= 2*target_max usa half_size (agrupa 2x2 sin
//    demosaico completo): ~4x menos CPU y RAM, y la salida sigue >= target_max.
//  - Balance de blancos de cámara aplicado, salida lineal 16 bits (gamma 1:1).
//  - Libera TODA la memoria de LibRaw antes de volver; solo queda el buffer RGB.
// Devuelve 0 si todo fue bien; si no, un código LibRaw (<0) o >0 y `err` con texto.
int rv_decode(const char *path, int target_max, RvImage *out, char *err, int err_len) {
    if (!path || !out) {
        set_err(err, err_len, "argumentos nulos");
        return 1;
    }
    std::memset(out, 0, sizeof(*out));

    LibRaw *lr = new LibRaw();
    int rc = lr->open_file(path);
    if (rc != LIBRAW_SUCCESS) {
        set_err(err, err_len, libraw_strerror(rc));
        delete lr;
        return rc ? rc : 1;
    }

    const int iw = lr->imgdata.sizes.iwidth;
    const int ih = lr->imgdata.sizes.iheight;
    const int flip = lr->imgdata.sizes.flip;
    const bool swap = (flip & 4) != 0;
    out->full_width = swap ? lr->imgdata.sizes.height : lr->imgdata.sizes.width;
    out->full_height = swap ? lr->imgdata.sizes.width : lr->imgdata.sizes.height;
    out->iso = lr->imgdata.other.iso_speed;
    out->shutter = lr->imgdata.other.shutter;
    out->aperture = lr->imgdata.other.aperture;
    out->focal_len = lr->imgdata.other.focal_len;
    std::snprintf(out->camera, sizeof(out->camera), "%s %s",
                  lr->imgdata.idata.make, lr->imgdata.idata.model);

    const int half = (std::max(iw, ih) >= 2 * std::max(target_max, 1)) ? 1 : 0;
    out->half_size = half;

    libraw_output_params_t &p = lr->imgdata.params;
    p.half_size = half;
    p.output_bps = 16;
    p.output_color = 1;        // primarios sRGB
    p.gamm[0] = 1.0;           // gamma 1:1 => salida lineal
    p.gamm[1] = 1.0;
    p.no_auto_bright = 1;      // sin autoexposición: lo que registró el sensor
    p.use_camera_wb = 1;       // WB "as shot" (Fase 2 pasará a multiplicadores en shader)
    p.use_auto_wb = 0;
    p.user_qual = 0;       // interpolación lineal (solo se usa en sensores pequeños)
    p.highlight = 0;           // recorte de altas luces
    p.user_flip = -1;          // respetar la orientación de la cámara

    rc = lr->unpack();
    if (rc != LIBRAW_SUCCESS) {
        set_err(err, err_len, libraw_strerror(rc));
        delete lr;
        return rc ? rc : 1;
    }
    rc = lr->dcraw_process();
    if (rc != LIBRAW_SUCCESS) {
        set_err(err, err_len, libraw_strerror(rc));
        delete lr;
        return rc ? rc : 1;
    }

    int mrc = 0;
    libraw_processed_image_t *img = lr->dcraw_make_mem_image(&mrc);
    if (!img || mrc != LIBRAW_SUCCESS) {
        set_err(err, err_len, libraw_strerror(mrc ? mrc : LIBRAW_UNSUFFICIENT_MEMORY));
        if (img) LibRaw::dcraw_clear_mem(img);
        delete lr;
        return mrc ? mrc : 1;
    }

    // Libera buffers RAW y de trabajo de LibRaw antes de que Rust copie/reduzca.
    delete lr;

    if (img->type != LIBRAW_IMAGE_BITMAP || img->bits != 16 || img->colors != 3) {
        set_err(err, err_len, "formato de salida inesperado de LibRaw");
        LibRaw::dcraw_clear_mem(img);
        return 2;
    }

    out->data = reinterpret_cast<uint16_t *>(img->data);
    out->width = img->width;
    out->height = img->height;
    out->handle = img;
    return 0;
}

void rv_free(RvImage *img) {
    if (img && img->handle) {
        LibRaw::dcraw_clear_mem(static_cast<libraw_processed_image_t *>(img->handle));
        img->handle = nullptr;
        img->data = nullptr;
    }
}

} // extern "C"
