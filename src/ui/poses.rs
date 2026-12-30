use eframe::egui;
use glam::{Quat, Vec2, Vec3};

use crate::core::pose::Pose;
use crate::core::posture::{GROUPS, Posture};
use crate::core::proportions::Proportions;
use crate::core::skeleton::Bone::{self, *};
use crate::core::skeleton::Skeleton;
use crate::mannequin::Body;

const EVERY_GROUP: &str = "Todas";
const COLUMNS: usize = 3;
const DRAWING: f32 = 58.0;
const NAME: f32 = 28.0;
const HEAD_RADIUS: f32 = 0.11;
const TURNS: [&[f32]; GROUPS.len()] = [
    &[25.0],
    &[45.0],
    &[65.0, 15.0, 65.0, 15.0, 65.0, 65.0],
    &[60.0],
    &[50.0],
    &[25.0],
];
const STROKES: [(&[Bone], Option<Bone>); 6] = [
    (
        &[UpperArmLeft, ForearmLeft, HandLeft, MiddleMidLeft],
        Some(UpperArmLeft),
    ),
    (&[ThighLeft, ShinLeft, FootLeft, ToesLeft], Some(ThighLeft)),
    (
        &[UpperArmRight, ForearmRight, HandRight, MiddleMidRight],
        Some(UpperArmRight),
    ),
    (
        &[ThighRight, ShinRight, FootRight, ToesRight],
        Some(ThighRight),
    ),
    (&[UpperArmLeft, Neck, UpperArmRight], None),
    (&[ThighLeft, Pelvis, ThighRight], None),
];
const SPINE: [Bone; 5] = [Pelvis, Waist, Chest, Neck, Head];

struct Stroke {
    points: Vec<Vec2>,
    is_far: bool,
}

pub struct Thumbnail {
    strokes: Vec<Stroke>,
    head: Vec2,
    head_radius: f32,
}

pub struct PosePicker {
    group: Option<usize>,
    thumbnails: Vec<Vec<Thumbnail>>,
}

impl PosePicker {
    pub fn new() -> Self {
        let body = Body::new(&Proportions::default());
        let thumbnails = GROUPS.iter().zip(TURNS).map(|((_, postures), turns)| {
            let views = postures.iter().zip(turns.iter().cycle());
            views
                .map(|(posture, turn)| {
                    let pose = posture.pose(&body.skeleton, &body.ground);
                    Thumbnail::new(&body.skeleton, &pose, *turn)
                })
                .collect()
        });
        Self {
            group: None,
            thumbnails: thumbnails.collect(),
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) -> Option<&'static Posture> {
        let current = self.group.map_or(EVERY_GROUP, |group| GROUPS[group].0);
        egui::ComboBox::from_id_salt("group")
            .selected_text(current)
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.group, None, EVERY_GROUP);
                for (index, (name, _)) in GROUPS.iter().enumerate() {
                    ui.selectable_value(&mut self.group, Some(index), *name);
                }
            });
        let groups = GROUPS.iter().zip(&self.thumbnails).enumerate();
        let cells: Vec<_> = groups
            .filter(|(index, _)| self.group.is_none_or(|group| group == *index))
            .flat_map(|(_, ((_, postures), thumbnails))| postures.iter().zip(thumbnails))
            .collect();
        let mut chosen = None;
        egui::ScrollArea::vertical()
            .id_salt(self.group)
            .auto_shrink(false)
            .show(ui, |ui| {
                for row in cells.chunks(COLUMNS) {
                    ui.columns(COLUMNS, |columns| {
                        for (ui, (posture, thumbnail)) in columns.iter_mut().zip(row) {
                            if thumbnail.show(ui, posture.name).clicked() {
                                chosen = Some(*posture);
                            }
                        }
                    });
                }
            });
        chosen
    }
}

impl Thumbnail {
    pub fn new(skeleton: &Skeleton, pose: &Pose, turn: f32) -> Self {
        let world = skeleton.world_transforms(pose);
        let turn = Quat::from_rotation_y(-turn.to_radians());
        let seen = |bone: Bone| turn * Vec3::from(world[bone.index()].translation);
        let middle = seen(Pelvis).z;
        let flat = |point: Vec3| Vec2::new(point.x, -point.y);
        let head = turn * world[Head.index()].transform_point3(Vec3::Y * HEAD_RADIUS);
        let limbs = STROKES.iter().map(|(bones, start)| Stroke {
            points: bones.iter().map(|bone| flat(seen(*bone))).collect(),
            is_far: start.is_some_and(|start| seen(start).z < middle),
        });
        let spine = Stroke {
            points: SPINE.map(|bone| flat(seen(bone))).to_vec(),
            is_far: false,
        };
        let mut thumbnail = Self {
            strokes: limbs.chain([spine]).collect(),
            head: flat(head),
            head_radius: HEAD_RADIUS,
        };
        thumbnail.fit();
        thumbnail
    }

    fn fit(&mut self) {
        let radius = Vec2::splat(self.head_radius);
        let points = self.strokes.iter().flat_map(|stroke| &stroke.points);
        let (low, high) = points.fold(
            (self.head - radius, self.head + radius),
            |(low, high), point| (low.min(*point), high.max(*point)),
        );
        let scale = 1.0 / (high - low).max_element();
        let center = (low + high) / 2.0;
        for point in self
            .strokes
            .iter_mut()
            .flat_map(|stroke| &mut stroke.points)
        {
            *point = (*point - center) * scale;
        }
        self.head = (self.head - center) * scale;
        self.head_radius *= scale;
    }

    pub fn paint(&self, painter: &egui::Painter, area: egui::Rect, color: egui::Color32) {
        let scale = area.width().min(area.height());
        let place = |point: Vec2| area.center() + egui::vec2(point.x, point.y) * scale;
        for far in [true, false] {
            for stroke in self.strokes.iter().filter(|stroke| stroke.is_far == far) {
                let color = if far {
                    color.gamma_multiply(0.45)
                } else {
                    color
                };
                let points = stroke.points.iter().map(|point| place(*point)).collect();
                painter.line(points, egui::Stroke::new(1.8, color));
            }
        }
        painter.circle_filled(place(self.head), self.head_radius * scale, color);
    }

    fn show(&self, ui: &mut egui::Ui, name: &str) -> egui::Response {
        let size = egui::vec2(ui.available_width(), DRAWING + NAME);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name));
        let style = ui.style().interact(&response);
        let color = style.text_color();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, style.corner_radius, style.weak_bg_fill);
        let area = egui::Rect::from_min_size(rect.min, egui::vec2(size.x, DRAWING)).shrink(5.0);
        self.paint(&painter, area, color);
        let font = egui::FontId::proportional(11.0);
        let mut text = egui::text::LayoutJob::simple(name.to_owned(), font, color, size.x - 4.0);
        text.halign = egui::Align::Center;
        let text = ui.painter().layout_job(text);
        let top = rect.bottom() - NAME + (NAME - 3.0 - text.size().y) / 2.0;
        painter.galley(egui::pos2(rect.center().x, top), text, color);
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{PANEL_WIDTH, overflow};

    #[test]
    fn every_group_fits_in_the_side_panel() {
        for (group, (name, _)) in GROUPS.iter().enumerate() {
            let mut picker = PosePicker::new();
            picker.group = Some(group);
            let extra = overflow(|ui| {
                picker.show(ui);
            });
            assert!(extra <= 0.5, "{name}: passou {extra} pontos");
        }
    }

    #[test]
    fn thumbnails_fill_their_square_without_leaving_it() {
        for thumbnail in PosePicker::new().thumbnails.iter().flatten() {
            let points = thumbnail.strokes.iter().flat_map(|stroke| &stroke.points);
            let reach = points.fold(0.0f32, |reach, point| reach.max(point.abs().max_element()));
            assert!(reach <= 0.501);
            assert!(thumbnail.head.abs().max_element() + thumbnail.head_radius <= 0.501);
        }
    }

    #[test]
    fn clicking_a_thumbnail_chooses_its_pose() {
        let ctx = egui::Context::default();
        let mut picker = PosePicker::new();
        let mut chosen = None;
        let at = egui::pos2(PANEL_WIDTH / 2.0, 60.0);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [
            vec![egui::Event::PointerMoved(at)],
            vec![button(true)],
            vec![button(false)],
        ] {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                ui.set_max_width(PANEL_WIDTH);
                chosen = picker.show(ui).or(chosen);
            });
            output.textures_delta.clear();
        }
        assert_eq!(
            chosen.map(|posture| posture.name),
            Some(GROUPS[0].1[1].name)
        );
    }
}
