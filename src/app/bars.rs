use eframe::egui::{self, Align, Color32, Layout, Panel, vec2};

use super::App;
use crate::core::camera::View;
use crate::core::prop::Shape;
use crate::files::Job;
use crate::ui::help::help;
use crate::ui::icons::{Icon, icon_button, labeled_button, toggle_button};
use crate::ui::look::style_choice;
use crate::ui::posing::bone_name;
use crate::ui::props::{measures, shape_menu};
use crate::ui::shortcuts::Command;
use crate::ui::{PADDING, status_line, window};

const TOOLBAR: f32 = 36.0;
const STATUS: f32 = 24.0;
const CORNER: f32 = 10.0;
const BRIGHT: f32 = 0.3;
const VIEWS: [(View, &str, &str); 4] = [
    (View::Front, "Frente", "Tecla 1"),
    (
        View::ThreeQuarter,
        "3/4",
        "Tecla 2; de novo mostra o outro lado",
    ),
    (View::Side, "Perfil", "Tecla 3; de novo mostra o outro lado"),
    (View::Back, "Costas", "Tecla 4"),
];

impl App {
    pub fn toolbar(&mut self, ui: &mut egui::Ui) {
        Panel::top("toolbar")
            .resizable(false)
            .exact_size(TOOLBAR)
            .show(ui, |ui| {
                let bar = ui.max_rect().expand2(vec2(PADDING, 0.0));
                window::drag_area(ui, bar);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.add_space(window::CONTROLS.x + window::MARGIN.x);
                    let canvas = labeled_button(ui, Icon::Canvas, "Só o campo");
                    if canvas
                        .on_hover_text("Esconde os painéis e as barras (Tab)")
                        .clicked()
                    {
                        self.perform(Command::CanvasOnly);
                    }
                    if icon_button(ui, Icon::Help, "Ajuda")
                        .on_hover_text("Ajuda")
                        .clicked()
                    {
                        self.show_help = !self.show_help;
                    }
                    ui.separator();
                    let left = Layout::left_to_right(Align::Center);
                    ui.with_layout(left, |ui| {
                        egui::ScrollArea::horizontal()
                            .id_salt("tools")
                            .show(ui, |ui| self.tools(ui));
                    });
                });
            });
    }

    fn tools(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = 3.0;
        let free = !self.files.is_busy();
        ui.add_enabled_ui(free, |ui| {
            let open = icon_button(ui, Icon::Open, "Abrir pose");
            if open
                .on_hover_text(
                    "Abrir pose: traz os manequins, os objetos e a câmera de um arquivo (Ctrl+O)",
                )
                .clicked()
            {
                self.files.start(Job::Open);
            }
        });
        let (undo, redo) = (self.history.can_undo(), self.history.can_redo());
        let buttons = [
            (
                free,
                Icon::Save,
                "Salvar pose: guarda os manequins, os objetos e a câmera (Ctrl+S)",
                Command::SavePose,
            ),
            (undo, Icon::Undo, "Desfazer (Ctrl+Z)", Command::Undo),
            (redo, Icon::Redo, "Refazer (Ctrl+Shift+Z)", Command::Redo),
        ];
        for (index, (enabled, icon, hint, command)) in buttons.into_iter().enumerate() {
            if index == 1 {
                ui.separator();
            }
            let button = ui.add_enabled_ui(enabled, |ui| icon_button(ui, icon, hint));
            if button.inner.on_hover_text(hint).clicked() {
                self.perform(command);
            }
        }
        ui.separator();
        style_choice(ui, &mut self.scene.look.style);
        ui.separator();
        for (view, name, hint) in VIEWS {
            ui.spacing_mut().button_padding.x = 6.0;
            if ui.button(name).on_hover_text(hint).clicked() {
                self.perform(Command::Look(view));
            }
        }
        let recenter = icon_button(ui, Icon::Recenter, "Recentralizar");
        if recenter
            .on_hover_text("Recentralizar a câmera (0)")
            .clicked()
        {
            self.perform(Command::Recenter);
        }
        ui.separator();
        let mirror = icon_button(ui, Icon::Mirror, "Espelhar");
        if mirror
            .on_hover_text("Espelhar a pose: troca esquerda e direita (M)")
            .clicked()
        {
            self.perform(Command::Mirror);
        }
        ui.separator();
        let room = self.studio.has_room_for_props();
        let object = ui.add_enabled_ui(room, |ui| {
            let button = labeled_button(ui, Icon::Prop(Shape::Box), "Objeto");
            shape_menu(&button.on_hover_text("Adicionar formas 3D à cena"))
        });
        if let Some(shape) = object.inner {
            self.perform(Command::AddProp(shape));
        }
        let room = self.studio.has_room_for_notes();
        let is_placing = self.notes.is_placing();
        let note = ui.add_enabled_ui(room || is_placing, |ui| {
            toggle_button(ui, Icon::Note, "Nota", is_placing)
        });
        let hint = "Escreve uma nota: presa ao corpo, a um objeto ou ao chão, ou solta (N)";
        if note.inner.on_hover_text(hint).clicked() {
            self.perform(Command::AddNote);
        }
        let sun = toggle_button(ui, Icon::Sun, "Sol", self.sun.shown);
        if sun
            .on_hover_text("Mostra o sol na cena; arraste-o para mudar as sombras (L)")
            .clicked()
        {
            self.perform(Command::ToggleSun);
        }
        let free = !self.files.is_busy();
        let picture = ui.add_enabled_ui(free, |ui| labeled_button(ui, Icon::Picture, "Imagem"));
        let hint = "Abre uma imagem de referência na cena; Ctrl+V cola uma copiada";
        if picture.inner.on_hover_text(hint).clicked() {
            self.perform(Command::OpenPicture);
        }
    }

    pub fn status_bar(&mut self, ui: &mut egui::Ui) {
        Panel::bottom("status")
            .resizable(false)
            .exact_size(STATUS)
            .show(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let size = self.export.size();
                    ui.weak(format!("{} × {} px", size.x, size.y))
                        .on_hover_text("Tamanho da imagem; muda em Exportar");
                    ui.separator();
                    let props = self.studio.props();
                    let prop = self
                        .posing
                        .selected_prop()
                        .and_then(|index| props.get(index));
                    let prop =
                        prop.map(|prop| format!("{}: {}", prop.shape.name(), measures(prop)));
                    let piece = prop.or(self.posing.selected().map(bone_name));
                    ui.weak(piece.unwrap_or("Nenhuma peça selecionada".to_owned()));
                    ui.separator();
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        if self.export.is_busy() {
                            ui.weak("Exportando…");
                        } else {
                            status_line(ui, self.status.as_ref());
                        }
                    });
                });
            });
    }

    pub fn window_ink(&self) -> Color32 {
        let is_bright = self.scene.backdrop.average().element_sum() > BRIGHT * 3.0;
        match self.canvas_only && is_bright {
            true => Color32::BLACK,
            false => Color32::WHITE,
        }
    }

    pub fn canvas_overlay(&mut self, ctx: &egui::Context, rect: egui::Rect) {
        let ink = self.window_ink();
        let below = window::MARGIN.y * 2.0 + window::CONTROLS.y;
        egui::Area::new(egui::Id::unique("show_panels"))
            .pivot(egui::Align2::RIGHT_TOP)
            .fixed_pos(rect.right_top() + vec2(-CORNER, below))
            .show(ctx, |ui| {
                ui.visuals_mut().widgets.inactive.fg_stroke.color = ink;
                let button = icon_button(ui, Icon::Panels, "Mostrar painéis");
                if button
                    .on_hover_text("Mostrar painéis (Tab ou Esc)")
                    .clicked()
                {
                    self.perform(Command::ShowPanels);
                }
            });
        let busy = Some(Ok("Exportando…".to_owned()));
        let status = if self.export.is_busy() {
            busy.as_ref()
        } else {
            self.status.as_ref()
        };
        if status.is_some() {
            egui::Area::new(egui::Id::unique("canvas_status"))
                .pivot(egui::Align2::LEFT_BOTTOM)
                .fixed_pos(rect.left_bottom() + vec2(CORNER, -CORNER))
                .interactable(false)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| status_line(ui, status));
                });
        }
    }

    pub fn help_window(&mut self, ctx: &egui::Context) {
        egui::Window::new("Ajuda")
            .open(&mut self.show_help)
            .default_width(320.0)
            .default_height(460.0)
            .vscroll(true)
            .collapsible(false)
            .show(ctx, |ui| {
                help(ui);
                ui.add_space(6.0);
                ui.checkbox(&mut self.show_diagnostics, "Diagnóstico");
            });
    }
}
