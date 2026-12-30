use eframe::egui::{self, CentralPanel, Frame, Margin, Panel};

use super::App;
use crate::core::hand::Grip;
use crate::core::pose::Pose;
use crate::core::skeleton::Bone;
use crate::files::Job;
use crate::ui::camera::{camera_controls, light_controls};
use crate::ui::cast::{cast_controls, cast_height};
use crate::ui::dock::{self, HEADER, TABS as TABS_HEIGHT};
use crate::ui::icons::Icon;
use crate::ui::kit::{actions, section, switch};
use crate::ui::look::{ground_controls, look_controls};
use crate::ui::picture::Wish;
use crate::ui::proportions::proportion_controls;
use crate::ui::props::{Change, prop_controls};
use crate::ui::shortcuts::Command;
use crate::ui::{PADDING, PANEL_WIDTH, SCROLL_GUTTER};

const TOOLS_HEIGHT: f32 = 350.0;
const LEAST_TOOLS: f32 = 120.0;
const LEAST_POSES: f32 = 110.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Body,
    Look,
    Light,
    Camera,
    Picture,
    Export,
}

const TABS: [(Tab, Icon, &str); 6] = [
    (Tab::Body, Icon::Figure, "Boneco"),
    (Tab::Look, Icon::Look, "Visual"),
    (Tab::Light, Icon::Sun, "Luz"),
    (Tab::Camera, Icon::Camera, "Câmera"),
    (Tab::Picture, Icon::Picture, "Imagem"),
    (Tab::Export, Icon::Export, "Exportar"),
];

pub struct Docks {
    tab: Tab,
    tools_open: bool,
    cast_open: bool,
    poses_open: bool,
}

impl Default for Docks {
    fn default() -> Self {
        Self {
            tab: Tab::default(),
            tools_open: true,
            cast_open: true,
            poses_open: true,
        }
    }
}

impl Docks {
    pub fn show_selection(&mut self) {
        self.tab = Tab::Body;
        self.tools_open = true;
    }
}

impl App {
    pub fn side_panel(&mut self, ui: &mut egui::Ui) {
        Panel::right("side_panel")
            .resizable(false)
            .exact_size(PANEL_WIDTH + SCROLL_GUTTER)
            .frame(Frame::NONE.fill(ui.visuals().panel_fill))
            .show(ui, |ui| {
                ui.spacing_mut().scroll.floating_allocated_width = SCROLL_GUTTER;
                self.tools_dock(ui);
                self.cast_dock(ui);
                self.poses_dock(ui);
            });
    }

    fn tools_dock(&mut self, ui: &mut egui::Ui) {
        let cast = match self.docks.cast_open {
            true => cast_height(&self.studio),
            false => 0.0,
        };
        let others = 2.0 * HEADER + cast + LEAST_POSES;
        let most = (ui.available_height() - others).max(LEAST_TOOLS);
        let panel = if self.docks.tools_open {
            Panel::top("tools_open")
                .resizable(true)
                .default_size(TOOLS_HEIGHT)
                .size_range(LEAST_TOOLS..=most)
        } else {
            Panel::top("tools_closed")
                .resizable(false)
                .exact_size(TABS_HEIGHT)
        };
        panel.frame(Frame::NONE).show(ui, |ui| {
            let mut tab = self.docks.tab;
            let prop = self.posing.selected_prop();
            let note = self.notes.selected();
            let mut tabs = TABS;
            if note.is_some() {
                tabs[0] = (Tab::Body, Icon::Note, "Nota");
            }
            if let Some(index) = prop {
                let shape = self.studio.props()[index].shape;
                tabs[0] = (Tab::Body, Icon::Prop(shape), "Objeto");
            }
            dock::tabs(ui, &tabs, &mut tab, &mut self.docks.tools_open);
            self.docks.tab = tab;
            egui::ScrollArea::vertical()
                .id_salt(tab as u8)
                .auto_shrink(false)
                .show(ui, |ui| {
                    padded(ui, |ui| match tab {
                        Tab::Body if note.is_some() => self.note_tab(ui),
                        Tab::Body if prop.is_some() => self.prop_tab(ui),
                        Tab::Body => {
                            section(ui, "Corpo", |ui| self.body_controls(ui));
                            section(ui, "Mãos", |ui| self.grip_controls(ui));
                            self.proportions(ui);
                        }
                        Tab::Look => self.look_tab(ui),
                        Tab::Light => self.light_tab(ui),
                        Tab::Camera => self.camera_tab(ui),
                        Tab::Picture => self.picture_tab(ui),
                        Tab::Export => self.export.controls(ui),
                    });
                });
        });
    }

    fn cast_dock(&mut self, ui: &mut egui::Ui) {
        let inside = if self.docks.cast_open {
            cast_height(&self.studio)
        } else {
            0.0
        };
        Panel::top("cast")
            .resizable(false)
            .exact_size(HEADER + inside)
            .frame(Frame::NONE)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                dock::header(ui, "Na cena", &mut self.docks.cast_open);
                if inside == 0.0 {
                    return;
                }
                let bodies = self.posing.bodies();
                let (prop, note) = (self.posing.selected_prop(), self.notes.selected());
                let command = cast_controls(ui, bodies, &self.studio, prop, note);
                if let Some(command) = command {
                    self.perform(command);
                }
            });
    }

    fn poses_dock(&mut self, ui: &mut egui::Ui) {
        CentralPanel::no_frame().show(ui, |ui| {
            dock::header(ui, "Poses prontas", &mut self.docks.poses_open);
            if !self.docks.poses_open {
                return;
            }
            let chosen = padded(ui, |ui| self.poses.show(ui));
            if let Some(posture) = chosen {
                self.strike(posture);
            }
        });
    }

    fn look_tab(&mut self, ui: &mut egui::Ui) {
        let mut own = self.studio.active().inks;
        let several = self.studio.figures().len() > 1 || own.is_some();
        let figure = several.then(|| self.studio.active_index());
        look_controls(ui, &mut self.scene.look, &mut own, figure);
        if own != self.studio.active().inks {
            self.resizing.get_or_insert_with(|| self.studio.clone());
            self.studio.active_mut().inks = own;
        }
        ground_controls(ui, &mut self.scene.backdrop, &mut self.scene.floor.grid);
    }

    fn light_tab(&mut self, ui: &mut egui::Ui) {
        let scene = &mut self.scene;
        light_controls(
            ui,
            &mut scene.light,
            &mut self.sun.shown,
            &mut scene.floor.shadow,
            &scene.camera,
        );
    }

    fn camera_tab(&mut self, ui: &mut egui::Ui) {
        let height = self.posing.body(&self.studio).skeleton.standing_height();
        if let Some(command) = camera_controls(ui, &mut self.scene.camera, height) {
            self.perform(command);
        }
    }

    fn picture_tab(&mut self, ui: &mut egui::Ui) {
        match self.picture.controls(ui, !self.files.is_busy()) {
            Some(Wish::Open) => self.perform(Command::OpenPicture),
            Some(Wish::Paste) => self.files.start(Job::PastePhoto),
            None => {}
        }
    }

    pub fn show_picture_tab(&mut self) {
        self.docks.tab = Tab::Picture;
        self.docks.tools_open = true;
    }

    fn body_controls(&mut self, ui: &mut egui::Ui) {
        let names = [
            ("Pose neutra", "Volta a ficar em pé, com os braços soltos"),
            (
                "Apoiar no chão",
                "Sobe ou desce o corpo até encostar no chão",
            ),
        ];
        match actions(ui, 2, &names) {
            Some(0) => {
                let neutral = Pose::neutral(&self.posing.body(&self.studio).skeleton);
                self.change_studio(|_, studio| {
                    studio.repose(|pose| {
                        let place = pose.root_position;
                        *pose = neutral;
                        pose.root_position.x = place.x;
                        pose.root_position.z = place.z;
                    });
                });
            }
            Some(_) => {
                let before = self.studio.clone();
                self.posing.rest_on_floor(&mut self.studio);
                self.history.record(before, &self.studio);
            }
            None => {}
        }
        self.solid_floor(ui);
        let hint = "Os joelhos dobram para manter os pés no lugar quando a pelve se move";
        switch(ui, "Pés fixos", hint, &mut self.posing.pin_feet);
    }

    fn solid_floor(&mut self, ui: &mut egui::Ui) {
        let hint =
            "Ao abaixar o corpo, os joelhos dobram e os pés ficam no lugar; objetos param no chão";
        let solid = switch(
            ui,
            "Nada atravessa o chão",
            hint,
            &mut self.posing.solid_floor,
        );
        if solid.clicked() {
            self.change_pose(|_| {});
        }
    }

    fn note_tab(&mut self, ui: &mut egui::Ui) {
        let index = self.notes.selected();
        let Some(index) = index.filter(|index| *index < self.studio.notes().len()) else {
            return;
        };
        let mut note = self.studio.notes()[index].clone();
        let change = self.notes.controls(ui, &mut note, &self.scene.camera);
        if note != self.studio.notes()[index] {
            self.resizing.get_or_insert_with(|| self.studio.clone());
            self.studio.notes_mut()[index] = note;
        }
        if let Some(change) = change {
            let before = self.studio.clone();
            self.notes.apply(change, &mut self.studio);
            self.history.record(before, &self.studio);
        }
    }

    fn prop_tab(&mut self, ui: &mut egui::Ui) {
        let Some(index) = self.posing.selected_prop() else {
            return;
        };
        let mut prop = self.studio.props()[index].clone();
        let model = self.posing.models()[index].clone();
        let mut keep_ratio = self.posing.keep_ratio;
        let holder = (self.studio.figures().len() > 1).then(|| {
            let active = self.studio.active_index();
            prop.hold.map_or(active, |hold| hold.figure)
        });
        let camera = &self.scene.camera;
        let change = prop_controls(ui, &mut prop, &model, &mut keep_ratio, camera, holder);
        self.posing.keep_ratio = keep_ratio;
        if prop != self.studio.props()[index] {
            self.resizing.get_or_insert_with(|| self.studio.clone());
            self.studio.props_mut()[index] = prop;
            self.posing.dress(&self.studio);
            self.posing.hold_again(&mut self.studio, index);
            self.posing.settle(&mut self.studio);
        }
        let active = self.studio.active_index();
        match change {
            Some(Change::Rest) => {
                self.change_studio(|posing, studio| posing.rest_on_floor(studio));
            }
            Some(Change::Attach(hand)) => {
                self.change_studio(|posing, studio| posing.attach(studio, index, active, hand));
            }
            Some(Change::AttachBoth) => {
                self.change_studio(|posing, studio| posing.attach_both(studio, index, active));
            }
            Some(Change::Fit) => self.change_studio(|posing, studio| {
                if let Some(hold) = studio.props()[index].hold {
                    posing.fit(studio, index, hold.figure, hold.hand);
                }
            }),
            Some(Change::Release) => {
                self.change_studio(|_, studio| studio.props_mut()[index].hold = None);
            }
            None => {}
        }
        section(ui, "Contato", |ui| {
            self.solid_floor(ui);
            let hint = "O objeto na mão encosta no corpo e o braço cede; os braços não contam";
            let solid = &mut self.posing.solid_body;
            if switch(ui, "Preso não atravessa o corpo", hint, solid).clicked() {
                self.change_pose(|_| {});
            }
        });
    }

    fn grip_controls(&mut self, ui: &mut egui::Ui) {
        let holder = self.posing.selected().map(Bone::holder);
        let (title, hands) = match holder {
            Some(Bone::HandLeft) => ("Muda a mão esquerda", vec![Bone::HandLeft]),
            Some(Bone::HandRight) => ("Muda a mão direita", vec![Bone::HandRight]),
            _ => ("Muda as duas mãos", vec![Bone::HandLeft, Bone::HandRight]),
        };
        ui.weak(title)
            .on_hover_text("Selecione uma mão para mudar só ela");
        let names = ["Aberta", "Relaxada", "Punho", "Apontar", "Segurar"].map(|name| (name, ""));
        if let Some(index) = actions(ui, 3, &names) {
            self.change_pose(|pose| {
                for hand in &hands {
                    Grip::ALL[index].apply(pose, *hand);
                }
            });
        }
    }

    fn proportions(&mut self, ui: &mut egui::Ui) {
        let mut proportions = self.studio.active().proportions;
        let heads = self.posing.body(&self.studio).skeleton.height_in_heads();
        proportion_controls(ui, &mut proportions, heads);
        if proportions != self.studio.active().proportions {
            self.resizing.get_or_insert_with(|| self.studio.clone());
            self.studio.active_mut().set_proportions(proportions);
            self.posing.dress(&self.studio);
            self.posing.settle(&mut self.studio);
        }
    }
}

fn padded<R>(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let margin = Margin::symmetric(PADDING as i8, 5);
    Frame::NONE
        .inner_margin(margin)
        .show(ui, add_contents)
        .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::help::help;
    use crate::ui::overflow;

    #[test]
    fn the_tabs_and_the_help_fit_in_the_side_panel() {
        let mut width = 0.0;
        let extra = overflow(|ui| {
            width = dock::widest_tab(ui, &TABS.map(|(.., name)| name));
            help(ui);
        });
        assert!(extra <= 0.5, "passou {extra} pontos");
        let room = (PANEL_WIDTH + SCROLL_GUTTER) / TABS.len() as f32;
        assert!(width <= room, "uma aba pede {width} de {room} pontos");
    }
}
