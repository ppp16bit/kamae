use glam::Vec3;

use crate::core::figure::Figure;
use crate::core::note::{Note, Thing};
use crate::core::pose::Pose;
use crate::core::prop::Prop;
use crate::core::skeleton::Bone;

pub const MOST_FIGURES: usize = 8;
pub const MOST_PROPS: usize = 60;
pub const MOST_NOTES: usize = 60;
const SPACING: f32 = 0.9;
const PROP_SPACING: f32 = 0.6;
const CROWDED: f32 = 0.66;

#[derive(Clone, Debug, PartialEq)]
pub struct Studio {
    figures: Vec<Figure>,
    active: usize,
    props: Vec<Prop>,
    notes: Vec<Note>,
}

impl Default for Studio {
    fn default() -> Self {
        Self {
            figures: vec![Figure::default()],
            active: 0,
            props: Vec::new(),
            notes: Vec::new(),
        }
    }
}

impl Studio {
    pub fn new(figures: Vec<Figure>) -> Option<Self> {
        (1..=MOST_FIGURES).contains(&figures.len()).then_some(Self {
            figures,
            active: 0,
            props: Vec::new(),
            notes: Vec::new(),
        })
    }

    pub fn with_props(mut self, props: Vec<Prop>) -> Option<Self> {
        self.props = props;
        (self.props.len() <= MOST_PROPS).then_some(self)
    }

    pub fn with_notes(mut self, notes: Vec<Note>) -> Option<Self> {
        self.notes = notes;
        (self.notes.len() <= MOST_NOTES).then_some(self)
    }

    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    pub fn notes_mut(&mut self) -> &mut [Note] {
        &mut self.notes
    }

    pub fn has_room_for_notes(&self) -> bool {
        self.notes.len() < MOST_NOTES
    }

    pub fn add_note(&mut self, note: Note) -> Option<usize> {
        self.has_room_for_notes().then(|| {
            self.notes.push(note);
            self.notes.len() - 1
        })
    }

    pub fn remove_note(&mut self, index: usize) {
        if index < self.notes.len() {
            self.notes.remove(index);
        }
    }

    fn update_pins(&mut self, keep: impl Fn(Thing) -> Option<Thing>) {
        let notes = self.notes.iter();
        self.notes = notes.filter_map(|note| note.follow(&keep)).collect();
    }

    pub fn props(&self) -> &[Prop] {
        &self.props
    }

    pub fn props_mut(&mut self) -> &mut [Prop] {
        &mut self.props
    }

    pub fn has_room_for_props(&self) -> bool {
        self.props.len() < MOST_PROPS
    }

    pub fn add_prop(&mut self, prop: Prop, side: Vec3) -> Option<usize> {
        let beside = self.active().pose.root_position;
        self.place_prop(prop, beside, side)
    }

    pub fn duplicate_prop(&mut self, index: usize, side: Vec3) -> Option<usize> {
        let prop = self.props.get(index)?.clone();
        let beside = prop.position;
        self.place_prop(prop, beside, side)
    }

    pub fn remove_prop(&mut self, index: usize) {
        if index < self.props.len() {
            self.props.remove(index);
            self.update_pins(|thing| thing.without_prop(index));
        }
    }

    fn place_prop(&mut self, mut prop: Prop, beside: Vec3, side: Vec3) -> Option<usize> {
        if !self.has_room_for_props() {
            return None;
        }
        let spot = self.free_spot(beside, side, PROP_SPACING);
        prop.position.x = spot.x;
        prop.position.z = spot.z;
        prop.hold = None;
        self.props.push(prop);
        Some(self.props.len() - 1)
    }

    fn free_spot(&self, beside: Vec3, side: Vec3, spacing: f32) -> Vec3 {
        let side = side.with_y(0.0).normalize_or(Vec3::X) * spacing;
        let is_free = |spot: &Vec3| {
            let figures = self.figures.iter().map(|other| other.pose.root_position);
            let props = self.props.iter().map(|other| other.position);
            figures
                .chain(props)
                .map(|other| (other - spot).with_y(0.0).length())
                .all(|distance| distance > spacing * CROWDED)
        };
        (1..)
            .flat_map(|step| [side * step as f32, side * -step as f32])
            .map(|offset| beside + offset)
            .find(is_free)
            .unwrap_or(beside)
    }

    pub fn figures(&self) -> &[Figure] {
        &self.figures
    }

    pub fn figures_mut(&mut self) -> &mut [Figure] {
        &mut self.figures
    }

    pub fn active_index(&self) -> usize {
        self.active
    }

    pub fn active(&self) -> &Figure {
        &self.figures[self.active]
    }

    pub fn active_mut(&mut self) -> &mut Figure {
        &mut self.figures[self.active]
    }

    pub fn activate(&mut self, index: usize) {
        self.active = index.min(self.figures.len() - 1);
    }

    pub fn repose(&mut self, change: impl FnOnce(&mut Pose)) {
        let before = self.active().pose.clone();
        let holds = self.props.iter().filter_map(|prop| prop.hold);
        let hands: Vec<Bone> = holds
            .filter(|hold| hold.figure == self.active)
            .flat_map(|hold| hold.hands().collect::<Vec<_>>())
            .collect();
        let pose = &mut self.active_mut().pose;
        change(pose);
        for bone in hands.into_iter().flat_map(Bone::branch) {
            if bone.digit().is_some() {
                pose.set_rotation(bone, before.rotation(bone));
            }
        }
    }

    pub fn mirror(&mut self) {
        let active = self.active;
        let pose = &mut self.active_mut().pose;
        *pose = pose.mirrored();
        let holds = self.props.iter_mut().filter_map(|prop| prop.hold.as_mut());
        for hold in holds.filter(|hold| hold.figure == active) {
            *hold = hold.swapped();
        }
    }

    pub fn is_full(&self) -> bool {
        self.figures.len() >= MOST_FIGURES
    }

    pub fn add(&mut self, side: Vec3) {
        self.place(Figure::default(), side);
    }

    pub fn duplicate(&mut self, side: Vec3) {
        self.place(self.active().clone(), side);
    }

    pub fn remove(&mut self) {
        if self.figures.len() > 1 {
            self.figures.remove(self.active);
            let gone = self.active;
            for prop in &mut self.props {
                prop.hold = prop.hold.and_then(|hold| hold.without_figure(gone));
            }
            self.update_pins(|thing| thing.without_figure(gone));
            self.activate(self.active);
        }
    }

    fn place(&mut self, mut figure: Figure, side: Vec3) {
        if self.is_full() {
            return;
        }
        let beside = self.active().pose.root_position;
        let spot = self.free_spot(beside, side, SPACING);
        figure.pose.root_position.x = spot.x;
        figure.pose.root_position.z = spot.z;
        self.figures.push(figure);
        self.active = self.figures.len() - 1;
    }
}

#[cfg(test)]
mod tests {
    use glam::Quat;

    use super::*;
    use crate::core::hand::Grip;
    use crate::core::hold::Hold;
    use crate::core::note::{Pin, Place};
    use crate::core::prop::Shape;
    use crate::core::skeleton::Skeleton;

    #[test]
    fn new_figures_stand_beside_the_others_and_become_active() {
        let mut studio = Studio::default();
        for count in 2..=MOST_FIGURES + 1 {
            studio.add(Vec3::new(0.5, 0.3, -0.5));
            assert_eq!(studio.figures().len(), count.min(MOST_FIGURES));
            assert_eq!(studio.active_index(), studio.figures().len() - 1);
        }
        assert!(studio.is_full());
        let places: Vec<Vec3> = studio
            .figures()
            .iter()
            .map(|figure| figure.pose.root_position)
            .collect();
        for (index, place) in places.iter().enumerate() {
            assert_eq!(place.y, places[0].y);
            for other in &places[index + 1..] {
                assert!(place.distance(*other) > SPACING * CROWDED);
            }
        }
    }

    #[test]
    fn a_copy_keeps_the_pose_and_changes_apart_from_the_original() {
        let mut studio = Studio::default();
        let bend = Quat::from_rotation_x(-1.0);
        studio.active_mut().pose.set_rotation(Bone::Head, bend);
        studio.active_mut().proportions.head.length = 1.4;
        let original = studio.active().clone();
        studio.duplicate(Vec3::X);
        assert_eq!(studio.active().pose.rotation(Bone::Head), bend);
        assert_eq!(studio.active().proportions, original.proportions);
        studio
            .active_mut()
            .pose
            .set_rotation(Bone::Head, Quat::IDENTITY);
        assert_eq!(studio.figures()[0], original);
    }

    #[test]
    fn a_new_pose_keeps_the_fingers_of_the_hand_that_holds() {
        let mut studio = Studio::default();
        let skeleton = Skeleton::default();
        let index = studio.add_prop(Prop::new(Shape::Box), Vec3::X).unwrap();
        let pose = &mut studio.active_mut().pose;
        Grip::Holding.apply(pose, Bone::HandLeft);
        Grip::Holding.apply(pose, Bone::HandRight);
        let world = skeleton.world_transforms(pose);
        let hold = Hold::keeping(0, Bone::HandLeft, &world, &studio.props()[index]);
        studio.props_mut()[index].hold = Some(hold);
        let before = studio.active().pose.clone();
        let neutral = Pose::neutral(&skeleton);
        studio.repose(|pose| *pose = neutral.clone());
        for bone in Bone::ALL {
            let holds = bone.digit().is_some() && !bone.is_right();
            let expected = if holds { &before } else { &neutral };
            let rotation = studio.active().pose.rotation(bone);
            assert_eq!(rotation, expected.rotation(bone), "{bone:?}");
        }
    }

    #[test]
    fn holds_follow_their_figure_when_others_leave_and_swap_when_mirrored() {
        let mut studio = Studio::default();
        studio.add(Vec3::X);
        studio.add(Vec3::X);
        let skeleton = Skeleton::default();
        for figure in 0..3 {
            let prop = Prop::new(Shape::Box);
            let index = studio.add_prop(prop.clone(), Vec3::X).unwrap();
            let world = skeleton.world_transforms(&studio.figures()[figure].pose);
            let hold = Hold::keeping(figure, Bone::HandLeft, &world, &prop);
            studio.props_mut()[index].hold = Some(hold);
        }
        studio.activate(2);
        studio.mirror();
        let hands = |studio: &Studio| -> Vec<Option<(usize, Bone)>> {
            let holds = studio.props().iter().map(|prop| prop.hold);
            holds.map(|hold| Some((hold?.figure, hold?.hand))).collect()
        };
        let (left, right) = (Bone::HandLeft, Bone::HandRight);
        assert_eq!(
            hands(&studio),
            [Some((0, left)), Some((1, left)), Some((2, right))]
        );
        studio.activate(1);
        studio.remove();
        assert_eq!(hands(&studio), [Some((0, left)), None, Some((1, right))]);
        let copy = studio.duplicate_prop(0, Vec3::X).unwrap();
        assert_eq!(studio.props()[copy].hold, None);
    }

    #[test]
    fn notes_follow_what_they_point_at_and_leave_with_it() {
        let mut studio = Studio::default();
        studio.add(Vec3::X);
        studio.add(Vec3::X);
        for _ in 0..2 {
            studio.add_prop(Prop::new(Shape::Box), Vec3::X);
        }
        let body = |figure: usize| Thing::Body {
            figure,
            bone: Bone::Head,
        };
        let things = [
            body(0),
            body(1),
            body(2),
            Thing::Prop(0),
            Thing::Prop(1),
            Thing::Floor,
        ];
        for thing in things {
            let point = Vec3::ZERO;
            let offset = Vec3::ZERO;
            let pin = Pin { thing, point };
            studio.add_note(Note::new(Place::Pinned { pin, offset }));
        }
        studio.add_note(Note::new(Place::World(Vec3::ZERO)));
        let pinned = |studio: &Studio| -> Vec<Option<Thing>> {
            let pins = studio.notes().iter().map(Note::pin);
            pins.map(|pin| pin.map(|pin| pin.thing)).collect()
        };
        studio.activate(1);
        studio.remove();
        studio.remove_prop(0);
        let expected = [body(0), body(1), Thing::Prop(0), Thing::Floor].map(Some);
        assert_eq!(pinned(&studio)[..4], expected);
        assert_eq!(pinned(&studio)[4..], [None]);
        studio.remove_note(0);
        assert_eq!(studio.notes().len(), 4);
        while studio.has_room_for_notes() {
            studio.add_note(Note::new(Place::World(Vec3::ZERO)));
        }
        let extra = Note::new(Place::World(Vec3::ZERO));
        assert_eq!(studio.add_note(extra), None);
    }

    #[test]
    fn props_get_free_spots_and_stop_at_the_limit() {
        let mut studio = Studio::default();
        for count in 0..MOST_PROPS {
            let added = match count % 2 {
                0 => studio.add_prop(Prop::new(Shape::Box), Vec3::X),
                _ => studio.duplicate_prop(count - 1, Vec3::X),
            };
            assert_eq!(added, Some(count));
        }
        assert_eq!(studio.add_prop(Prop::new(Shape::Cone), Vec3::X), None);
        let places = studio.props().iter().map(|prop| prop.position);
        let mut places: Vec<Vec3> = places.collect();
        places.push(studio.active().pose.root_position);
        for (index, place) in places.iter().enumerate() {
            for other in &places[index + 1..] {
                assert!((place - other).with_y(0.0).length() > 0.35);
            }
        }
        studio.remove_prop(MOST_PROPS);
        studio.remove_prop(0);
        assert_eq!(studio.props().len(), MOST_PROPS - 1);
    }

    #[test]
    fn removing_never_leaves_the_studio_empty() {
        let mut studio = Studio::default();
        studio.add(Vec3::X);
        studio.add(Vec3::X);
        let last = studio.figures()[2].clone();
        studio.activate(0);
        studio.remove();
        assert_eq!(studio.figures()[1], last);
        studio.activate(1);
        studio.remove();
        assert_eq!(studio.active_index(), 0);
        studio.remove();
        assert_eq!(studio.figures().len(), 1);
    }
}
