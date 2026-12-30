use std::rc::Rc;

use glam::{Affine3A, Quat, Vec2, Vec3};

use crate::core::diagram::InkVertex;
use crate::core::note::{Note, Spot, plate};
use crate::core::picking::Ray;
use crate::lettering::Lettering;

const HALO: f32 = 0.12;
const LINE: f32 = 0.05;
const DOT: f32 = 0.2;
const DOT_SIDES: usize = 24;
const BOLD: f32 = 0.045;
const GAP: f32 = 0.55;
const LIFT: f32 = 0.001;
const OVER_THE_SKIN: f32 = 0.15;
const MOST_LIFT: f32 = 0.3;
const BRIGHT: f32 = 0.35;
const DARK_HALO: Vec3 = Vec3::splat(0.012);

#[derive(Clone, Debug)]
pub struct Placed {
    pub center: Vec3,
    pub rotation: Quat,
    pub half: Vec2,
    pub pin: Option<Vec3>,
    lettering: Rc<Lettering>,
}

#[derive(Default)]
pub struct Letterer {
    known: Vec<(String, Rc<Lettering>)>,
}

impl Letterer {
    pub fn place(&mut self, notes: &[Note], pins: &[Option<Spot>]) -> Vec<Option<Placed>> {
        let mut known: Vec<(String, Rc<Lettering>)> = Vec::new();
        let placed = notes.iter().zip(pins).map(|(note, pin)| {
            let old = known.iter().chain(&self.known);
            let lettering = match old.into_iter().find(|(text, _)| *text == note.text) {
                Some((_, lettering)) => lettering.clone(),
                None => Rc::new(Lettering::new(&note.text)),
            };
            known.push((note.text.clone(), lettering.clone()));
            let (center, rotation) = note.plate(*pin)?;
            Some(Placed {
                center,
                rotation,
                half: (lettering.half + GAP) * note.letter,
                pin: pin.map(|pin| pin.point),
                lettering,
            })
        });
        let placed = placed.collect();
        self.known = known;
        placed
    }
}

impl Placed {
    fn frame(&self) -> Affine3A {
        plate(self.center, self.rotation)
    }

    pub fn corners(&self) -> [Vec3; 4] {
        let frame = self.frame();
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|side| frame.transform_point3((self.half * Vec2::from(side)).extend(0.0)))
    }

    pub fn pick(&self, ray: &Ray) -> Option<Vec3> {
        let point = ray.hit_plane(self.center, self.rotation * Vec3::Z)?;
        let local = self.frame().inverse().transform_point3(point);
        let is_inside = local.truncate().abs().cmple(self.half).all();
        is_inside.then_some(point)
    }

    pub fn leader(&self) -> Option<[Vec3; 2]> {
        let pin = self.pin?;
        let local = self.frame().inverse().transform_point3(pin);
        let away = local.truncate();
        let is_over = away.abs().cmple(self.half).all();
        if is_over && local.z.abs() < self.half.min_element() {
            return None;
        }
        let edge = if is_over {
            Vec2::new(away.x, -self.half.y)
        } else if away.x.abs() > self.half.x {
            Vec2::new(self.half.x * away.x.signum(), 0.0)
        } else {
            Vec2::new(away.x, self.half.y * away.y.signum())
        };
        Some([pin, self.frame().transform_point3(edge.extend(0.0))])
    }

    pub fn ink(&self, note: &Note, eye: Vec3, is_written: bool) -> Vec<InkVertex> {
        let brightness = note.color.element_sum() / 3.0;
        let halo = if brightness < BRIGHT {
            Vec3::ONE
        } else {
            DARK_HALO
        };
        let frame = self.frame();
        let size = note.letter;
        let mut pen = Pen {
            eye,
            lift: 0.0,
            color: halo,
            ink: Vec::new(),
        };
        let layers = [(halo, 0.0, HALO * size), (note.color, LIFT, 0.0)];
        for (color, lift, grown) in layers.into_iter().skip(usize::from(!note.outline)) {
            (pen.color, pen.lift) = (color, lift);
            if let Some([pin, edge]) = self.leader() {
                pen.lift += (OVER_THE_SKIN / eye.distance(pin).max(1e-3)).min(MOST_LIFT);
                pen.line([pin, edge], LINE * size + grown);
                pen.dot(pin, DOT * size + grown);
            }
            if !is_written {
                continue;
            }
            pen.lift = lift;
            let at = |point: Vec2| frame.transform_point3((point * size).extend(0.0));
            let radius = BOLD + grown / size;
            for ends in &self.lettering.outline {
                pen.triangles(&band(*ends, radius).map(at));
            }
            if grown == 0.0 {
                let letters = self.lettering.triangles.iter().copied();
                pen.triangles(&letters.map(at).collect::<Vec<_>>());
            }
        }
        pen.ink
    }
}

const BAND: [usize; 6] = [0, 1, 2, 2, 1, 3];

fn band([from, to]: [Vec2; 2], radius: f32) -> [Vec2; 6] {
    let along = (to - from).normalize_or(Vec2::X) * radius;
    let side = along.perp();
    let (from, to) = (from - along * 0.7, to + along * 0.7);
    let corners = [from + side, from - side, to + side, to - side];
    BAND.map(|corner| corners[corner])
}

struct Pen {
    eye: Vec3,
    lift: f32,
    color: Vec3,
    ink: Vec<InkVertex>,
}

impl Pen {
    fn triangles(&mut self, points: &[Vec3]) {
        let (eye, lift, color) = (self.eye, self.lift, self.color);
        self.ink.extend(points.iter().map(|point| InkVertex {
            position: point.lerp(eye, lift),
            color,
        }));
    }

    fn line(&mut self, [from, to]: [Vec3; 2], radius: f32) {
        let along = to - from;
        let side = |point: Vec3| along.cross(self.eye - point).normalize_or_zero() * radius;
        let (start, end) = (side(from), side(to));
        let corners = [from + start, from - start, to + end, to - end];
        self.triangles(&BAND.map(|corner| corners[corner]));
    }

    fn dot(&mut self, center: Vec3, radius: f32) {
        let toward = (self.eye - center).normalize_or(Vec3::Z);
        let (right, up) = toward.any_orthonormal_pair();
        let edge = |step: usize| {
            let turn = std::f32::consts::TAU * step as f32 / DOT_SIDES as f32;
            center + (right * turn.cos() + up * turn.sin()) * radius
        };
        let slices = (0..DOT_SIDES).flat_map(|step| [center, edge(step), edge(step + 1)]);
        self.triangles(&slices.collect::<Vec<_>>());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::note::{Pin, Place, Thing};

    const EYE: Vec3 = Vec3::new(0.0, 1.0, 4.0);

    fn note(place: Place) -> Note {
        Note {
            text: "peso aqui".to_owned(),
            ..Note::new(place)
        }
    }

    #[test]
    fn only_pinned_notes_have_a_line_and_it_reaches_the_point() {
        let mut letterer = Letterer::default();
        let pin = Pin {
            thing: Thing::Floor,
            point: Vec3::ZERO,
        };
        let spot = Spot {
            point: Vec3::new(-0.3, 0.1, 0.2),
            turn: Quat::IDENTITY,
        };
        for offset in [
            Vec3::new(0.5, 0.2, 0.0),
            Vec3::new(-0.5, 0.0, 0.1),
            Vec3::new(0.0, 0.3, 0.0),
            Vec3::new(0.02, -0.3, -0.2),
            Vec3::new(0.0, 0.0, 0.4),
        ] {
            let notes = [
                note(Place::Pinned { pin, offset }),
                note(Place::World(offset)),
            ];
            let placed = letterer.place(&notes, &[Some(spot), None]);
            let [Some(pinned), Some(free)] = &placed[..] else {
                panic!("as duas aparecem");
            };
            let [start, end] = pinned.leader().unwrap();
            assert_eq!(start, spot.point);
            assert!(end.distance(pinned.center) <= pinned.half.length() + 1e-5);
            assert!(free.leader().is_none());
        }
        let over = note(Place::Pinned {
            pin,
            offset: Vec3::ZERO,
        });
        let placed = letterer.place(std::slice::from_ref(&over), &[Some(spot)]);
        assert!(placed[0].as_ref().unwrap().leader().is_none());
        assert!(letterer.place(&[over], &[None])[0].is_none());
    }

    #[test]
    fn a_turned_note_is_picked_on_its_plate_from_both_sides() {
        let center = Vec3::new(0.4, 1.2, 0.1);
        let mut note = note(Place::World(center));
        note.rotation = Quat::from_rotation_y(1.0);
        let placed = Letterer::default().place(std::slice::from_ref(&note), &[None]);
        let placed = placed[0].as_ref().unwrap();
        let aside = note.rotation * Vec3::X * placed.half.x;
        for side in [1.0, -1.0] {
            let pick = |point: Vec3| {
                let origin = center + note.rotation * Vec3::Z * 3.0 * side;
                let direction = (point - origin).normalize();
                placed.pick(&Ray { origin, direction })
            };
            assert!(pick(center + aside * 0.9).is_some());
            assert!(pick(center + aside * 1.2).is_none());
        }
    }

    #[test]
    fn the_line_comes_over_the_skin_without_moving_on_the_screen() {
        let pin = Pin {
            thing: Thing::Floor,
            point: Vec3::ZERO,
        };
        let (point, turn) = (Vec3::new(0.0, 1.2, 0.1), Quat::IDENTITY);
        let offset = Vec3::new(0.3, 0.1, 0.0);
        let note = note(Place::Pinned { pin, offset });
        let placed =
            Letterer::default().place(std::slice::from_ref(&note), &[Some(Spot { point, turn })]);
        let ink = placed[0].as_ref().unwrap().ink(&note, EYE, false);
        let dot = ink.last().unwrap().position;
        let center = ink[ink.len() - 3].position;
        let toward = (EYE - point).normalize();
        assert!((EYE - center).normalize().distance(toward) < 1e-4);
        assert!((center.distance(point) - OVER_THE_SKIN).abs() < 0.01);
        assert!(dot.distance(center) < 0.01);
    }

    #[test]
    fn the_halo_contrasts_with_the_ink_and_stays_behind_it() {
        let mut letterer = Letterer::default();
        for (color, halo) in [(Vec3::splat(0.01), 1.0), (Vec3::ONE, DARK_HALO.x)] {
            let mut note = note(Place::World(Vec3::Y));
            note.color = color;
            let placed = letterer.place(std::slice::from_ref(&note), &[None]);
            let placed = placed[0].as_ref().unwrap();
            let ink = placed.ink(&note, EYE, true);
            let (first, last) = (ink[0], ink.last().unwrap());
            assert_eq!((first.color.x, last.color), (halo, color));
            assert!(first.position.z.abs() < 1e-6 && last.position.z > 1e-3);
            assert!(placed.ink(&note, EYE, false).is_empty());
            note.outline = false;
            let bare = placed.ink(&note, EYE, true);
            assert!(!bare.is_empty() && bare.len() < ink.len());
            assert!(bare.iter().all(|vertex| vertex.color == color));
        }
    }
}
