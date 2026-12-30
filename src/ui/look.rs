use eframe::egui;
use glam::Vec3;

use crate::core::diagram::{INK, Inks, Look, Style};
use crate::render::{Backdrop, GRAY};
use crate::ui::kit::{Card, PERCENT, TIMES, actions, choices, ink, section, slider, switch};

const STYLES: [(Style, &str, &str); 6] = [
    (Style::Clay, "Argila", "Volume com luz e sombra"),
    (
        Style::Flat,
        "Contorno",
        "Cor chapada, contorno e juntas marcadas",
    ),
    (
        Style::Construction,
        "Construção",
        "Corpo em branco com círculos, eixos e linhas de volume",
    ),
    (
        Style::Atari,
        "Atari",
        "Esboço-guia do mangá: formas simples e transparentes com os eixos",
    ),
    (
        Style::Blocks,
        "Blocos",
        "Blocagem: corpo em caixas, com os planos de luz e as arestas de trás",
    ),
    (
        Style::Silhouette,
        "Silhueta",
        "Preto puro, para testar a leitura da pose",
    ),
];
pub const PENCILS: [(&str, Vec3); 4] = [
    ("Preto", INK),
    ("Vermelho", Vec3::new(0.60, 0.030, 0.050)),
    ("Azul", Vec3::new(0.025, 0.12, 0.62)),
    ("Verde", Vec3::new(0.010, 0.27, 0.11)),
];
const BACKDROPS: [(Backdrop, &str); 4] = [
    (Backdrop::Solid(Vec3::ONE), "Branco"),
    (Backdrop::Solid(GRAY), "Cinza"),
    (Backdrop::Solid(Vec3::splat(0.015)), "Escuro"),
    (Backdrop::Checker, "Xadrez"),
];

pub fn style_choice(ui: &mut egui::Ui, style: &mut Style) {
    let current = STYLES.iter().find(|(choice, ..)| choice == style);
    let list = egui::ComboBox::from_id_salt("style")
        .selected_text(current.map_or("", |(_, name, _)| name))
        .width(104.0)
        .show_ui(ui, |ui| {
            for (choice, name, hint) in STYLES {
                ui.selectable_value(style, choice, name).on_hover_text(hint);
            }
        });
    list.response.on_hover_text("Modo de exibição");
}

pub fn look_controls(
    ui: &mut egui::Ui,
    look: &mut Look,
    own: &mut Option<Inks>,
    figure: Option<usize>,
) {
    section(ui, "Estilo", |ui| {
        if let Some(style) = choices(ui, 3, look.style, &STYLES) {
            look.style = style;
        }
    });
    if matches!(look.style, Style::Clay | Style::Silhouette) {
        return;
    }
    let normal = Look::default();
    let changed = look.thickness != normal.thickness || look.covered != normal.covered;
    let reset = Card::new("Traço").reset("Volta à espessura padrão", changed);
    let reset = reset.show(ui, |ui| {
        let hint = "Espessura das linhas";
        slider(
            ui,
            "Espessura",
            hint,
            &mut look.thickness,
            0.5..=3.0,
            &TIMES,
        );
        if look.style != Style::Flat {
            let hint = "Quanto se vê das linhas que ficam atrás do próprio corpo; 0% esconde";
            slider(
                ui,
                "Encobertas",
                hint,
                &mut look.covered,
                0.0..=1.0,
                &PERCENT,
            );
        }
    });
    if reset {
        look.thickness = normal.thickness;
        look.covered = normal.covered;
    }
    section(ui, "Cores das linhas", |ui| {
        if let Some(figure) = figure {
            let name = format!("Só o Manequim {}", figure + 1);
            let options = [
                (
                    false,
                    "Todos",
                    "Cores usadas por quem não tem cores próprias",
                ),
                (true, name.as_str(), "Este manequim ganha cores só dele"),
            ];
            match choices(ui, 2, own.is_some(), &options) {
                Some(true) => *own = Some(look.inks),
                Some(false) => *own = None,
                None => {}
            }
        }
        let style = look.style;
        let (mut axes, mut volume) = (look.show_axes, look.show_volume);
        ink_controls(
            ui,
            style,
            own.as_mut().unwrap_or(&mut look.inks),
            [&mut axes, &mut volume],
        );
        (look.show_axes, look.show_volume) = (axes, volume);
    });
}

fn ink_controls(ui: &mut egui::Ui, style: Style, inks: &mut Inks, shown: [&mut bool; 2]) {
    let names = PENCILS.map(|(name, _)| (name, "Pinta todas as linhas de uma vez"));
    if let Some(index) = actions(ui, 4, &names) {
        *inks = Inks::all(PENCILS[index].1);
    }
    ink(
        ui,
        "Contorno",
        "Linha em volta do corpo",
        &mut inks.contour,
        None,
    );
    if style == Style::Blocks {
        return;
    }
    ink(
        ui,
        "Juntas",
        "Círculos das articulações",
        &mut inks.joints,
        None,
    );
    let [axes, volume] = shown;
    if style != Style::Flat {
        let hint = "Ombros, linha central, costelas e quadril; no Atari, também os membros";
        ink(ui, "Eixos", hint, &mut inks.axes, Some(axes));
        let hint = "Linhas que acompanham a superfície do corpo";
        ink(ui, "Volume", hint, &mut inks.volume, Some(volume));
    }
}

pub fn ground_controls(ui: &mut egui::Ui, backdrop: &mut Backdrop, grid: &mut bool) {
    section(ui, "Fundo e chão", |ui| {
        let hint = "Fundo da tela; o da imagem fica em Exportar";
        let options = BACKDROPS.map(|(choice, name)| (choice, name, hint));
        if let Some(choice) = choices(ui, 4, *backdrop, &options) {
            *backdrop = choice;
        }
        let hint = "Quadrados de 25 cm; também sai em Como na tela";
        switch(ui, "Grade no chão", hint, grid);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::overflow;

    #[test]
    fn the_choices_fit_in_the_side_panel() {
        let mut look = Look::default();
        for (style, ..) in STYLES {
            look.style = style;
            let extra = overflow(|ui| {
                look_controls(ui, &mut look, &mut Some(Inks::all(INK)), Some(7));
                ground_controls(ui, &mut Backdrop::Checker, &mut true);
            });
            assert!(extra <= 0.5, "passou {extra} pontos");
        }
    }
}
