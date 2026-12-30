use std::collections::VecDeque;

use eframe::egui::{self, Color32, Rect, Stroke, StrokeKind};
use glam::{UVec2, Vec2, Vec3};

use crate::core::version::Version;
use crate::export::{self, Image, Job, Outcome};
use crate::render::{Framing, Inset, Scene};
use crate::ui::kit::{ACCENT, actions, choices, section, switch};
use crate::ui::viewport::Viewport;
use crate::worker::Worker;

const MIN_SIDE: u32 = 16;
const MAX_SIDE: u32 = 8192;
const MARGIN: f32 = 18.0;
const PRESETS: [(&str, UVec2); 5] = [
    ("Retrato 1536 × 2048", UVec2::new(1536, 2048)),
    ("Quadrado 2048 × 2048", UVec2::new(2048, 2048)),
    ("Paisagem 2048 × 1536", UVec2::new(2048, 1536)),
    ("Tela 1920 × 1080", UVec2::new(1920, 1080)),
    ("A4 a 300 dpi 2480 × 3508", UVec2::new(2480, 3508)),
];

fn describe(version: Version) -> (&'static str, &'static str) {
    match version {
        Version::Screen => (
            "Como na tela",
            "O modo de exibição, as cores e o chão escolhidos em Cena",
        ),
        Version::Shaded => (
            "Sombreado com contorno",
            "Volume em cinza com linha preta em volta de cada parte",
        ),
        Version::Skeleton => (
            "Esqueleto (OpenPose)",
            "Pontos e ossos coloridos, com os dedos",
        ),
        Version::Depth => ("Profundidade", "Claro é perto da câmera; escuro é longe"),
        Version::Normals => ("Normais", "A cor mostra para onde cada superfície aponta"),
        Version::Edges => ("Bordas", "Linhas brancas no fundo preto"),
    }
}

enum Request {
    Copy(Version),
    Save,
}

struct Order {
    scene: Scene,
    framing: Framing,
    size: UVec2,
    background: Option<Vec3>,
    waiting: VecDeque<Version>,
}

pub struct ExportPanel {
    size: UVec2,
    show_frame: bool,
    with_notes: bool,
    transparent: bool,
    color: [u8; 3],
    chosen: [bool; Version::ALL.len()],
    preview: Version,
    requested: Option<Request>,
    order: Option<Order>,
    exporter: Worker<Job, Outcome>,
}

impl ExportPanel {
    pub fn new(ctx: &egui::Context) -> Self {
        let ctx = ctx.clone();
        Self {
            size: PRESETS[0].1,
            show_frame: true,
            with_notes: true,
            transparent: true,
            color: [255; 3],
            chosen: Version::ALL.map(|_| true),
            preview: Version::Screen,
            requested: None,
            order: None,
            exporter: export::worker(move || ctx.request_repaint()),
        }
    }

    pub fn size(&self) -> UVec2 {
        self.size
    }

    pub fn is_busy(&self) -> bool {
        self.exporter.is_busy() || self.is_rendering()
    }

    pub fn is_rendering(&self) -> bool {
        self.order.is_some()
    }

    pub fn preview(&self) -> Version {
        self.preview
    }

    pub fn end_preview(&mut self) {
        self.preview = Version::Screen;
    }

    pub fn copy(&mut self) {
        if !self.is_busy() {
            self.requested = Some(Request::Copy(Version::Screen));
        }
    }

    pub fn finished(&mut self) -> Option<Result<String, String>> {
        match self.exporter.finished()? {
            Outcome::Encoded | Outcome::Forgotten => None,
            Outcome::Finished(result) => {
                self.order = None;
                Some(result)
            }
        }
    }

    pub fn controls(&mut self, ui: &mut egui::Ui) {
        section(ui, "Versões", |ui| self.version_controls(ui));
        section(ui, "Quadro", |ui| self.frame_controls(ui));
    }

    fn version_controls(&mut self, ui: &mut egui::Ui) {
        let free = !self.is_busy();
        for (version, chosen) in Version::ALL.into_iter().zip(&mut self.chosen) {
            let (name, hint) = describe(version);
            let row = ui.horizontal(|ui| {
                ui.checkbox(chosen, name).on_hover_text(hint);
                let right = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(right, |ui| {
                    let copy = ui.add_enabled(free, egui::Button::new("Copiar").small());
                    if copy.clicked() {
                        self.requested = Some(Request::Copy(version));
                    }
                });
            });
            if ui.rect_contains_pointer(row.response.rect) {
                self.preview = version;
            }
        }
        ui.weak("Passe o mouse para ver na tela.");
        let names = [
            ("Marcar todas", "Salva as seis versões de uma vez"),
            ("Só a da tela", "Salva só o que você está vendo"),
        ];
        match actions(ui, 2, &names) {
            Some(0) => self.chosen = Version::ALL.map(|_| true),
            Some(_) => self.chosen = Version::ALL.map(|version| version == Version::Screen),
            None => {}
        }
        let count = self.chosen.iter().filter(|chosen| **chosen).count();
        let text = match count {
            0 | 1 => "Salvar imagem…".to_owned(),
            count => format!("Salvar {count} imagens…"),
        };
        let save = ui.add_enabled_ui(free && count > 0, |ui| {
            let text = egui::RichText::new(text).color(Color32::WHITE);
            let button = egui::Button::new(text)
                .fill(ACCENT)
                .min_size(egui::vec2(0.0, 28.0));
            ui.vertical_centered_justified(|ui| ui.add(button)).inner
        });
        if save
            .inner
            .on_hover_text("Você escolhe o nome uma vez; cada versão ganha o seu final")
            .clicked()
        {
            self.requested = Some(Request::Save);
        }
    }

    fn frame_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let side = |value| {
                egui::DragValue::new(value)
                    .range(MIN_SIDE..=MAX_SIDE)
                    .speed(4.0)
            };
            ui.add(side(&mut self.size.x)).on_hover_text("Largura");
            ui.label("×");
            ui.add(side(&mut self.size.y)).on_hover_text("Altura");
            ui.label("px");
            ui.menu_button("Prontos", |ui| {
                for (name, size) in PRESETS {
                    if ui.button(name).clicked() {
                        self.size = size;
                        ui.close();
                    }
                }
            });
        });
        let options = [
            (
                true,
                "Sem fundo",
                "PNG transparente, para colar por cima no Krita",
            ),
            (
                false,
                "Fundo colorido",
                "A moldura mostra a cor que vai sair na imagem",
            ),
        ];
        if let Some(transparent) = choices(ui, 2, self.transparent, &options) {
            self.transparent = transparent;
        }
        if !self.transparent {
            ui.horizontal(|ui| {
                ui.color_edit_button_srgb(&mut self.color);
                ui.weak("Vale para as duas primeiras versões");
            });
        }
        let hint = "O retângulo na tela mostra o que sai na imagem";
        switch(ui, "Mostrar moldura", hint, &mut self.show_frame);
        let hint = "As notas saem na versão Como na tela; desligue para exportar sem elas";
        switch(ui, "Notas na imagem", hint, &mut self.with_notes);
    }

    fn noted(&self, scene: &Scene) -> Scene {
        let mut scene = scene.clone();
        if !self.with_notes {
            scene.notes.clear();
        }
        scene
    }

    fn background(&self) -> Option<Vec3> {
        let [red, green, blue] = self.color;
        let color = egui::Rgba::from(Color32::from_rgb(red, green, blue));
        (!self.transparent).then(|| Vec3::new(color.r(), color.g(), color.b()))
    }

    pub fn frame(&self, rect: Rect) -> Vec2 {
        framing(rect, self.size).half
    }

    pub fn room(&self, rect: Rect) -> Vec2 {
        let framing = framing(rect, self.size);
        framing.half * Vec2::new(framing.aspect, 1.0)
    }

    pub fn inset(&self, rect: Rect) -> Option<Inset> {
        let color = self.background().filter(|_| self.show_frame)?;
        Some(Inset {
            half: framing(rect, self.size).half,
            color,
        })
    }

    pub fn run(
        &mut self,
        viewport: &Viewport,
        scene: &Scene,
        rect: Rect,
    ) -> Option<Result<String, String>> {
        let requested = self.requested.take();
        let order = |waiting: VecDeque<Version>| Order {
            scene: self.noted(scene),
            framing: framing(rect, self.size),
            size: self.size,
            background: self.background(),
            waiting,
        };
        match requested {
            Some(Request::Copy(version)) => {
                return match order(VecDeque::new()).draw(viewport, version) {
                    Ok(image) => {
                        self.exporter.start(Job::Copy(image));
                        None
                    }
                    Err(message) => Some(Err(message)),
                };
            }
            Some(Request::Save) => {
                let chosen = Version::ALL.into_iter().zip(self.chosen);
                let chosen = chosen.filter_map(|(version, chosen)| chosen.then_some(version));
                self.order = Some(order(chosen.collect()));
            }
            None => {}
        }
        if self.exporter.is_busy() {
            return None;
        }
        let order = self.order.as_mut()?;
        let Some(version) = order.waiting.pop_front() else {
            self.order = None;
            self.exporter.start(Job::Save);
            return None;
        };
        match order.draw(viewport, version) {
            Ok(image) => {
                self.exporter.start(Job::Encode(version, image));
                None
            }
            Err(message) => {
                self.order = None;
                self.exporter.start(Job::Forget);
                Some(Err(message))
            }
        }
    }

    pub fn paint_frame(&self, painter: &egui::Painter, rect: Rect) {
        if !self.show_frame {
            return;
        }
        let frame = frame_rect(rect, self.size);
        let shade = Color32::from_black_alpha(60);
        for outside in [
            Rect::from_min_max(rect.min, egui::pos2(rect.max.x, frame.min.y)),
            Rect::from_min_max(egui::pos2(rect.min.x, frame.max.y), rect.max),
            Rect::from_min_max(
                egui::pos2(rect.min.x, frame.min.y),
                egui::pos2(frame.min.x, frame.max.y),
            ),
            Rect::from_min_max(
                egui::pos2(frame.max.x, frame.min.y),
                egui::pos2(rect.max.x, frame.max.y),
            ),
        ] {
            painter.rect_filled(outside, 0.0, shade);
        }
        let line = Stroke::new(1.0, Color32::from_white_alpha(150));
        painter.rect_stroke(frame, 0.0, line, StrokeKind::Outside);
    }
}

impl Order {
    fn draw(&self, viewport: &Viewport, version: Version) -> Result<Image, String> {
        let scene = Scene {
            version,
            ..self.scene.clone()
        };
        viewport.export(&scene, self.framing, self.size, self.background)
    }
}

fn frame_rect(viewport: Rect, size: UVec2) -> Rect {
    let room = (viewport.size() - egui::Vec2::splat(2.0 * MARGIN)).max(egui::Vec2::splat(1.0));
    let scale = (room.x / size.x as f32).min(room.y / size.y as f32);
    let frame = egui::vec2(size.x as f32, size.y as f32) * scale;
    Rect::from_center_size(viewport.center(), frame)
}

fn framing(viewport: Rect, size: UVec2) -> Framing {
    let share = frame_rect(viewport, size).size() / viewport.size();
    Framing {
        half: Vec2::new(share.x, share.y),
        ..Framing::full(viewport.aspect_ratio())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::overflow;

    #[test]
    fn the_controls_fit_in_the_side_panel() {
        let mut panel = ExportPanel::new(&egui::Context::default());
        panel.transparent = false;
        panel.size = UVec2::splat(MAX_SIDE);
        let extra = overflow(|ui| panel.controls(ui));
        assert!(extra <= 0.5, "passou {extra} pontos");
    }

    #[test]
    fn frame_has_the_image_shape_and_fits_the_viewport() {
        for viewport in [egui::vec2(870.0, 760.0), egui::vec2(300.0, 900.0)] {
            let viewport = Rect::from_min_size(egui::pos2(40.0, 10.0), viewport);
            for (_, size) in PRESETS {
                let frame = frame_rect(viewport, size);
                assert!(viewport.contains_rect(frame));
                let aspect = size.x as f32 / size.y as f32;
                assert!((frame.aspect_ratio() - aspect).abs() < 1e-3);

                let framing = framing(viewport, size);
                let exported = framing.aspect * framing.half.x / framing.half.y;
                assert!((exported - aspect).abs() < 1e-3, "imagem distorcida");
            }
        }
    }
}
