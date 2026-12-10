use crate::gpu::{Renderer, ViewParams};
use crate::loader::{self, LoadResult, EXTENSIONS};
use eframe::egui::{self, Align2, Color32, FontId, Key, Rect, Sense, Vec2};
use eframe::egui_glow;
use eframe::glow;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

/// Si `X` se mantiene más tiempo que esto, al soltarla se vuelve a "Después"
/// (modo "mantener"); un toque corto alterna de forma permanente.
const HOLD_THRESHOLD_S: f64 = 0.35;

pub struct App {
    gl: Arc<glow::Context>,
    renderer: Option<Arc<Mutex<Renderer>>>,
    gpu_error: Option<String>,

    rx: Option<Receiver<LoadResult>>,
    loading: Option<PathBuf>,
    error: Option<String>,

    files: Vec<PathBuf>,
    index: usize,
    current: Option<PathBuf>,
    info: Vec<String>,
    load_ms: u128,
    aspect: f32,

    // Banco de pruebas de la Fase 1: un único control para que "Antes/Después" sea visible.
    exposure_ev: f32,
    show_before: bool,
    x_down_at: Option<f64>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, initial: Option<PathBuf>) -> Self {
        let gl = cc.gl.clone().expect("eframe debe usar el backend glow (OpenGL)");
        let (renderer, gpu_error) = match Renderer::new(&gl) {
            Ok(r) => (Some(Arc::new(Mutex::new(r))), None),
            Err(e) => (None, Some(e)),
        };
        let mut app = Self {
            gl,
            renderer,
            gpu_error,
            rx: None,
            loading: None,
            error: None,
            files: Vec::new(),
            index: 0,
            current: None,
            info: Vec::new(),
            load_ms: 0,
            aspect: 1.5,
            exposure_ev: 0.0,
            show_before: false,
            x_down_at: None,
        };
        if let Some(p) = initial {
            app.open(p, &cc.egui_ctx, true);
        }
        app
    }

    fn open(&mut self, path: PathBuf, ctx: &egui::Context, rescan: bool) {
        if rescan {
            let (files, idx) = loader::siblings(&path);
            self.files = files;
            self.index = idx;
        }
        self.loading = Some(path.clone());
        self.error = None;
        // Reemplazar `rx` descarta el resultado de cualquier carga anterior.
        self.rx = Some(loader::spawn_load(path, ctx.clone()));
    }

    fn step(&mut self, delta: isize, ctx: &egui::Context) {
        if self.files.len() < 2 {
            return;
        }
        let n = self.files.len() as isize;
        self.index = (self.index as isize + delta).rem_euclid(n) as usize;
        let p = self.files[self.index].clone();
        self.open(p, ctx, false);
    }

    fn poll_loader(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.rx else { return };
        match rx.try_recv() {
            Ok(Ok(loaded)) => {
                self.aspect = loaded.proxy.width as f32 / loaded.proxy.height.max(1) as f32;
                if let Some(r) = &self.renderer {
                    r.lock().unwrap_or_else(|e| e.into_inner()).set_proxy(loaded.proxy);
                }
                let name = loaded.path.file_name().map(|n| n.to_string_lossy().into_owned());
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
                    "Revelador — {}",
                    name.as_deref().unwrap_or("")
                )));
                self.current = Some(loaded.path);
                self.info = loaded.info;
                self.load_ms = loaded.millis;
                self.loading = None;
                self.rx = None;
            }
            Ok(Err((path, msg))) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.error = Some(format!("{name}: {msg}"));
                self.loading = None;
                self.rx = None;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.loading = None;
                self.rx = None;
            }
        }
    }

    fn pick_file(&mut self, ctx: &egui::Context) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("Imágenes y RAW", EXTENSIONS)
            .pick_file()
        {
            self.open(p, ctx, true);
        }
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        // Archivos arrastrados a la ventana.
        let dropped = ctx.input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone()));
        if let Some(p) = dropped {
            self.open(p, ctx, true);
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        // Eventos crudos: así se ignora la repetición automática de teclado.
        let events = ctx.input(|i| i.events.clone());
        let now = ctx.input(|i| i.time);
        for ev in events {
            if let egui::Event::Key { key, pressed, repeat, modifiers, .. } = ev {
                if modifiers.command || modifiers.alt || repeat {
                    continue;
                }
                match (key, pressed) {
                    (Key::X, true) => {
                        self.show_before = !self.show_before;
                        self.x_down_at = Some(now);
                    }
                    (Key::X, false) => {
                        if let Some(t0) = self.x_down_at.take() {
                            if now - t0 > HOLD_THRESHOLD_S {
                                self.show_before = !self.show_before;
                            }
                        }
                    }
                    (Key::ArrowRight, true) => self.step(1, ctx),
                    (Key::ArrowLeft, true) => self.step(-1, ctx),
                    (Key::O, true) if modifiers.is_none() => self.pick_file(ctx),
                    _ => {}
                }
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_loader(ctx);
        self.handle_input(ctx);

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Abrir…  (O)").clicked() {
                    self.pick_file(ctx);
                }
                ui.separator();
                if ui.add_enabled(self.files.len() > 1, egui::Button::new("◀")).clicked() {
                    self.step(-1, ctx);
                }
                if ui.add_enabled(self.files.len() > 1, egui::Button::new("▶")).clicked() {
                    self.step(1, ctx);
                }
                if let Some(p) = &self.current {
                    ui.label(format!(
                        "{}  ({}/{})",
                        p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(),
                        self.index + 1,
                        self.files.len().max(1)
                    ));
                }
                ui.separator();
                ui.toggle_value(&mut self.show_before, "Antes (X)");
                if self.loading.is_some() {
                    ui.separator();
                    ui.spinner();
                    ui.label("Cargando…");
                }
            });
        });

        egui::SidePanel::right("side").default_width(260.0).show(ctx, |ui| {
            ui.heading("Revelado");
            ui.add_space(4.0);
            ui.label("Banco de pruebas (Fase 1)");
            ui.add(
                egui::Slider::new(&mut self.exposure_ev, -4.0..=4.0)
                    .text("Exposición EV")
                    .step_by(0.01),
            );
            if ui.button("Restablecer").clicked() {
                self.exposure_ev = 0.0;
            }
            ui.add_space(4.0);
            ui.weak("Mueve el control y pulsa X para comparar con la imagen sin revelar.");
            ui.separator();
            ui.heading("Archivo");
            if self.info.is_empty() {
                ui.weak("Sin archivo");
            }
            for line in &self.info {
                ui.label(line);
            }
            if self.current.is_some() {
                ui.weak(format!("Carga: {} ms", self.load_ms));
            }
            ui.separator();
            ui.weak(format!("LibRaw {}", crate::raw::libraw_version()));
            ui.weak("← → cambia de foto · O abre · X antes/después");
        });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_gray(24)))
            .show(ctx, |ui| {
                let avail = ui.available_size();
                let (area, _) = ui.allocate_exact_size(avail, Sense::hover());

                if let Some(e) = self.gpu_error.as_ref().or(self.error.as_ref()) {
                    ui.painter().text(
                        area.center(),
                        Align2::CENTER_CENTER,
                        e,
                        FontId::proportional(15.0),
                        Color32::from_rgb(255, 120, 120),
                    );
                    if self.gpu_error.is_some() {
                        return;
                    }
                }

                if self.current.is_none() {
                    if self.loading.is_none() && self.error.is_none() {
                        ui.painter().text(
                            area.center(),
                            Align2::CENTER_CENTER,
                            "Arrastra aquí un ARW, CR2, CR3, JPG o PNG\no pulsa «Abrir…»",
                            FontId::proportional(18.0),
                            Color32::from_gray(150),
                        );
                    }
                    return;
                }

                // Ajustar el proxy a la zona visible conservando la proporción.
                let mut size = Vec2::new(area.width(), area.width() / self.aspect);
                if size.y > area.height() {
                    size = Vec2::new(area.height() * self.aspect, area.height());
                }
                let rect = Rect::from_center_size(area.center(), size);

                if let Some(renderer) = &self.renderer {
                    let renderer = renderer.clone();
                    let gl = self.gl.clone();
                    let params = ViewParams {
                        exposure_ev: if self.show_before { 0.0 } else { self.exposure_ev },
                    };
                    let cb = egui_glow::CallbackFn::new(move |_info, _painter| {
                        renderer
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .paint(&gl, params);
                    });
                    ui.painter().add(egui::PaintCallback {
                        rect,
                        callback: Arc::new(cb),
                    });
                }

                let label = if self.show_before { "ANTES" } else { "DESPUÉS" };
                let pos = rect.left_top() + Vec2::splat(10.0);
                let galley = ui.painter().layout_no_wrap(
                    label.to_string(),
                    FontId::proportional(14.0),
                    Color32::WHITE,
                );
                let bg = Rect::from_min_size(pos, galley.size() + Vec2::new(12.0, 6.0));
                ui.painter().rect_filled(bg, 4.0, Color32::from_black_alpha(160));
                ui.painter().galley(pos + Vec2::new(6.0, 3.0), galley, Color32::WHITE);
            });
    }

    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        if let (Some(gl), Some(r)) = (gl, &self.renderer) {
            r.lock().unwrap_or_else(|e| e.into_inner()).destroy(gl);
        }
    }
}
