use std::f32::consts::TAU;
use std::rc::Rc;

use eframe::egui::{self, Color32, Pos2, Rect, Stroke};
use glam::{Affine3A, Quat, Vec3};

use crate::core::collide::{Barriers, Earlier, Held, Holder, TOUCHING, depth, find_room, keep_out};
use crate::core::figure::Figure;
use crate::core::gesture::{Gesture, Hit, turn_axes};
use crate::core::hold::{Hold, close_around, fits_in_a_fist, is_at_hand, longest_axis};
use crate::core::ik::{Limb, Reach};
use crate::core::note::{Pin, Spot, Thing};
use crate::core::pair::{is_stick, join, pair, slid};
use crate::core::picking::Ray;
use crate::core::pose::Pose;
use crate::core::prop::Prop;
use crate::core::prop_gesture::PropGesture;
use crate::core::skeleton::{Bone, Skeleton};
use crate::core::studio::Studio;
use crate::mannequin::{self, Body};
use crate::render::{Actor, Item};
use crate::shapes::Model;
use crate::ui::ring::{Ring, RingGrab, ring_at, rings_around};
use crate::ui::viewport::{Projection, wants_to_pan};

const HANDLE_GAP: f32 = 34.0;
const HANDLE_RADIUS: f32 = 6.0;
const HANDLE_GRAB: f32 = 13.0;
const PART_TOLERANCE: f32 = 7.0;
const FINE_PART: f32 = 14.0;
const FINGER: f32 = 0.017;
pub const PUSH_PER_POINT: f32 = 0.0015;
pub const AXIS_COLORS: [Color32; 3] = [
    Color32::from_rgb(232, 96, 84),
    Color32::from_rgb(120, 200, 92),
    Color32::from_rgb(92, 148, 240),
];
const DISC_RADIUS: f32 = 0.3;
const DISC_STEPS: usize = 48;
const DISC_MARGIN: f32 = 0.08;
const STRETCH_GAP: f32 = 16.0;
const STRETCH_SIZE: f32 = 9.0;
const STRETCH_GRAB: f32 = 11.0;
const TOWARD_THE_EYE: f32 = 0.95;
const NUMBER_HEIGHT: f32 = 0.30;
const NOTED_FLOOR: f32 = 1.2;
const HANDLE_COLOR: Color32 = Color32::from_rgb(250, 190, 70);

pub struct Posing {
    bodies: Vec<Rc<Body>>,
    models: Vec<Rc<Model>>,
    pub pin_feet: bool,
    pub solid_floor: bool,
    pub solid_body: bool,
    pub keep_ratio: bool,
    selected: Option<Bone>,
    selected_prop: Option<usize>,
    hovered: Option<Target>,
    pressed: Option<Target>,
    active: Option<Active>,
}

struct Active {
    motion: Motion,
    before: Studio,
}

enum Motion {
    Pose(Box<Gesture>),
    Prop(usize, Box<PropGesture>),
    Grip(usize, f32),
}

#[derive(Clone, Copy, Debug)]
enum Target {
    Part {
        figure: usize,
        hit: Hit,
    },
    Ring {
        index: usize,
        axis: Vec3,
        point: Vec3,
    },
    Handle(Limb),
    Disc(Vec3),
    Prop {
        index: usize,
        point: Vec3,
    },
    Stretch(usize),
}

struct Disc {
    center: Vec3,
    radius: f32,
}

impl Posing {
    pub fn new(studio: &Studio) -> Self {
        let mut posing = Self {
            bodies: Vec::new(),
            models: Vec::new(),
            pin_feet: false,
            solid_floor: true,
            solid_body: true,
            keep_ratio: false,
            selected: None,
            selected_prop: None,
            hovered: None,
            pressed: None,
            active: None,
        };
        posing.dress(studio);
        posing
    }

    pub fn dress(&mut self, studio: &Studio) {
        let mut bodies: Vec<Rc<Body>> = Vec::new();
        for figure in studio.figures() {
            let known = bodies
                .iter()
                .chain(&self.bodies)
                .find(|body| body.proportions == figure.proportions);
            let body = match known {
                Some(body) => body.clone(),
                None => Rc::new(Body::new(&figure.proportions)),
            };
            bodies.push(body);
        }
        self.bodies = bodies;
        let mut models: Vec<Rc<Model>> = Vec::new();
        for (index, prop) in studio.props().iter().enumerate() {
            let same = self.models.get(index).filter(|model| model.fits(prop));
            let mut known = same.into_iter().chain(&models).chain(&self.models);
            let model = match known.find(|model| model.fits(prop)) {
                Some(model) => model.clone(),
                None => Rc::new(Model::new(prop)),
            };
            models.push(model);
        }
        self.models = models;
        let count = self.models.len();
        self.selected_prop = self.selected_prop.filter(|index| *index < count);
    }

    pub fn settle(&self, studio: &mut Studio) {
        if self.solid_floor {
            for (body, figure) in self.bodies.iter().zip(studio.figures_mut()) {
                body.ground.raise(&body.skeleton, &mut figure.pose);
            }
            let props = self.models.iter().zip(studio.props_mut());
            for (model, prop) in props.filter(|(_, prop)| prop.hold.is_none()) {
                prop.position.y += (-model.lowest(prop)).max(0.0);
            }
        }
        self.make_room(studio);
    }

    fn carry(&self, studio: &mut Studio, earlier: &Studio) -> bool {
        self.follow(studio);
        let mut is_clear = true;
        self.each_held(studio, |held, holder, pose, prop, index| {
            join(holder.skeleton, pose, held.hold, prop, held.half);
            let figure = held.hold.figure;
            let earlier = Earlier {
                pose: &earlier.figures()[figure].pose,
                place: earlier.props()[index].place(),
            };
            is_clear &= keep_out(holder, pose, held, prop, self.barriers(), Some(&earlier));
        });
        is_clear
    }

    fn make_room(&self, studio: &mut Studio) {
        self.follow(studio);
        self.each_held(studio, |held, holder, pose, prop, _| {
            find_room(holder, pose, held, prop, self.barriers());
        });
    }

    fn is_clear(&self, studio: &Studio) -> bool {
        let mut is_clear = true;
        self.each_held(&mut studio.clone(), |held, holder, pose, prop, _| {
            is_clear &= depth(holder, pose, held, prop, self.barriers()) <= TOUCHING;
        });
        is_clear
    }

    fn barriers(&self) -> Barriers {
        Barriers {
            floor: self.solid_floor,
            body: self.solid_body,
        }
    }

    fn each_held(
        &self,
        studio: &mut Studio,
        mut change: impl FnMut(&Held, &Holder, &mut Pose, &mut Prop, usize),
    ) {
        let mut changed = false;
        for index in 0..studio.props().len() {
            let mut prop = studio.props()[index].clone();
            let Some(hold) = prop.hold else {
                continue;
            };
            let model = &self.models[index];
            let held = Held {
                hold: &hold,
                pieces: &model.pieces,
                half: model.half,
            };
            let body = &self.bodies[hold.figure];
            let holder = Holder {
                skeleton: &body.skeleton,
                outline: &body.ground,
            };
            let pose = &mut studio.figures_mut()[hold.figure].pose;
            change(&held, &holder, pose, &mut prop, index);
            studio.props_mut()[index] = prop;
            changed = true;
        }
        if changed {
            self.follow(studio);
        }
    }

    fn follow(&self, studio: &mut Studio) {
        for index in 0..studio.props().len() {
            if let Some(hold) = studio.props()[index].hold {
                let world = self.world(studio, hold.figure);
                hold.carry(&world, &mut studio.props_mut()[index]);
            }
        }
    }

    pub fn hold_again(&self, studio: &mut Studio, index: usize) {
        let prop = &studio.props()[index];
        if let Some(hold) = prop.hold {
            let world = self.world(studio, hold.figure);
            studio.props_mut()[index].hold = Some(hold.renewed(&world, prop));
        }
    }

    pub fn attach_both(&self, studio: &mut Studio, index: usize, figure: usize) {
        let held = studio.props()[index].hold;
        if held.is_none_or(|hold| hold.figure != figure) {
            let world = self.world(studio, figure);
            let place = studio.props()[index].position;
            let away = |hand: Bone| Vec3::from(world[hand.index()].translation).distance(place);
            let hand = if away(Bone::HandLeft) < away(Bone::HandRight) {
                Bone::HandLeft
            } else {
                Bone::HandRight
            };
            self.attach(studio, index, figure, hand);
        }
        self.pair(studio, index);
    }

    fn pair(&self, studio: &mut Studio, index: usize) {
        let mut prop = studio.props()[index].clone();
        let Some(hold) = prop.hold else {
            return;
        };
        for prop in studio.props_mut() {
            if let Some(held) = &mut prop.hold
                && held.figure == hold.figure
            {
                held.other = None;
            }
        }
        let half = self.models[index].half;
        let skeleton = &self.bodies[hold.figure].skeleton;
        let pose = &mut studio.figures_mut()[hold.figure].pose;
        if fits_in_a_fist(half) {
            close_around(skeleton, pose, hold.hand.counterpart(), half);
        }
        prop.hold = Some(pair(skeleton, pose, hold, &mut prop, half));
        studio.props_mut()[index] = prop;
        self.settle(studio);
    }

    pub fn attach(&self, studio: &mut Studio, index: usize, figure: usize, hand: Bone) {
        let half = self.models[index].half;
        let skeleton = &self.bodies[figure].skeleton;
        let world = self.world(studio, figure);
        let prop = &studio.props()[index];
        if is_at_hand(skeleton, &world, hand, prop, half) {
            let hold = Hold::keeping(figure, hand, &world, prop);
            studio.props_mut()[index].hold = Some(hold);
        } else {
            self.fit(studio, index, figure, hand);
        }
    }

    pub fn fit(&self, studio: &mut Studio, index: usize, figure: usize, hand: Bone) {
        let half = self.models[index].half;
        let held = studio.props()[index].hold;
        let was_paired = held.is_some_and(|held| held.hand == hand && held.other.is_some());
        if fits_in_a_fist(half) {
            let pose = &mut studio.figures_mut()[figure].pose;
            close_around(&self.bodies[figure].skeleton, pose, hand, half);
        }
        let hold = Hold::fitting(figure, hand, &self.bodies[figure].skeleton, half);
        studio.props_mut()[index].hold = Some(hold);
        self.settle(studio);
        if was_paired {
            self.pair(studio, index);
        }
    }

    fn world(&self, studio: &Studio, figure: usize) -> [Affine3A; Bone::COUNT] {
        let pose = &studio.figures()[figure].pose;
        self.bodies[figure].skeleton.world_transforms(pose)
    }

    pub fn rest_on_floor(&self, studio: &mut Studio) {
        if let Some(index) = self.selected_prop {
            let prop = &mut studio.props_mut()[index];
            prop.position.y -= self.models[index].lowest(prop);
            self.hold_again(studio, index);
            return;
        }
        let body = &self.bodies[studio.active_index()];
        let pose = &mut studio.active_mut().pose;
        body.ground.rest(&body.skeleton, pose);
        self.make_room(studio);
    }

    pub fn bodies(&self) -> &[Rc<Body>] {
        &self.bodies
    }

    pub fn body(&self, studio: &Studio) -> &Body {
        &self.bodies[studio.active_index()]
    }

    fn active<'a>(&'a self, studio: &'a Studio) -> (&'a Skeleton, &'a Pose) {
        (&self.body(studio).skeleton, &studio.active().pose)
    }

    pub fn selected(&self) -> Option<Bone> {
        self.selected
    }

    pub fn deselect(&mut self) {
        self.selected = None;
        self.selected_prop = None;
    }

    pub fn models(&self) -> &[Rc<Model>] {
        &self.models
    }

    pub fn selected_prop(&self) -> Option<usize> {
        self.selected_prop
    }

    pub fn select_prop(&mut self, index: usize) {
        self.selected = None;
        self.selected_prop = Some(index);
    }

    fn chosen_prop<'a>(&'a self, studio: &'a Studio) -> Option<(&'a Prop, &'a Model)> {
        let index = self.selected_prop?;
        Some((studio.props().get(index)?, self.models.get(index)?))
    }

    pub fn items(&self, studio: &Studio) -> Vec<Item> {
        let hovered = match self.hovered {
            Some(Target::Prop { index, .. }) => Some(index),
            _ => None,
        };
        let props = self.models.iter().zip(studio.props()).enumerate();
        props
            .map(|(index, (model, prop))| Item {
                place: prop.place(),
                color: prop.color,
                radius: model.radius,
                selected: self.selected_prop == Some(index),
                hovered: hovered == Some(index),
            })
            .collect()
    }

    pub fn pinned(&self, studio: &Studio, pin: Pin) -> Option<Spot> {
        let on = |place: Affine3A, point: Vec3| Spot {
            point: place.transform_point3(point),
            turn: Quat::from_mat3a(&place.matrix3).normalize(),
        };
        match pin.thing {
            Thing::Floor => Some(on(Affine3A::IDENTITY, pin.point)),
            Thing::Body { figure, bone } => {
                let is_known = figure < self.bodies.len().min(studio.figures().len());
                is_known.then(|| {
                    let place = self.world(studio, figure)[bone.index()];
                    on(place, pin.point)
                })
            }
            Thing::Prop(index) => {
                let prop = studio.props().get(index)?;
                Some(on(prop.place(), pin.point * prop.scale()))
            }
        }
    }

    pub fn touch(
        &self,
        view: Projection,
        studio: &Studio,
        position: Pos2,
        has_floor: bool,
    ) -> Option<(Pin, Vec3)> {
        let ray = view.ray(position);
        let figures = self.bodies.iter().zip(studio.figures()).enumerate();
        let bodies = figures.filter_map(|(figure, (body, _))| {
            let world = self.world(studio, figure);
            let hit = mannequin::pick(&body.parts, &world, &ray)?;
            let bone = hit.bone;
            let point = world[bone.index()].inverse().transform_point3(hit.point);
            let thing = Thing::Body { figure, bone };
            Some((Pin { thing, point }, hit.point))
        });
        let props = self.models.iter().zip(studio.props()).enumerate();
        let props = props.filter_map(|(index, (model, prop))| {
            let hit = model.pick(prop, &ray)?;
            let point = prop.place().inverse().transform_point3(hit) / prop.scale();
            let thing = Thing::Prop(index);
            Some((Pin { thing, point }, hit))
        });
        let away = |point: Vec3| point.distance_squared(ray.origin);
        let nearest = bodies
            .chain(props)
            .min_by(|(_, a), (_, b)| away(*a).total_cmp(&away(*b)));
        nearest.or_else(|| {
            let point = ray.hit_plane(Vec3::ZERO, Vec3::Y).filter(|_| has_floor)?;
            let figures = studio.figures().iter();
            let mut places = figures
                .map(|figure| figure.pose.root_position)
                .chain(studio.props().iter().map(|prop| prop.position));
            let is_near = places.any(|place| place.with_y(0.0).distance(point) < NOTED_FLOOR);
            let thing = Thing::Floor;
            is_near.then_some((Pin { thing, point }, point))
        })
    }

    pub fn prop_points(&self, studio: &Studio, index: usize) -> Vec<Vec3> {
        self.models[index].points(&studio.props()[index]).collect()
    }

    pub fn actors(&self, studio: &Studio) -> Vec<Actor> {
        let hovered = match self.hovered {
            Some(Target::Part { figure, hit }) => Some((figure, hit.bone)),
            _ => None,
        };
        let figures = self.bodies.iter().zip(studio.figures()).enumerate();
        figures
            .map(|(index, (body, figure))| Actor {
                bones: body.skeleton.world_transforms(&figure.pose),
                guides: body.skeleton.guides(),
                forms: body.forms.clone(),
                inks: figure.inks,
                selected: self.selected.filter(|_| index == studio.active_index()),
                hovered: hovered.and_then(|(figure, bone)| (figure == index).then_some(bone)),
            })
            .collect()
    }

    fn points(figure: &Figure, body: &Body, bones: &[Bone]) -> Vec<Vec3> {
        let world = body.skeleton.world_transforms(&figure.pose);
        body.parts
            .iter()
            .filter(|part| bones.contains(&part.bone))
            .flat_map(|part| {
                let place = world[part.bone.index()];
                let vertices = part.mesh.vertices.iter();
                vertices.map(move |vertex| place.transform_point3(vertex.position))
            })
            .collect()
    }

    pub fn active_points(&self, studio: &Studio, bones: &[Bone]) -> Vec<Vec3> {
        Self::points(studio.active(), self.body(studio), bones)
    }

    pub fn all_points(&self, studio: &Studio) -> Vec<Vec3> {
        let figures = self.bodies.iter().zip(studio.figures());
        let props = self.models.iter().zip(studio.props());
        figures
            .flat_map(|(body, figure)| Self::points(figure, body, &Bone::ALL))
            .chain(props.flat_map(|(model, prop)| model.points(prop)))
            .collect()
    }

    pub fn is_busy(&self) -> bool {
        self.pressed.is_some()
    }

    pub fn look_away(&mut self) {
        self.hovered = None;
    }

    pub fn interact(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        view: Projection,
        studio: &mut Studio,
    ) -> Option<Studio> {
        let (pointer, pressed, down, escape, scroll) = ui.input(|input| {
            (
                input.pointer.latest_pos(),
                input.pointer.primary_pressed(),
                input.pointer.primary_down(),
                input.key_pressed(egui::Key::Escape),
                input.smooth_scroll_delta().y,
            )
        });

        if escape {
            self.pressed = None;
            match self.active.take() {
                Some(active) => {
                    *studio = active.before;
                    self.dress(studio);
                }
                None => self.deselect(),
            }
        }

        let over = response.contains_pointer() && !wants_to_pan(ui);
        let other_drag = response.dragged() && !response.dragged_by(egui::PointerButton::Primary);
        if self.pressed.is_none() {
            self.hovered = pointer
                .filter(|_| over && !other_drag && (!down || pressed))
                .and_then(|position| self.target_at(view, studio, position));
            if pressed && over && !escape {
                self.pressed = self.hovered;
                match self.pressed {
                    Some(Target::Part { figure, hit }) => {
                        studio.activate(figure);
                        self.deselect();
                        self.selected = Some(hit.bone);
                    }
                    Some(Target::Prop { index, .. }) => {
                        self.select_prop(index);
                        if let Some(hold) = studio.props()[index].hold {
                            studio.activate(hold.figure);
                        }
                    }
                    _ => {}
                }
            }
        }
        if self.pressed.is_none() && response.clicked() && self.hovered.is_none() {
            self.deselect();
        }

        if let (Some(target), Some(position)) = (self.pressed, pointer)
            && down
        {
            if self.active.is_none() && response.dragged_by(egui::PointerButton::Primary) {
                self.active = Some(Active {
                    motion: self.begin(target, view, studio, &view.ray(position)),
                    before: studio.clone(),
                });
            }
            if let Some(active) = &mut self.active {
                let push = scroll * PUSH_PER_POINT;
                let ray = view.ray(position);
                let earlier = studio.clone();
                match &mut active.motion {
                    Motion::Pose(gesture) => {
                        gesture.push(push);
                        let body = &self.bodies[studio.active_index()];
                        let ground = self.solid_floor.then_some(&body.ground);
                        let pose = &mut studio.active_mut().pose;
                        let still = gesture.update(&body.skeleton, pose, &ray, ground);
                        if let Some(bone) = gesture.ring_bone() {
                            self.turn_other(studio, bone);
                        }
                        self.advance(studio, &earlier);
                        if !still && !earlier.active().pose.is_near(&studio.active().pose) {
                            ui.ctx().request_repaint();
                        }
                    }
                    Motion::Prop(index, gesture) => {
                        gesture.push(push);
                        let index = *index;
                        let model = self.models[index].clone();
                        let lowest = |prop: &Prop| model.lowest(prop);
                        let is_loose = studio.props()[index].hold.is_none();
                        let floor = (self.solid_floor && is_loose)
                            .then_some(&lowest as &dyn Fn(&Prop) -> f32);
                        gesture.update(&mut studio.props_mut()[index], &ray, floor);
                        self.hold_again(studio, index);
                        self.dress(studio);
                        self.advance(studio, &earlier);
                    }
                    Motion::Grip(index, from) => {
                        let (index, from) = (*index, *from);
                        if let Some(along) = self.along(studio, index, &ray) {
                            self.slide_other(studio, index, along - from);
                            self.advance(studio, &earlier);
                        }
                    }
                }
            }
        }

        if !down {
            self.pressed = None;
            return self.active.take().map(|active| active.before);
        }
        None
    }

    fn advance(&mut self, studio: &mut Studio, earlier: &Studio) {
        if !self.carry(studio, earlier) && self.is_clear(earlier) {
            *studio = earlier.clone();
            self.dress(studio);
        }
    }

    fn along(&self, studio: &Studio, index: usize, ray: &Ray) -> Option<f32> {
        let prop = &studio.props()[index];
        let long = longest_axis(self.models[index].half);
        ray.nearest_along(prop.position, prop.direction(long))
    }

    fn slide_other(&self, studio: &mut Studio, index: usize, along: f32) {
        let prop = &studio.props()[index];
        if let Some(hold) = prop.hold {
            let world = self.world(studio, hold.figure);
            let skeleton = &self.bodies[hold.figure].skeleton;
            let hold = slid(
                &hold,
                &world,
                skeleton,
                prop,
                self.models[index].half,
                along,
            );
            studio.props_mut()[index].hold = Some(hold);
        }
    }

    fn turn_other(&self, studio: &mut Studio, bone: Bone) {
        if let Some(index) = self.paired_with(studio, bone) {
            self.follow(studio);
            let world = self.world(studio, studio.active_index());
            let prop = &mut studio.props_mut()[index];
            prop.hold = prop.hold.map(|hold| hold.turned_other(&world, prop));
        }
    }

    fn paired_with(&self, studio: &Studio, bone: Bone) -> Option<usize> {
        studio.props().iter().position(|prop| {
            prop.hold.is_some_and(|hold| {
                hold.figure == studio.active_index()
                    && hold.other.is_some()
                    && hold.hand.counterpart() == bone
            })
        })
    }

    fn begin(&self, target: Target, view: Projection, studio: &Studio, ray: &Ray) -> Motion {
        let forward = view.camera.forward();
        if let Target::Part { hit, .. } = target
            && let Some(index) = self.paired_with(studio, hit.bone)
            && let Some(hold) = studio.props()[index].hold
            && let Some(grasp) = hold.other
        {
            let half = self.models[index].half;
            if is_stick(half) {
                let start = grasp.point[longest_axis(half)];
                let from = self.along(studio, index, ray).unwrap_or(start) - start;
                return Motion::Grip(index, from);
            }
            let (skeleton, pose) = self.active(studio);
            let gesture = Gesture::drag_hand_by(skeleton, pose, hold.hand, hit.point, forward);
            return Motion::Pose(Box::new(gesture));
        }
        if let Some(index) = self.selected_prop
            && let Some((prop, model)) = self.chosen_prop(studio)
        {
            if let (Target::Prop { point, .. }, Some(hold)) = (target, prop.hold) {
                let (skeleton, pose) = self.active(studio);
                let gesture = Gesture::drag_hand_by(skeleton, pose, hold.hand, point, forward);
                return Motion::Pose(Box::new(gesture));
            }
            let gesture = match target {
                Target::Prop { point, .. } => Some(PropGesture::drag(prop, point, forward)),
                Target::Ring { axis, point, .. } => {
                    Some(PropGesture::turn(prop, axis, point, forward))
                }
                Target::Disc(point) => Some(PropGesture::slide(prop, point)),
                Target::Stretch(axis) => {
                    let extent = model.half * 2.0;
                    Some(PropGesture::stretch(prop, axis, extent, self.keep_ratio))
                }
                Target::Part { .. } | Target::Handle(_) => None,
            };
            if let Some(gesture) = gesture {
                return Motion::Prop(index, Box::new(gesture));
            }
        }
        Motion::Pose(Box::new(self.begin_pose(target, view, studio)))
    }

    fn begin_pose(&self, target: Target, view: Projection, studio: &Studio) -> Gesture {
        let (skeleton, pose) = self.active(studio);
        let forward = view.camera.forward();
        match target {
            Target::Part { hit, .. } => {
                Gesture::drag_part(skeleton, pose, hit, forward, self.pin_feet)
            }
            Target::Ring { axis, point, .. } => Gesture::turn_ring(
                skeleton,
                pose,
                self.selected.unwrap_or(Bone::Pelvis),
                axis,
                point,
                forward,
                self.pin_feet,
            ),
            Target::Handle(limb) => {
                let gap = self.handle(view, studio, limb).1;
                Gesture::swivel(skeleton, pose, limb, gap)
            }
            Target::Disc(point) | Target::Prop { point, .. } => Gesture::slide(pose, point),
            Target::Stretch(_) => Gesture::slide(pose, pose.root_position),
        }
    }

    fn target_at(&self, view: Projection, studio: &Studio, position: Pos2) -> Option<Target> {
        if let Some(limb) = self.selected.and_then(Limb::containing)
            && let Some(handle) = view.position(self.handle(view, studio, limb).0)
            && handle.distance(position) < HANDLE_GRAB
        {
            return Some(Target::Handle(limb));
        }
        let stretch = self.stretch_handles(view, studio).into_iter();
        let stretch = stretch.map(|(axis, _, handle)| (axis, handle.distance(position)));
        if let Some((axis, distance)) = stretch.min_by(|a, b| a.1.total_cmp(&b.1))
            && distance < STRETCH_GRAB
        {
            return Some(Target::Stretch(axis));
        }

        if let Some(grab) = ring_at(&self.rings(view, studio), view, position) {
            let RingGrab { index, axis, point } = grab;
            return Some(Target::Ring { index, axis, point });
        }

        let figures = self.bodies.iter().zip(studio.figures());
        let figures: Vec<_> = figures
            .map(|(body, figure)| (body, body.skeleton.world_transforms(&figure.pose)))
            .collect();
        let pick = |offset: egui::Vec2| {
            let ray = view.ray(position + offset);
            let hits = figures
                .iter()
                .enumerate()
                .filter_map(|(index, (body, world))| {
                    Some((index, mannequin::pick(&body.parts, world, &ray)?))
                });
            let away = |hit: &Hit| hit.point.distance_squared(ray.origin);
            let part = hits.min_by(|(_, a), (_, b)| away(a).total_cmp(&away(b)));
            let props = self.models.iter().zip(studio.props()).enumerate();
            let prop = props
                .filter_map(|(index, (model, prop))| Some((index, model.pick(prop, &ray)?)))
                .min_by(|(_, a), (_, b)| {
                    let away = |point: &Vec3| point.distance_squared(ray.origin);
                    away(a).total_cmp(&away(b))
                });
            if let Some((index, point)) = prop
                && part
                    .as_ref()
                    .is_none_or(|(_, hit)| point.distance_squared(ray.origin) < away(hit))
            {
                return Some(Target::Prop { index, point });
            }
            let (figure, hit) = part?;
            let too_small = view.world_size(FINE_PART, hit.point) > FINGER;
            let bone = if too_small {
                hit.bone.holder()
            } else {
                hit.bone
            };
            Some(Target::Part {
                figure,
                hit: Hit { bone, ..hit },
            })
        };
        let around = |step: u8| egui::Vec2::angled(TAU * f32::from(step) / 8.0) * PART_TOLERANCE;
        pick(egui::Vec2::ZERO)
            .or_else(|| (0..8).find_map(|step| pick(around(step))))
            .or_else(|| {
                let Disc { center, radius } = self.disc(studio)?;
                let point = view.ray(position).hit_plane(center, Vec3::Y)?;
                (point.distance(center) < radius).then_some(Target::Disc(point))
            })
    }

    fn handle(&self, view: Projection, studio: &Studio, limb: Limb) -> (Vec3, f32) {
        let (skeleton, pose) = self.active(studio);
        let reach = Reach::new(skeleton, pose, limb);
        let elbow = reach.elbow_handle(0.0, 0.0);
        let gap = view.world_size(HANDLE_GAP, elbow) + 0.05;
        (reach.elbow_handle(0.0, gap), gap)
    }

    fn disc(&self, studio: &Studio) -> Option<Disc> {
        if let Some((prop, model)) = self.chosen_prop(studio) {
            if prop.hold.is_some() {
                return None;
            }
            let turned = [0, 1, 2].map(|axis| prop.direction(axis) * model.half[axis]);
            let reach: Vec3 = turned.map(Vec3::abs).into_iter().sum();
            return Some(Disc {
                center: prop.position.with_y(0.0),
                radius: (reach.x.max(reach.z) + DISC_MARGIN).max(DISC_RADIUS),
            });
        }
        let place = studio.active().pose.root_position;
        (studio.figures().len() > 1).then(|| Disc {
            center: place.with_y(0.0),
            radius: DISC_RADIUS,
        })
    }

    fn stretch_handles(&self, view: Projection, studio: &Studio) -> Vec<(usize, Pos2, Pos2)> {
        let Some((prop, model)) = self.chosen_prop(studio) else {
            return Vec::new();
        };
        let forward = view.camera.forward();
        (0..3)
            .filter_map(|axis| {
                let direction = prop.direction(axis);
                if direction.dot(forward).abs() > TOWARD_THE_EYE {
                    return None;
                }
                let face = prop.position + direction * model.half[axis];
                let (from, ahead) = (
                    view.position(face)?,
                    view.position(face + direction * 0.01)?,
                );
                Some((axis, from, from + (ahead - from).normalized() * STRETCH_GAP))
            })
            .collect()
    }

    fn pivot(&self, studio: &Studio) -> Option<(Vec3, [Option<Vec3>; 3])> {
        if let Some((prop, _)) = self.chosen_prop(studio) {
            return Some((
                prop.position,
                [0, 1, 2].map(|axis| Some(prop.direction(axis))),
            ));
        }
        let bone = self.selected?;
        let (skeleton, pose) = self.active(studio);
        let place = skeleton.world_transforms(pose)[bone.index()];
        Some((place.translation.into(), turn_axes(skeleton, pose, bone)))
    }

    fn rings(&self, view: Projection, studio: &Studio) -> Vec<Ring> {
        let pivot = self.pivot(studio);
        pivot.map_or_else(Vec::new, |(center, axes)| {
            rings_around(view, center, axes, 0.0)
        })
    }

    pub fn paint(&self, painter: &egui::Painter, view: Projection, studio: &Studio) {
        self.paint_disc(painter, view, studio);
        self.paint_numbers(painter, view, studio);
        let dragging = self.active.as_ref().and(self.pressed);

        if let Some(limb) = self.selected.and_then(Limb::containing)
            && !matches!(dragging, Some(Target::Ring { .. }))
        {
            self.paint_handle(painter, view, studio, limb);
        }

        self.paint_stretch(painter, view, studio, dragging);
        let engaged = match self.pressed.or(self.hovered) {
            Some(Target::Ring { index, .. }) => Some(index),
            _ => None,
        };
        for ring in self.rings(view, studio) {
            let visible = match dragging {
                None => true,
                Some(Target::Ring { index, .. }) => index == ring.index,
                Some(_) => false,
            };
            if !visible {
                continue;
            }
            let is_engaged = engaged == Some(ring.index);
            ring.paint(painter, view, AXIS_COLORS[ring.index], is_engaged);
        }
    }

    fn paint_stretch(
        &self,
        painter: &egui::Painter,
        view: Projection,
        studio: &Studio,
        dragging: Option<Target>,
    ) {
        for (axis, from, handle) in self.stretch_handles(view, studio) {
            let is_shown = match dragging {
                None => true,
                Some(Target::Stretch(held)) => held == axis || self.keep_ratio,
                Some(_) => false,
            };
            if !is_shown {
                continue;
            }
            let engaged = matches!(
                self.pressed.or(self.hovered),
                Some(Target::Stretch(held)) if held == axis
            );
            let size = STRETCH_SIZE + if engaged { 4.0 } else { 0.0 };
            let color = AXIS_COLORS[axis];
            painter.line_segment([from, handle], Stroke::new(1.5, color));
            painter.rect(
                Rect::from_center_size(handle, egui::Vec2::splat(size)),
                1.0,
                color,
                Stroke::new(1.0, Color32::from_black_alpha(160)),
                egui::StrokeKind::Outside,
            );
        }
    }

    fn paint_disc(&self, painter: &egui::Painter, view: Projection, studio: &Studio) {
        let disc = self.disc(studio).filter(|_| view.camera.eye().y > 0.0);
        let Some(Disc { center, radius }) = disc else {
            return;
        };
        let edge = (0..DISC_STEPS).map(|step| {
            let (sin, cos) = (TAU * step as f32 / DISC_STEPS as f32).sin_cos();
            view.position(center + Vec3::new(cos, 0.0, sin) * radius)
        });
        let Some(edge) = edge.collect::<Option<Vec<Pos2>>>() else {
            return;
        };
        let engaged = matches!(self.pressed.or(self.hovered), Some(Target::Disc(_)));
        let (width, fill) = if engaged { (3.0, 0.25) } else { (1.5, 0.08) };
        painter.add(egui::Shape::convex_polygon(
            edge,
            HANDLE_COLOR.gamma_multiply(fill),
            Stroke::new(width, HANDLE_COLOR),
        ));
    }

    fn paint_numbers(&self, painter: &egui::Painter, view: Projection, studio: &Studio) {
        if studio.figures().len() < 2 {
            return;
        }
        for (index, (body, figure)) in self.bodies.iter().zip(studio.figures()).enumerate() {
            let head = body.skeleton.world_transforms(&figure.pose)[Bone::Head.index()];
            let above = Vec3::from(head.translation) + Vec3::Y * NUMBER_HEIGHT;
            let Some(position) = view.position(above) else {
                continue;
            };
            let color = if index == studio.active_index() {
                HANDLE_COLOR
            } else {
                Color32::from_white_alpha(150)
            };
            let text = (index + 1).to_string();
            let font = egui::FontId::proportional(14.0);
            let text = painter.layout_no_wrap(text, font, color);
            let place = Rect::from_center_size(position, text.size());
            painter.rect_filled(
                place.expand2(egui::vec2(5.0, 1.0)),
                5.0,
                Color32::from_black_alpha(130),
            );
            painter.galley(place.min, text, color);
        }
    }

    fn paint_handle(&self, painter: &egui::Painter, view: Projection, studio: &Studio, limb: Limb) {
        let (skeleton, pose) = self.active(studio);
        let world = skeleton.world_transforms(pose);
        let elbow = Vec3::from(world[limb.lower.index()].translation);
        let (Some(elbow), Some(handle)) = (
            view.position(elbow),
            view.position(self.handle(view, studio, limb).0),
        ) else {
            return;
        };
        let engaged = matches!(self.pressed.or(self.hovered), Some(Target::Handle(_)));
        let radius = HANDLE_RADIUS + if engaged { 2.0 } else { 0.0 };
        painter.line_segment(
            [elbow, handle],
            Stroke::new(1.5, HANDLE_COLOR.gamma_multiply(0.6)),
        );
        painter.circle(
            handle,
            radius,
            HANDLE_COLOR,
            Stroke::new(1.0, Color32::from_black_alpha(140)),
        );
    }

    pub fn cursor(&self) -> Option<egui::CursorIcon> {
        if self.active.is_some() {
            return Some(egui::CursorIcon::Grabbing);
        }
        self.hovered.map(|_| egui::CursorIcon::Grab)
    }
}

pub fn bone_name(bone: Bone) -> String {
    use Bone::*;
    let side = |left: &str, right: &str| if bone.is_right() { right } else { left }.to_owned();
    if let Some((digit, joint)) = bone.digit() {
        let digit = ["Polegar", "Indicador", "Médio", "Anelar", "Mínimo"][digit];
        let joint = ["base", "meio", "ponta"][joint];
        return format!("{digit} {}: {joint}", side("esquerdo", "direito"));
    }
    let (name, feminine) = match bone.on_left() {
        Waist => return "Cintura".to_owned(),
        Chest => return "Tórax".to_owned(),
        Neck => return "Pescoço".to_owned(),
        Head => return "Cabeça".to_owned(),
        ClavicleLeft => ("Clavícula", true),
        UpperArmLeft => ("Braço", false),
        ForearmLeft => ("Antebraço", false),
        HandLeft => ("Mão", true),
        ThighLeft => ("Coxa", true),
        ShinLeft => ("Canela", true),
        FootLeft => ("Pé", false),
        ToesLeft => ("Ponta do pé", false),
        _ => return "Pelve (corpo inteiro)".to_owned(),
    };
    let side = if feminine {
        side("esquerda", "direita")
    } else {
        side("esquerdo", "direito")
    };
    format!("{name} {side}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::camera::OrbitCamera;
    use crate::core::pair;
    use crate::core::prop::Shape;
    use crate::ui::viewport::{Viewport, camera_gestures};

    struct Bench {
        ctx: egui::Context,
        posing: Posing,
        studio: Studio,
        camera: OrbitCamera,
        recorded: Vec<Studio>,
        time: f64,
    }

    const SCREEN: egui::Rect =
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(900.0, 760.0));

    impl Bench {
        fn new() -> Self {
            let studio = Studio::default();
            let mut bench = Self {
                ctx: egui::Context::default(),
                posing: Posing::new(&studio),
                studio,
                camera: OrbitCamera::default(),
                recorded: Vec::new(),
                time: 0.0,
            };
            bench.frame(vec![]);
            bench
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> std::time::Duration {
            self.time += 1.0 / 60.0;
            let input = egui::RawInput {
                screen_rect: Some(SCREEN),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let ctx = self.ctx.clone();
            let mut output = ctx.run_ui(input, |ui| {
                let response = Viewport::allocate(ui);
                let view = Projection {
                    camera: &self.camera,
                    rect: response.rect,
                };
                let before = self.posing.interact(ui, &response, view, &mut self.studio);
                self.recorded.extend(before);
                camera_gestures(ui, &response, &mut self.camera, self.posing.is_busy());
                let view = Projection {
                    camera: &self.camera,
                    rect: response.rect,
                };
                self.posing.paint(ui.painter(), view, &self.studio);
            });
            output.textures_delta.clear();
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        }

        fn at(&self, bone: Bone, local: Vec3) -> Pos2 {
            let (skeleton, pose) = self.posing.active(&self.studio);
            let world = skeleton.world_transforms(pose);
            Projection {
                camera: &self.camera,
                rect: SCREEN,
            }
            .position(world[bone.index()].transform_point3(local))
            .unwrap()
        }

        fn pose(&self) -> &Pose {
            &self.studio.active().pose
        }

        fn press(&mut self, at: Pos2, pressed: bool) {
            self.frame(vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]);
        }

        fn drag(&mut self, from: Pos2, by: egui::Vec2) {
            self.frame(vec![egui::Event::PointerMoved(from)]);
            self.press(from, true);
            for step in 1..=20 {
                self.frame(vec![egui::Event::PointerMoved(
                    from + by * step as f32 / 20.0,
                )]);
            }
            for _ in 0..30 {
                self.frame(vec![]);
            }
        }
    }

    #[test]
    fn clicking_selects_and_clicking_away_deselects() {
        let mut bench = Bench::new();
        let start = bench.studio.clone();
        let chest = bench.at(Bone::Chest, Vec3::new(0.0, 0.1, 0.0));
        bench.press(chest, true);
        bench.press(chest, false);
        assert_eq!(bench.posing.selected(), Some(Bone::Chest));
        assert_eq!(bench.studio, start);

        let empty = egui::pos2(30.0, 700.0);
        bench.press(empty, true);
        bench.press(empty, false);
        assert_eq!(bench.posing.selected(), None);
    }

    #[test]
    fn dragging_the_hand_poses_without_moving_the_camera() {
        let mut bench = Bench::new();
        let (start, camera) = (bench.studio.clone(), bench.camera);
        let palm = Vec3::new(0.0, -0.05, 0.0);
        let from = bench.at(Bone::HandLeft, palm);
        let by = egui::vec2(60.0, -170.0);
        bench.drag(from, by);
        let miss = bench.at(Bone::HandLeft, palm).distance(from + by);
        assert!(miss < 25.0, "a mão ficou a {miss} pontos do cursor");
        assert!(bench.recorded.is_empty());

        bench.press(from + by, false);
        assert_eq!(bench.recorded, [start]);
        assert_eq!(bench.camera, camera);
    }

    #[test]
    fn fingers_and_toes_answer_only_when_seen_up_close() {
        let mut bench = Bench::new();
        for (bone, local) in [
            (Bone::IndexMidLeft, Vec3::new(0.0, -0.010, 0.0)),
            (Bone::ToesRight, Vec3::new(0.0, 0.0, 0.030)),
        ] {
            bench.camera = OrbitCamera::default();
            let from = bench.at(bone, local);
            bench.press(from, true);
            bench.press(from, false);
            assert_eq!(bench.posing.selected(), Some(bone.holder()));

            let start = bench.studio.clone();
            let points = bench.posing.active_points(&start, &bone.holder().branch());
            bench.camera.frame(&points, glam::Vec2::ONE);
            bench.frame(vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }]);
            let from = bench.at(bone, local);
            bench.drag(from, egui::vec2(0.0, -90.0));
            assert_eq!(bench.posing.selected(), Some(bone));
            assert_ne!(
                bench.pose().rotation(bone),
                start.active().pose.rotation(bone)
            );
            let holder = bone.holder();
            assert_eq!(
                bench.pose().rotation(holder),
                start.active().pose.rotation(holder)
            );
            bench.press(from, false);
            bench.studio = start;
        }
    }

    #[test]
    fn holding_space_over_a_part_moves_the_camera_instead() {
        let mut bench = Bench::new();
        let (start, camera) = (bench.studio.clone(), bench.camera);
        bench.frame(vec![egui::Event::Key {
            key: egui::Key::Space,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }]);
        let chest = bench.at(Bone::Chest, Vec3::new(0.0, 0.1, 0.0));
        bench.drag(chest, egui::vec2(0.0, 80.0));
        assert_eq!(bench.studio, start);
        assert_eq!(bench.posing.selected(), None);
        assert!(bench.camera.target.y > camera.target.y + 0.1);
        assert_eq!(bench.camera.yaw, camera.yaw);
    }

    #[test]
    fn escape_cancels_a_drag() {
        let mut bench = Bench::new();
        let start = bench.studio.clone();
        let from = bench.at(Bone::Head, Vec3::new(0.0, 0.08, 0.05));
        bench.drag(from, egui::vec2(40.0, 10.0));
        assert_ne!(bench.studio, start);
        bench.frame(vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }]);
        assert_eq!(bench.studio, start);
        assert!(bench.recorded.is_empty());
    }

    #[test]
    fn dragging_empty_space_orbits_and_keeps_the_pose() {
        let mut bench = Bench::new();
        let (start, camera) = (bench.studio.clone(), bench.camera);
        bench.drag(egui::pos2(60.0, 600.0), egui::vec2(80.0, 0.0));
        assert_ne!(bench.camera, camera);
        assert_eq!(bench.studio, start);
    }

    #[test]
    fn rings_and_handle_of_the_selected_limb_can_be_dragged() {
        for use_handle in [false, true] {
            let mut bench = Bench::new();
            let thigh = bench.at(Bone::ThighLeft, Vec3::new(0.0, -0.2, 0.0));
            bench.press(thigh, true);
            bench.press(thigh, false);
            let camera = bench.camera;
            let view = Projection {
                camera: &camera,
                rect: SCREEN,
            };
            let from = if use_handle {
                let limb = Limb::containing(Bone::ThighLeft).unwrap();
                view.position(bench.posing.handle(view, &bench.studio, limb).0)
            } else {
                view.position(bench.posing.rings(view, &bench.studio)[2].points[30])
            };
            let start = bench.studio.clone();
            bench.drag(from.unwrap(), egui::vec2(35.0, 12.0));
            assert_ne!(bench.studio, start, "alça: {use_handle}");
            assert_eq!(bench.camera, camera);
            let shin = Bone::ShinLeft;
            let kept = bench
                .pose()
                .rotation(shin)
                .angle_between(start.active().pose.rotation(shin));
            assert!(kept < 0.05);
        }
    }

    #[test]
    fn a_held_pose_stops_asking_for_frames() {
        let mut bench = Bench::new();
        let from = bench.at(Bone::FootRight, Vec3::new(0.0, -0.03, 0.05));
        bench.drag(from, egui::vec2(-90.0, -240.0));
        for _ in 0..60 {
            bench.frame(vec![]);
        }
        assert_eq!(bench.frame(vec![]), std::time::Duration::MAX);
    }

    fn pair() -> Bench {
        let mut bench = Bench::new();
        bench.studio.add(Vec3::X);
        bench.studio.activate(0);
        bench.posing.dress(&bench.studio);
        bench.camera.yaw = 0.0;
        bench.camera.target.x = 0.45;
        bench.frame(vec![]);
        bench
    }

    #[test]
    fn touching_another_figure_makes_it_active_and_poses_only_it() {
        let mut bench = pair();
        let start = bench.studio.clone();
        bench.studio.activate(1);
        let from = bench.at(Bone::HandLeft, Vec3::new(0.0, -0.05, 0.0));
        bench.studio.activate(0);
        bench.drag(from, egui::vec2(40.0, -150.0));
        bench.press(from, false);
        assert_eq!(bench.studio.active_index(), 1);
        assert_eq!(bench.posing.selected(), Some(Bone::HandLeft));
        assert_eq!(bench.studio.figures()[0], start.figures()[0]);
        assert_ne!(bench.studio.figures()[1], start.figures()[1]);
        let [before] = bench.recorded.as_slice() else {
            panic!("esperava um passo no histórico");
        };
        assert_eq!(before.figures(), start.figures());
        let actors = bench.posing.actors(&bench.studio);
        assert_eq!(actors[0].selected, None);
        assert_eq!(actors[1].selected, Some(Bone::HandLeft));
    }

    #[test]
    fn the_disc_slides_the_active_figure_over_the_floor() {
        let mut bench = pair();
        let start = bench.studio.clone();
        let view = Projection {
            camera: &bench.camera.clone(),
            rect: SCREEN,
        };
        let from = view.position(Vec3::new(0.0, 0.0, 0.26)).unwrap();
        bench.drag(from, egui::vec2(-90.0, 20.0));
        let [moved, still] = bench.studio.figures() else {
            panic!("esperava dois manequins");
        };
        let place = start.figures()[0].pose.root_position;
        let moved = moved.pose.root_position;
        assert!(
            moved.x < place.x - 0.15 && moved.z > place.z + 0.05,
            "{moved}"
        );
        assert_eq!(moved.y, place.y);
        assert_eq!(*still, start.figures()[1]);
    }

    #[test]
    fn a_single_figure_has_no_disc() {
        let mut bench = Bench::new();
        let (start, camera) = (bench.studio.clone(), bench.camera);
        let view = Projection {
            camera: &camera,
            rect: SCREEN,
        };
        let from = view.position(Vec3::new(0.0, 0.0, 0.26)).unwrap();
        bench.drag(from, egui::vec2(-90.0, 0.0));
        assert_eq!(bench.studio, start);
        assert_ne!(bench.camera, camera);
    }

    #[test]
    fn figures_with_the_same_proportions_share_one_body() {
        let mut bench = pair();
        assert!(Rc::ptr_eq(&bench.posing.bodies[0], &bench.posing.bodies[1]));
        let kept = bench.posing.bodies[0].clone();
        bench.studio.figures_mut()[1].proportions.head.length = 1.5;
        bench.posing.dress(&bench.studio);
        assert!(Rc::ptr_eq(&bench.posing.bodies[0], &kept));
        assert!(!Rc::ptr_eq(&bench.posing.bodies[1], &kept));
    }

    fn with_a_box() -> Bench {
        let mut bench = Bench::new();
        let mut prop = Prop::new(Shape::Box);
        prop.position.x = 0.7;
        let studio = bench.studio.clone().with_props(vec![prop]);
        bench.studio = studio.unwrap();
        bench.posing.dress(&bench.studio);
        bench.frame(vec![]);
        bench
    }

    fn view_of(bench: &Bench) -> Projection<'_> {
        Projection {
            camera: &bench.camera,
            rect: SCREEN,
        }
    }

    #[test]
    fn dragging_a_prop_selects_and_moves_only_it() {
        let mut bench = with_a_box();
        bench.posing.selected = Some(Bone::Head);
        let (start, camera) = (bench.studio.clone(), bench.camera);
        let from = view_of(&bench).position(start.props()[0].position).unwrap();
        bench.drag(from, egui::vec2(30.0, -120.0));
        bench.press(from + egui::vec2(30.0, -120.0), false);
        assert_eq!(bench.posing.selected(), None);
        assert_eq!(bench.posing.selected_prop(), Some(0));
        assert_eq!(bench.camera, camera);
        assert_eq!(bench.studio.figures(), start.figures());
        let moved = bench.studio.props()[0].position - start.props()[0].position;
        assert!(moved.y > 0.2, "{moved}");
        assert_eq!(bench.recorded, [start]);
        let items = bench.posing.items(&bench.studio);
        assert!(items[0].selected);
    }

    #[test]
    fn handles_stretch_and_rings_turn_the_selected_prop() {
        let mut bench = with_a_box();
        bench.posing.select_prop(0);
        let start = bench.studio.clone();
        let handles = bench.posing.stretch_handles(view_of(&bench), &start);
        let (axis, _, top) = handles[handles.len() - 2];
        assert_eq!(axis, 1);
        bench.drag(top, egui::vec2(0.0, -80.0));
        bench.press(top, false);
        let grown = &bench.studio.props()[0];
        assert!(grown.size.y > 0.5 && grown.size.x == 0.4, "{}", grown.size);
        assert!(bench.posing.models[0].lowest(grown).abs() < 1e-4);
        assert!(bench.posing.models[0].fits(grown));

        let ring = &bench.posing.rings(view_of(&bench), &bench.studio)[1];
        let from = view_of(&bench).position(ring.points[30]).unwrap();
        let before = bench.studio.props()[0].clone();
        bench.drag(from, egui::vec2(50.0, 0.0));
        let turned = &bench.studio.props()[0];
        assert!(turned.rotation.angle_between(before.rotation) > 0.2);
        assert!(turned.direction(1).distance(Vec3::Y) < 1e-3);
        assert_eq!(turned.size, before.size);
    }

    #[test]
    fn escape_undoes_a_stretch_and_a_removed_prop_is_deselected() {
        let mut bench = with_a_box();
        bench.posing.select_prop(0);
        let start = bench.studio.clone();
        let handles = bench.posing.stretch_handles(view_of(&bench), &start);
        bench.drag(handles[0].2, egui::vec2(70.0, -40.0));
        assert_ne!(bench.studio, start);
        bench.frame(vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }]);
        assert_eq!(bench.studio, start);
        assert!(bench.posing.models[0].fits(&start.props()[0]));
        bench.studio.remove_prop(0);
        bench.posing.dress(&bench.studio);
        assert_eq!(bench.posing.selected_prop(), None);
    }

    fn with_a_held_stick() -> Bench {
        let mut bench = with_a_box();
        bench.studio.props_mut()[0].size = Vec3::new(0.03, 0.9, 0.03);
        bench.posing.dress(&bench.studio);
        bench.posing.attach(&mut bench.studio, 0, 0, Bone::HandLeft);
        bench.frame(vec![]);
        bench
    }

    fn tip_from_hand(bench: &Bench) -> Vec3 {
        let tip = bench.studio.props()[0]
            .place()
            .transform_point3(Vec3::Y * 0.45);
        let hand = bench.posing.world(&bench.studio, 0)[Bone::HandLeft.index()];
        hand.inverse().transform_point3(tip)
    }

    #[test]
    fn a_held_prop_follows_the_arm_and_dragging_it_moves_the_arm() {
        for by_the_prop in [false, true] {
            let mut bench = with_a_held_stick();
            let (start, tip) = (bench.studio.clone(), tip_from_hand(&bench));
            let from = if by_the_prop {
                let end = start.props()[0].place().transform_point3(Vec3::Y * 0.3);
                view_of(&bench).position(end).unwrap()
            } else {
                bench.at(Bone::ForearmLeft, Vec3::new(0.0, -0.1, 0.0))
            };
            let by = egui::vec2(30.0, -110.0);
            bench.drag(from, by);
            bench.press(from + by, false);
            assert_eq!(bench.posing.selected_prop().is_some(), by_the_prop);
            let turned = |bone: Bone| {
                let before = start.active().pose.rotation(bone);
                bench.pose().rotation(bone).angle_between(before)
            };
            let arm = turned(Bone::UpperArmLeft) + turned(Bone::ForearmLeft);
            assert!(arm > 0.1, "{by_the_prop}: {arm}");
            assert!(tip_from_hand(&bench).distance(tip) < 1e-3);
            let moved = bench.studio.props()[0].position;
            assert!(moved.distance(start.props()[0].position) > 0.05);
            assert_eq!(bench.recorded, [start]);
        }
    }

    #[test]
    fn turning_a_held_prop_changes_the_fit_and_later_poses_keep_it() {
        let mut bench = with_a_held_stick();
        bench.posing.select_prop(0);
        let (start, tip) = (bench.studio.clone(), tip_from_hand(&bench));
        let rings = bench.posing.rings(view_of(&bench), &start);
        let from = view_of(&bench).position(rings[0].points[20]).unwrap();
        bench.drag(from, egui::vec2(25.0, 40.0));
        bench.press(from, false);
        assert_eq!(bench.studio.figures(), start.figures());
        let turned = tip_from_hand(&bench);
        assert!(turned.distance(tip) > 0.05);

        let lifted = Quat::from_rotation_x(-1.4);
        bench
            .studio
            .active_mut()
            .pose
            .set_limited(Bone::UpperArmLeft, lifted);
        bench.posing.settle(&mut bench.studio);
        assert!(tip_from_hand(&bench).distance(turned) < 1e-3);
        bench.studio.active_mut().proportions.arms.length = 1.4;
        bench.posing.dress(&bench.studio);
        bench.posing.settle(&mut bench.studio);
        assert!(tip_from_hand(&bench).distance(turned) < 1e-3);
    }

    #[test]
    fn a_prop_already_at_the_hand_is_kept_where_it_is() {
        let mut bench = with_a_held_stick();
        let prop = &mut bench.studio.props_mut()[0];
        prop.hold = None;
        prop.position.y += 0.02;
        prop.rotation = Quat::from_rotation_x(0.3) * prop.rotation;
        let start = bench.studio.clone();
        bench.posing.attach(&mut bench.studio, 0, 0, Bone::HandLeft);
        let (kept, before) = (&bench.studio.props()[0], &start.props()[0]);
        assert_eq!(kept.position, before.position);
        assert_eq!(kept.rotation, before.rotation);
        assert_eq!(bench.studio.figures(), start.figures());
        bench.posing.fit(&mut bench.studio, 0, 0, Bone::HandLeft);
        assert!(
            bench.studio.props()[0]
                .position
                .distance(start.props()[0].position)
                > 0.01
        );
    }

    fn with_a_sword() -> Bench {
        let mut bench = with_a_box();
        bench.studio.props_mut()[0].size = Vec3::new(0.03, 1.0, 0.03);
        bench.posing.dress(&bench.studio);
        bench.posing.attach_both(&mut bench.studio, 0, 0);
        bench.frame(vec![]);
        bench
    }

    fn other_gap(bench: &Bench) -> f32 {
        let prop = &bench.studio.props()[0];
        let skeleton = &bench.posing.bodies[0].skeleton;
        let half = bench.posing.models[0].half;
        pair::other_gap(skeleton, bench.pose(), &prop.hold.unwrap(), prop, half)
    }

    fn overlap(bench: &Bench) -> f32 {
        let mut deepest = 0.0f32;
        let barriers = Barriers {
            floor: true,
            body: true,
        };
        let mut studio = bench.studio.clone();
        let posing = &bench.posing;
        posing.each_held(&mut studio, |held, holder, pose, prop, _| {
            deepest = deepest.max(depth(holder, pose, held, prop, barriers));
        });
        deepest
    }

    #[test]
    fn a_dragged_prop_stops_at_the_body_and_the_floor() {
        for (solid, both) in [(true, false), (true, true), (false, false)] {
            let mut bench = if both {
                with_a_sword()
            } else {
                with_a_held_stick()
            };
            bench.posing.solid_body = solid;
            bench.posing.solid_floor = solid;
            bench.frame(vec![]);
            let start = bench.studio.clone();
            let end = start.props()[0].place().transform_point3(Vec3::Y * 0.3);
            let from = view_of(&bench).position(end).unwrap();
            let mut worst = 0.0f32;
            for by in [
                egui::vec2(-150.0, 0.0),
                egui::vec2(-60.0, 90.0),
                egui::vec2(20.0, 220.0),
                egui::vec2(-90.0, -120.0),
            ] {
                bench.studio = start.clone();
                for share in 1..=12 {
                    bench.drag(from, by * (share as f32 / 12.0));
                    worst = worst.max(overlap(&bench));
                }
                bench.press(from + by, false);
            }
            if solid {
                assert!(worst < 0.006, "{both}: {worst}");
            } else {
                assert!(worst > 0.03, "{worst}");
            }
        }
    }

    #[test]
    fn a_leg_pushes_the_held_prop_instead_of_entering_it() {
        let mut bench = with_a_held_stick();
        let from = bench.at(Bone::ShinLeft, Vec3::new(0.0, -0.2, 0.0));
        for by in [egui::vec2(120.0, -60.0), egui::vec2(-40.0, -160.0)] {
            bench.drag(from, by);
            assert!(overlap(&bench) < 0.006, "{}", overlap(&bench));
            bench.press(from + by, false);
        }
    }

    #[test]
    fn both_hands_stay_on_the_prop_while_it_is_dragged_and_posed() {
        let mut bench = with_a_sword();
        assert!(other_gap(&bench) < 0.006);
        let start = bench.studio.clone();
        let end = start.props()[0].place().transform_point3(Vec3::Y * 0.4);
        let from = view_of(&bench).position(end).unwrap();
        for by in [egui::vec2(40.0, -60.0), egui::vec2(-160.0, 30.0)] {
            bench.studio = start.clone();
            bench.drag(from, by);
            bench.press(from + by, false);
            let moved = bench.studio.props()[0].position;
            assert!(moved.distance(start.props()[0].position) > 0.03);
            assert!(other_gap(&bench) < 0.01, "{}", other_gap(&bench));
        }
        for (_, postures) in crate::core::posture::GROUPS {
            for posture in postures {
                bench.studio = start.clone();
                let body = bench.posing.bodies[0].clone();
                bench
                    .studio
                    .repose(|pose| posture.apply(&body.skeleton, &body.ground, pose));
                bench.posing.settle(&mut bench.studio);
                let gap = other_gap(&bench);
                assert!(gap < 0.03, "{}: {gap}", posture.name);
            }
        }
    }

    #[test]
    fn dragging_the_other_hand_slides_it_along_the_stick() {
        let mut bench = with_a_sword();
        let start = bench.studio.clone();
        let hold = start.props()[0].hold.unwrap();
        let from = bench.at(hold.hand.counterpart(), Vec3::new(0.0, -0.05, 0.0));
        let before = hold.other.unwrap().point.y;
        let away = if before < 0.0 { -1.0 } else { 1.0 };
        let view = view_of(&bench);
        let on_screen = |along: f32| {
            let point = start.props()[0].place().transform_point3(Vec3::Y * along);
            view.position(point).unwrap()
        };
        let by = on_screen(before + away * 0.12) - on_screen(before);
        bench.drag(from, by);
        bench.press(from + by, false);
        let after = bench.studio.props()[0].hold.unwrap().other.unwrap().point.y;
        assert!(
            ((after - before) * away - 0.12).abs() < 0.03,
            "{before} {after}"
        );
        assert!(other_gap(&bench) < 0.01);
        assert_eq!(bench.recorded, [start]);
    }
}
