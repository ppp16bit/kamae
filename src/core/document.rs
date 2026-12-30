use glam::{Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::core::camera::OrbitCamera;
use crate::core::diagram::Inks;
use crate::core::figure::Figure;
use crate::core::light::Light;
use crate::core::limits::Limit;
use crate::core::note::{LETTER, Note, Place, Thing, letter_for, standing};
use crate::core::pose::Pose;
use crate::core::prop::Prop;
use crate::core::proportions::Proportions;
use crate::core::skeleton::{Bone, Skeleton};
use crate::core::studio::{MOST_FIGURES, MOST_NOTES, MOST_PROPS, Studio};

const VERSION: u32 = 7;

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub studio: Studio,
    pub camera: OrbitCamera,
    pub light: Light,
}

#[derive(Deserialize)]
struct Header {
    version: u32,
}

#[derive(Serialize, Deserialize)]
struct Contents {
    version: u32,
    figures: Vec<SavedFigure>,
    #[serde(default)]
    props: Vec<Prop>,
    #[serde(default)]
    notes: Vec<Note>,
    #[serde(default)]
    camera: OrbitCamera,
    #[serde(default)]
    light: Light,
}

#[derive(Serialize, Deserialize)]
struct SavedFigure {
    pose: Pose,
    #[serde(default)]
    proportions: Proportions,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    inks: Option<Inks>,
}

impl Document {
    pub fn to_json(&self) -> Result<String, String> {
        let figures = self.studio.figures().iter().map(|figure| SavedFigure {
            pose: figure.pose.clone(),
            proportions: figure.proportions,
            inks: figure.inks,
        });
        let contents = Contents {
            version: VERSION,
            figures: figures.collect(),
            props: self.studio.props().to_vec(),
            notes: self.studio.notes().to_vec(),
            camera: self.camera,
            light: self.light,
        };
        serde_json::to_string_pretty(&contents)
            .map(|text| text + "\n")
            .map_err(|error| error.to_string())
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        let header: Header = serde_json::from_str(text)
            .map_err(|error| format!("não é um arquivo de pose do Kamae ({error})"))?;
        let contents = match header.version {
            1 => serde_json::from_str(text)
                .and_then(with_separate_fingers)
                .map(with_a_list_of_figures)
                .and_then(serde_json::from_value),
            2 => serde_json::from_str(text)
                .map(with_a_list_of_figures)
                .and_then(serde_json::from_value),
            3 | 4 => serde_json::from_str(text)
                .map(with_texts_as_notes)
                .and_then(serde_json::from_value),
            5 => serde_json::from_str(text)
                .and_then(with_notes_in_space)
                .and_then(serde_json::from_value),
            6 | VERSION => serde_json::from_str(text),
            newer => {
                return Err(format!(
                    "o arquivo é da versão {newer}, e este Kamae só abre até a versão {VERSION}"
                ));
            }
        };
        let contents: Contents =
            contents.map_err(|error| format!("o arquivo está danificado ({error})"))?;
        let count = contents.figures.len();
        let figures = contents.figures.into_iter().map(|figure| Figure {
            pose: figure.pose,
            proportions: figure.proportions.limited(),
            inks: figure.inks.map(Inks::limited),
        });
        let studio = Studio::new(figures.collect()).ok_or_else(|| {
            format!("o arquivo tem {count} manequins, e o Kamae abre de 1 a {MOST_FIGURES}")
        })?;
        let props = contents.props.into_iter().map(|prop| prop.limited(count));
        let props = props
            .collect::<Option<Vec<_>>>()
            .ok_or("o arquivo está danificado (objeto com medidas inválidas)")?;
        let (figure_count, count) = (count, props.len());
        let studio = studio.with_props(props).ok_or_else(|| {
            format!("o arquivo tem {count} objetos, e o Kamae abre até {MOST_PROPS}")
        })?;
        let notes = contents.notes.into_iter();
        let notes = notes
            .map(|note| note.limited(figure_count, count))
            .collect::<Option<Vec<_>>>()
            .ok_or("o arquivo está danificado (nota com lugar inválido)")?;
        let notes = if header.version < 7 {
            turned_with_their_things(notes, &studio)
        } else {
            notes
        };
        let count = notes.len();
        let studio = studio.with_notes(notes).ok_or_else(|| {
            format!("o arquivo tem {count} notas, e o Kamae abre até {MOST_NOTES}")
        })?;
        Ok(Self {
            studio,
            camera: contents.camera.limited(),
            light: contents.light.limited(),
        })
    }
}

fn with_a_list_of_figures(mut contents: Value) -> Value {
    if let Some(fields) = contents.as_object_mut() {
        let mut figure = Map::new();
        for name in ["pose", "proportions"] {
            if let Some(value) = fields.remove(name) {
                figure.insert(name.to_owned(), value);
            }
        }
        fields.insert("figures".to_owned(), Value::Array(vec![figure.into()]));
    }
    contents
}

fn with_texts_as_notes(mut contents: Value) -> Value {
    let props = contents.get_mut("props").and_then(Value::as_array_mut);
    let Some(props) = props else {
        return contents;
    };
    let (texts, props): (Vec<Value>, Vec<Value>) = std::mem::take(props)
        .into_iter()
        .partition(|prop| prop["shape"] == "text");
    let notes = texts.into_iter().map(|mut old| {
        let mut note = json!({
            "text": old["text"].as_str().unwrap_or_default(),
            "place": { "world": old["position"].take() },
            "letter": old["size"][1].as_f64().unwrap_or(f64::from(LETTER)),
        });
        for name in ["color", "rotation"] {
            if let Some(value) = old.get(name) {
                note[name] = value.clone();
            }
        }
        note
    });
    contents["notes"] = notes.collect();
    contents["props"] = props.into();
    contents
}

fn with_notes_in_space(mut contents: Value) -> serde_json::Result<Value> {
    let camera: OrbitCamera = match contents.get("camera") {
        Some(camera) => serde_json::from_value(camera.clone())?,
        None => OrbitCamera::default(),
    };
    let camera = camera.limited();
    let half_height = camera.view_height_at(camera.target) / 2.0;
    let (right, up) = camera.sides();
    let spread = |spot: &Value| -> serde_json::Result<Vec3> {
        let spot: Vec2 = serde_json::from_value(spot.clone())?;
        Ok((right * spot.x + up * spot.y) * half_height)
    };
    let notes = contents.get_mut("notes").and_then(Value::as_array_mut);
    for note in notes.into_iter().flatten() {
        if let Some(spot) = note.pointer("/place/image") {
            let point = camera.target + spread(spot)?;
            note["place"] = json!({ "world": point });
        } else if let Some(offset) = note.pointer_mut("/place/pinned/offset") {
            *offset = serde_json::to_value(spread(offset)?)?;
        }
        note["letter"] = json!(letter_for(half_height));
        note["rotation"] = serde_json::to_value(standing(&camera))?;
    }
    Ok(contents)
}

fn turned_with_their_things(mut notes: Vec<Note>, studio: &Studio) -> Vec<Note> {
    for note in &mut notes {
        let Place::Pinned { pin, offset } = &mut note.place else {
            continue;
        };
        let turn = match pin.thing {
            Thing::Body { figure, bone } => {
                let figure = &studio.figures()[figure];
                let skeleton = Skeleton::new(&figure.proportions);
                let place = skeleton.world_transforms(&figure.pose)[bone.index()];
                Quat::from_mat3a(&place.matrix3)
            }
            Thing::Prop(index) => studio.props()[index].rotation,
            Thing::Floor => Quat::IDENTITY,
        };
        let back = turn.normalize().inverse();
        *offset = back * *offset;
        note.rotation = (back * note.rotation).normalize();
    }
    notes
}

fn with_separate_fingers(mut contents: Value) -> serde_json::Result<Value> {
    let Some(rotations) = contents
        .pointer_mut("/pose/rotations")
        .and_then(Value::as_object_mut)
    else {
        return Ok(contents);
    };
    for side in ["left", "right"] {
        let on_side = |bone: Bone| match side {
            "left" => bone,
            _ => bone.counterpart(),
        };
        let [thumb, fingers @ ..] = Bone::DIGITS;
        let mut bends = Vec::new();
        if let Some(old) = rotations.remove(&format!("thumb_{side}")) {
            bends.push((thumb[0], serde_json::from_value(old)?, 1.0));
        }
        if let Some(old) = rotations.remove(&format!("fingers_{side}")) {
            let old: Quat = serde_json::from_value(old)?;
            for finger in fingers {
                bends.extend(
                    finger
                        .into_iter()
                        .zip([1.0, 1.0, 0.6])
                        .map(|(b, s)| (b, old, s)),
                );
            }
        }
        for (bone, old, share) in bends {
            let bone = on_side(bone);
            let rotation = if old.is_finite() && old.length() > 0.5 {
                let bend = Quat::IDENTITY.slerp(old.normalize(), share);
                Limit::of(bone).constrain(bend)
            } else {
                old
            };
            if let Value::String(name) = serde_json::to_value(bone)? {
                rotations.insert(name, serde_json::to_value(rotation)?);
            }
        }
    }
    Ok(contents)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::hold::{Grasp, Hold};
    use crate::core::note::{Pin, Spot};
    use crate::core::prop::Shape;

    fn sample() -> Document {
        let mut figure = Figure {
            inks: Some(Inks::all(Vec3::new(0.6, 0.1, 0.2))),
            ..Figure::default()
        };
        figure.pose.root_position = Vec3::new(0.1, 0.7, -0.3);
        for (index, bone) in Bone::ALL.into_iter().enumerate() {
            let rotation = Quat::from_rotation_y(0.1 * index as f32) * Quat::from_rotation_x(0.3);
            figure.pose.set_rotation(bone, rotation);
        }
        figure.proportions.head.length = 1.37;
        figure.proportions.feet.width = 0.81;
        let mut camera = OrbitCamera::default();
        camera.orbit(Vec2::new(0.2, 0.1));
        camera.zoom(1.7);
        camera.set_fov(1.0);
        let mut sign = Prop::new(Shape::Cylinder);
        sign.rotation = Quat::from_rotation_y(0.5);
        let world = Skeleton::default().world_transforms(&figure.pose);
        let mut hold = Hold::keeping(1, Bone::HandRight, &world, &sign);
        hold.other = Some(Grasp {
            point: Vec3::new(0.1, 0.0, 0.02),
            rotation: Quat::from_rotation_x(0.5),
        });
        sign.hold = Some(hold);
        sign.color = Vec3::new(0.5, 0.1, 0.0);
        let studio = Studio::new(vec![figure, Figure::default()]).unwrap();
        let studio = studio.with_props(vec![Prop::new(Shape::Ramp), sign]);
        let mut pinned = Note::new(Place::Pinned {
            pin: Pin {
                thing: Thing::Body {
                    figure: 1,
                    bone: Bone::HandLeft,
                },
                point: Vec3::new(0.01, -0.02, 0.03),
            },
            offset: Vec3::new(-0.2, 0.1, 0.05),
        });
        pinned.text = "Olá\n“mundo”".to_owned();
        pinned.color = Vec3::new(0.6, 0.0, 0.1);
        let mut free = Note::new(Place::World(Vec3::new(0.3, 0.8, -0.4)));
        free.text = "estudo 3".to_owned();
        free.letter = 0.05;
        free.outline = false;
        free.rotation = Quat::from_rotation_y(0.4);
        let studio = studio.unwrap().with_notes(vec![pinned, free]).unwrap();
        let light = Light {
            yaw: 1.2,
            softness: 0.4,
            on_body: false,
            ..Light::default()
        };
        Document {
            studio,
            camera,
            light,
        }
    }

    #[test]
    fn saving_and_opening_gives_back_the_same_document() {
        let saved = sample();
        let opened = Document::from_json(&saved.to_json().unwrap()).unwrap();
        assert_eq!(opened.camera, saved.camera);
        assert_eq!(opened.studio.notes(), saved.studio.notes());
        assert_eq!(opened.studio.props().len(), saved.studio.props().len());
        for (opened, saved) in opened.studio.props().iter().zip(saved.studio.props()) {
            assert!(opened.position.distance(saved.position) < 1e-5);
            assert!(opened.rotation.angle_between(saved.rotation) < 2e-3);
            assert_eq!(
                opened.hold.map(|hold| (hold.figure, hold.hand)),
                saved.hold.map(|hold| (hold.figure, hold.hand))
            );
            let grasps = [opened, saved].map(|prop| prop.hold.and_then(|hold| hold.other));
            assert_eq!(grasps[0].is_some(), grasps[1].is_some());
            if let [Some(opened), Some(saved)] = grasps {
                assert!(opened.point.distance(saved.point) < 1e-5);
                assert!(opened.rotation.angle_between(saved.rotation) < 2e-3);
            }
        }
        let (opened, saved) = (opened.studio.figures(), saved.studio.figures());
        assert_eq!(opened.len(), saved.len());
        for (opened, saved) in opened.iter().zip(saved) {
            assert_eq!(opened.proportions, saved.proportions);
            assert_eq!(opened.pose.root_position, saved.pose.root_position);
            for bone in Bone::ALL {
                let error = opened.pose.rotation(bone) - saved.pose.rotation(bone);
                assert!(error.length() < 1e-6, "{bone:?}");
            }
        }
    }

    #[test]
    fn texts_of_version_four_become_notes_at_the_same_place() {
        let text = r#"{
            "version": 4,
            "figures": [{ "pose": { "root_position": [0.0, 0.9, 0.0], "rotations": {} } }],
            "props": [
                { "shape": "text", "text": "luz", "position": [0.5, 1.2, 0.0],
                  "rotation": [0.0, 1.0, 0.0, 0.0],
                  "size": [0.2, 0.2, 0.05], "color": [0.6, 0.0, 0.0] },
                { "shape": "box", "position": [1.0, 0.2, 0.0], "size": [0.4, 0.4, 0.4] }
            ]
        }"#;
        let studio = Document::from_json(text).unwrap().studio;
        let [prop] = studio.props() else {
            panic!("esperava só a caixa");
        };
        assert_eq!(prop.shape, Shape::Box);
        let [note] = studio.notes() else {
            panic!("esperava uma nota");
        };
        assert_eq!((note.text.as_str(), note.color.x), ("luz", 0.6));
        assert_eq!(note.place, Place::World(Vec3::new(0.5, 1.2, 0.0)));
        assert_eq!(note.letter, 0.2);
        assert_eq!(note.rotation, Quat::from_xyzw(0.0, 1.0, 0.0, 0.0));
    }

    #[test]
    fn notes_of_version_six_stay_in_place_and_start_turning_with_the_body() {
        let text = r#"{
            "version": 6,
            "figures": [{ "pose": { "root_position": [0.0, 0.9, 0.0],
                "rotations": { "pelvis": [0.0, 0.6, 0.0, 0.8] } } }],
            "notes": [{ "text": "presa", "rotation": [0.0, 0.0, 0.0, 1.0],
                "place": { "pinned": {
                    "pin": { "thing": { "body": { "figure": 0, "bone": "pelvis" } },
                             "point": [0.0, 0.1, 0.0] },
                    "offset": [0.2, 0.1, 0.3] } } }]
        }"#;
        let studio = Document::from_json(text).unwrap().studio;
        let figure = studio.active();
        let skeleton = Skeleton::new(&figure.proportions);
        let place = skeleton.world_transforms(&figure.pose)[Bone::Pelvis.index()];
        let turn = Quat::from_mat3a(&place.matrix3);
        assert!(turn.angle_between(Quat::IDENTITY) > 0.5);
        let spot = Spot {
            point: Vec3::ZERO,
            turn,
        };
        let (center, rotation) = studio.notes()[0].plate(Some(spot)).unwrap();
        assert!(center.distance(Vec3::new(0.2, 0.1, 0.3)) < 1e-4);
        assert!(rotation.angle_between(Quat::IDENTITY) < 1e-2);
        let saved = Document::from_json(&sample().to_json().unwrap()).unwrap();
        assert_eq!(saved.studio.notes(), sample().studio.notes());
    }

    #[test]
    fn notes_of_version_five_enter_the_scene_where_they_were_seen() {
        let text = r#"{
            "version": 5,
            "figures": [{ "pose": { "root_position": [0.0, 0.9, 0.0], "rotations": {} } }],
            "notes": [
                { "text": "solta", "place": { "image": [0.5, 0.5] }, "letter": 0.038 },
                { "text": "presa", "place": { "pinned": {
                    "pin": { "thing": { "body": { "figure": 0, "bone": "head" } },
                             "point": [0.0, 0.1, 0.0] },
                    "offset": [0.2, 0.1] } } }
            ]
        }"#;
        let opened = Document::from_json(text).unwrap();
        let [free, pinned] = opened.studio.notes() else {
            panic!("esperava duas notas");
        };
        let seen = opened.camera.project(free.plate(None).unwrap().0, 1.0);
        assert!(seen.unwrap().distance(Vec2::splat(0.5)) < 1e-3);
        assert!(pinned.pin().is_some());
        let Place::Pinned { offset: away, .. } = pinned.place else {
            panic!("esperava uma nota presa");
        };
        assert!((away.length() - 0.257).abs() < 0.01, "{away}");
        assert!((free.letter - LETTER).abs() < 0.01);
        assert!(free.outline && pinned.outline);
    }

    #[test]
    fn version_three_files_open_without_props() {
        let text = r#"{
            "version": 3,
            "figures": [{ "pose": { "root_position": [0.4, 0.9, 0.0], "rotations": {} } }]
        }"#;
        let studio = Document::from_json(text).unwrap().studio;
        assert_eq!(studio.active().pose.root_position.x, 0.4);
        assert!(studio.props().is_empty());
    }

    #[test]
    fn version_two_files_open_with_one_figure() {
        let text = r#"{
            "version": 2,
            "pose": { "root_position": [0.4, 0.9, 0.0], "rotations": {} },
            "proportions": { "head": { "length": 1.5 } }
        }"#;
        let document = Document::from_json(text).unwrap();
        let [figure] = document.studio.figures() else {
            panic!("esperava um manequim");
        };
        assert_eq!(figure.pose.root_position.x, 0.4);
        assert_eq!(figure.proportions.head.length, 1.5);
        assert_eq!(document.camera, OrbitCamera::default());
    }

    #[test]
    fn version_one_files_stay_readable() {
        let text = r#"{
            "version": 1,
            "pose": {
                "root_position": [0.0, 0.9, 0.0],
                "rotations": {
                    "forearm_left": [-0.70710677, 0.0, 0.0, 0.70710677],
                    "fingers_right": [0.0, 0.0, 0.70710677, 0.70710677],
                    "thumb_left": [-0.25881905, 0.0, 0.0, 0.9659258]
                }
            },
            "proportions": { "head": { "length": 1.5 }, "legs": { "width": 9.0 } },
            "camera": {
                "target": [0.0, 1.0, 0.0],
                "yaw": 0.5, "pitch": 0.2, "view_height": 2.0, "fov": 0.6
            }
        }"#;
        let document = Document::from_json(text).unwrap();
        let figure = document.studio.active();
        let elbow = figure.pose.rotation(Bone::ForearmLeft);
        assert!(elbow.angle_between(Quat::from_rotation_x(-1.5707964)) < 1e-3);
        let turn = |bone: Bone| figure.pose.rotation(bone);
        let fold = Quat::from_rotation_z(1.5707964);
        for bone in [Bone::IndexBaseRight, Bone::LittleMidRight] {
            assert!(turn(bone).angle_between(fold) < 2e-3, "{bone:?}");
        }
        assert!(turn(Bone::RingTipRight).to_scaled_axis().z > 0.8);
        assert_eq!(turn(Bone::IndexMidLeft), Quat::IDENTITY);
        let thumb = Quat::from_rotation_x((-30.0_f32).to_radians());
        assert!(turn(Bone::ThumbBaseLeft).angle_between(thumb) < 2e-3);
        assert_eq!(
            figure.pose.rotation(Bone::Head),
            Quat::IDENTITY,
            "osso ausente fica sem rotação"
        );
        assert_eq!(figure.proportions.head.length, 1.5);
        assert_eq!(figure.proportions.head.width, 1.0);
        assert_eq!(figure.proportions.legs.width, 2.0);
        assert_eq!(document.camera.yaw, 0.5);
    }

    #[test]
    fn unusable_files_are_refused_with_a_reason() {
        let good = sample().to_json().unwrap();
        let newer = good.replace("\"version\": 7", "\"version\": 8");
        assert!(
            Document::from_json(&newer)
                .unwrap_err()
                .contains("versão 7")
        );
        for count in [0, MOST_FIGURES + 1] {
            let figure = r#"{"pose": {"root_position": [0, 0, 0], "rotations": {}}}"#;
            let figures = vec![figure; count].join(",");
            let text = format!(r#"{{"version": 3, "figures": [{figures}]}}"#);
            assert!(
                Document::from_json(&text)
                    .unwrap_err()
                    .contains("manequins")
            );
        }
        let figure = r#"{"pose": {"root_position": [0, 0, 0], "rotations": {}}}"#;
        let with_props = |props: String| {
            let text = format!(r#"{{"version": 4, "figures": [{figure}], "props": [{props}]}}"#);
            Document::from_json(&text)
        };
        let prop = |size: &str| {
            format!(r#"{{"shape": "box", "position": [0, 0, 0], "size": [1, {size}, 1]}}"#)
        };
        let opened = with_props(prop("900")).unwrap();
        assert_eq!(opened.studio.props()[0].size.y, 5.0);
        assert!(with_props(prop("1e39")).unwrap_err().contains("medidas"));
        let held = |figure: usize, hand: &str| {
            let hold = format!(
                r#""hold": {{"figure": {figure}, "hand": "{hand}",
                "position": [0, 0, 0], "rotation": [0, 0, 0, 1]}}"#
            );
            with_props(prop("1").replace("\"shape\"", &format!("{hold}, \"shape\"")))
        };
        assert!(held(0, "hand_left").is_ok());
        assert!(held(1, "hand_left").is_err());
        assert!(held(0, "head").is_err());
        let many = vec![prop("1"); MOST_PROPS + 1].join(",");
        assert!(with_props(many).unwrap_err().contains("objetos"));
        for bad in ["", "[]", "{\"nome\": 1}", &good[..good.len() / 2]] {
            assert!(Document::from_json(bad).is_err(), "{bad}");
        }
        for rotation in ["[0.0, 0.0, 0.0, 0.0]", "[1e39, 0.0, 0.0, 1.0]"] {
            let text = format!(
                r#"{{"version": 1, "pose": {{"root_position": [0, 0, 0],
                "rotations": {{"head": {rotation}}}}}}}"#
            );
            assert!(Document::from_json(&text).is_err(), "{rotation}");
        }
    }
}
