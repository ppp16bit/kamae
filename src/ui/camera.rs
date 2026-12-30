use std::f32::consts::{FRAC_PI_2, PI};

use eframe::egui;

use crate::core::camera::{MAX_FOV, MIN_FOV, OrbitCamera};
use crate::core::light::Light;
use crate::ui::kit::{CENTIMETERS, Card, DEGREES, PERCENT, actions, section, slider, switch};
use crate::ui::shortcuts::{Command, Shot};

const SHOTS: [(Shot, &str, &str); 8] = [
    (
        Shot::Everyone,
        "Todos",
        "Mostra todos os manequins e objetos",
    ),
    (Shot::Body, "Corpo", "O manequim escolhido inteiro"),
    (Shot::Head, "Cabeça", ""),
    (Shot::Torso, "Tronco", ""),
    (Shot::HandLeft, "Mão E", "Mão esquerda do manequim"),
    (Shot::HandRight, "Mão D", "Mão direita do manequim"),
    (Shot::FootLeft, "Pé E", "Pé esquerdo do manequim"),
    (Shot::FootRight, "Pé D", "Pé direito do manequim"),
];
const MOMENTS: [(&str, &str, f32, f32); 4] = [
    ("Manhã", "Sol baixo, vindo da esquerda da tela", -70.0, 20.0),
    ("Meio-dia", "Sol no alto, sombra curta", -20.0, 80.0),
    ("Tarde", "Sol baixo, vindo da direita da tela", 65.0, 14.0),
    (
        "Contraluz",
        "Sol atrás, a sombra vem na sua direção",
        155.0,
        30.0,
    ),
];

pub fn camera_controls(
    ui: &mut egui::Ui,
    camera: &mut OrbitCamera,
    standing_height: f32,
) -> Option<Command> {
    let mut command = None;
    section(ui, "Enquadrar", |ui| {
        let names = SHOTS.map(|(_, name, hint)| (name, hint));
        let shot = actions(ui, 4, &names).map(|index| SHOTS[index].0);
        command = shot.map(Command::Frame);
    });
    let mut lens = *camera;
    let changed = camera.fov() != OrbitCamera::default().fov();
    let reset = Card::new("Lente").reset("Volta à abertura padrão", changed);
    let reset = reset.show(ui, |ui| {
        let hint = "Valores altos exageram o escorço; baixos achatam a figura";
        let mut fov = lens.fov();
        if slider(ui, "Abertura", hint, &mut fov, MIN_FOV..=MAX_FOV, &DEGREES).changed() {
            lens.set_fov(fov);
        }
        let hint = "Sobe e desce a câmera; também com as setas ↑ e ↓";
        let height = &mut lens.target.y;
        slider(
            ui,
            "Altura",
            hint,
            height,
            -0.5..=standing_height + 0.5,
            &CENTIMETERS,
        );
    });
    if reset {
        lens.set_fov(OrbitCamera::default().fov());
    }
    *camera = lens;
    command
}

pub fn light_controls(
    ui: &mut egui::Ui,
    light: &mut Light,
    is_shown: &mut bool,
    on_floor: &mut bool,
    camera: &OrbitCamera,
) {
    let normal = Light::default();
    let is_moved =
        (light.yaw, light.elevation, light.fill) != (normal.yaw, normal.elevation, normal.fill);
    let reset = Card::new("Sol").reset("Volta o sol ao lugar padrão", is_moved);
    let reset = reset.show(ui, |ui| {
        let hint = "Arraste a esfera ou a ponta da sombra; não sai na imagem (L)";
        switch(ui, "Mostrar na cena", hint, is_shown);
        let names = MOMENTS.map(|(name, hint, ..)| (name, hint));
        if let Some(index) = actions(ui, 4, &names) {
            let (.., yaw, elevation) = MOMENTS[index];
            light.aim(camera.yaw + yaw.to_radians(), elevation.to_radians());
        }
        let hint = "0° vem da frente do manequim; 180°, de trás";
        slider(ui, "Direção", hint, &mut light.yaw, -PI..=PI, &DEGREES);
        let hint = "Sol baixo alonga a sombra; abaixo de 0° ela some do chão";
        let range = -FRAC_PI_2..=FRAC_PI_2;
        slider(ui, "Altura", hint, &mut light.elevation, range, &DEGREES);
        let hint = "Clareia o lado que o sol não alcança, no estilo Argila";
        slider(ui, "Ambiente", hint, &mut light.fill, 0.0..=2.0, &PERCENT);
    });
    if reset {
        light.aim(normal.yaw, normal.elevation);
        light.fill = normal.fill;
    }
    let is_changed = (light.strength, light.softness) != (normal.strength, normal.softness);
    let reset = Card::new("Sombras").reset("Volta à força e à borda padrão", is_changed);
    let reset = reset.show(ui, |ui| {
        let hint = "Sombra no piso; também sai em Como na tela";
        switch(ui, "No chão", hint, on_floor);
        let hint = "Lado escuro e sombra de um membro no outro, em Argila, Contorno e Construção";
        switch(ui, "No boneco e nos objetos", hint, &mut light.on_body);
        let hint = "O quanto as sombras escurecem";
        slider(ui, "Força", hint, &mut light.strength, 0.0..=1.0, &PERCENT);
        let hint = "0% tem borda nítida; valores altos borram longe do contato";
        slider(ui, "Difusa", hint, &mut light.softness, 0.0..=1.0, &PERCENT);
    });
    if reset {
        light.strength = normal.strength;
        light.softness = normal.softness;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::kit::widest_name;
    use crate::ui::overflow;

    #[test]
    fn the_controls_fit_in_the_side_panel() {
        let (mut camera, mut light) = (OrbitCamera::default(), Light::default());
        light.yaw = -PI;
        let extra = overflow(|ui| {
            camera_controls(ui, &mut camera, 1.8);
            light_controls(ui, &mut light, &mut true, &mut true, &camera);
            for names in [
                SHOTS.map(|shot| shot.1).to_vec(),
                MOMENTS.map(|m| m.0).to_vec(),
            ] {
                assert!(widest_name(ui, &names) <= 58.0);
            }
        });
        assert!(extra <= 0.5, "passou {extra} pontos");
    }
}
