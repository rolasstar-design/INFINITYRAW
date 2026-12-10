//! Renderizado del proxy con OpenGL (glow) dentro de un PaintCallback de egui.
//!
//! La textura es RGBA16 (normalizada) y vive solo en la GPU: tras subirla se
//! descarta la copia de CPU. Las Fases 2 y 3 ampliarán `view.frag` con el motor
//! de revelado; el flujo de datos (proxy -> textura -> shader) ya queda fijado.

use crate::loader::Proxy;
use eframe::egui_glow::ShaderVersion;
use eframe::glow::{self, HasContext};

const VERT: &str = include_str!("shaders/view.vert");
const FRAG: &str = include_str!("shaders/view.frag");

#[derive(Clone, Copy, Default)]
pub struct ViewParams {
    pub exposure_ev: f32,
}

pub struct Renderer {
    program: glow::Program,
    vao: glow::VertexArray,
    texture: Option<glow::Texture>,
    pending: Option<Proxy>,
    linear: bool,
    u_tex: Option<glow::UniformLocation>,
    u_ev: Option<glow::UniformLocation>,
    u_linear: Option<glow::UniformLocation>,
}

impl Renderer {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        unsafe {
            let sv = ShaderVersion::get(gl);
            let decl = sv.version_declaration();
            let program = gl.create_program()?;
            let mut shaders = Vec::new();
            for (kind, src) in [(glow::VERTEX_SHADER, VERT), (glow::FRAGMENT_SHADER, FRAG)] {
                let sh = gl.create_shader(kind)?;
                gl.shader_source(sh, &format!("{decl}\n{src}"));
                gl.compile_shader(sh);
                if !gl.get_shader_compile_status(sh) {
                    return Err(format!("shader: {}", gl.get_shader_info_log(sh)));
                }
                gl.attach_shader(program, sh);
                shaders.push(sh);
            }
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(format!("enlace: {}", gl.get_program_info_log(program)));
            }
            for sh in shaders {
                gl.detach_shader(program, sh);
                gl.delete_shader(sh);
            }
            let vao = gl.create_vertex_array()?;
            Ok(Self {
                u_tex: gl.get_uniform_location(program, "u_tex"),
                u_ev: gl.get_uniform_location(program, "u_ev"),
                u_linear: gl.get_uniform_location(program, "u_linear"),
                program,
                vao,
                texture: None,
                pending: None,
                linear: false,
            })
        }
    }

    /// Encola un proxy nuevo; se sube a la GPU en el siguiente `paint`
    /// (ahí el contexto GL es seguro de usar).
    pub fn set_proxy(&mut self, proxy: Proxy) {
        self.pending = Some(proxy);
    }

    fn upload(&mut self, gl: &glow::Context, p: Proxy) {
        unsafe {
            if let Some(old) = self.texture.take() {
                gl.delete_texture(old);
            }
            let Ok(tex) = gl.create_texture() else { return };
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA16 as i32,
                p.width as i32,
                p.height as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_SHORT,
                glow::PixelUnpackData::Slice(Some(bytemuck::cast_slice(&p.rgba16))),
            );
            gl.generate_mipmap(glow::TEXTURE_2D);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            self.texture = Some(tex);
            self.linear = p.linear;
            // `p` (la copia de CPU) se libera aquí al salir de ámbito.
        }
    }

    pub fn paint(&mut self, gl: &glow::Context, params: ViewParams) {
        if let Some(p) = self.pending.take() {
            self.upload(gl, p);
        }
        let Some(tex) = self.texture else { return };
        unsafe {
            gl.use_program(Some(self.program));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.uniform_1_i32(self.u_tex.as_ref(), 0);
            gl.uniform_1_f32(self.u_ev.as_ref(), params.exposure_ev);
            gl.uniform_1_i32(self.u_linear.as_ref(), self.linear as i32);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.bind_vertex_array(None);
        }
    }

    pub fn destroy(&mut self, gl: &glow::Context) {
        unsafe {
            if let Some(t) = self.texture.take() {
                gl.delete_texture(t);
            }
            gl.delete_program(self.program);
            gl.delete_vertex_array(self.vao);
        }
    }
}
