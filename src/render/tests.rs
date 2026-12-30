use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use super::*;
use glam::{Quat, Vec3A};

use crate::annotation::Letterer;
use crate::core::camera::View;
use crate::core::note::{Note, Place, standing};
use crate::core::pose::Pose;
use crate::core::prop::{Prop, Shape};
use crate::core::proportions::Proportions;
use crate::core::skeleton::{Bone, Skeleton};
use crate::mannequin;
use crate::shapes::Model;

const SIZE: UVec2 = UVec2::new(301, 200);

fn neutral_scene() -> Scene {
    let skeleton = Skeleton::default();
    Scene {
        camera: OrbitCamera::default(),
        light: Light::default(),
        actors: vec![Actor {
            bones: skeleton.world_transforms(&Pose::neutral(&skeleton)),
            guides: skeleton.guides(),
            forms: standard_forms(),
            inks: None,
            selected: None,
            hovered: None,
        }],
        items: Vec::new(),
        notes: Vec::new(),
        look: Look::default(),
        backdrop: Backdrop::Solid(GRAY),
        floor: Floor::default(),
        inset: None,
        version: Version::Screen,
        frame: Vec2::ONE,
        ball: None,
        see_through: false,
    }
}

fn standard_forms() -> Rc<Forms> {
    thread_local! {
        static FORMS: Rc<Forms> = mannequin::Body::new(&Proportions::default()).forms.clone();
    }
    FORMS.with(Rc::clone)
}

fn renderer() -> MutexGuard<'static, SceneRenderer> {
    static SHARED: LazyLock<Mutex<SceneRenderer>> = LazyLock::new(|| {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .expect("os testes de renderização precisam de um driver gráfico");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let parts = mannequin::build(&Proportions::default());
        Mutex::new(SceneRenderer::new(device, queue, &parts))
    });
    SHARED.lock().unwrap_or_else(PoisonError::into_inner)
}

fn render(renderer: &SceneRenderer, scene: &Scene, size: UVec2) -> Vec<[u8; 4]> {
    let target = renderer.create_target(size);
    renderer.render(&target, scene);
    let row_bytes = (size.x * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row_bytes * size.y),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut image = Image::new(size);
    renderer
        .read_tile(&target, &buffer, row_bytes, UVec2::ZERO, &mut image)
        .unwrap();
    pixels(&image)
}

fn pixels(image: &Image) -> Vec<[u8; 4]> {
    image.pixels.as_chunks::<4>().0.to_vec()
}

fn aspect(size: UVec2) -> f32 {
    size.x as f32 / size.y as f32
}

fn largest_difference(one: &[[u8; 4]], other: &[[u8; 4]]) -> u8 {
    assert_eq!(one.len(), other.len());
    let channels = one.as_flattened().iter().zip(other.as_flattened());
    channels.map(|(a, b)| a.abs_diff(*b)).max().unwrap()
}

#[test]
fn draws_the_mannequin_centered_over_the_background() {
    let pixels = render(&renderer(), &neutral_scene(), SIZE);
    let at = |x: u32, y: u32| pixels[(y * SIZE.x + x) as usize];

    let background = at(0, 0);
    assert!(background[0].abs_diff(101) <= 1, "{background:?}");
    for (x, y) in [(SIZE.x - 1, 0), (0, SIZE.y - 1), (SIZE.x - 1, SIZE.y - 1)] {
        assert_eq!(at(x, y), background);
    }

    let clay = at(SIZE.x / 2, SIZE.y / 2);
    assert!(clay[0] > clay[2] + 10, "{clay:?}");
    assert!(pixels.iter().all(|pixel| pixel[3] == 255));
}

#[test]
fn camera_light_pose_and_selection_change_the_image() {
    let scene = neutral_scene();
    let renderer = renderer();
    let before = render(&renderer, &scene, SIZE);
    let mut turned = scene.clone();
    turned.camera.orbit(glam::Vec2::new(0.5, 0.0));
    let mut relit = scene.clone();
    relit.light.yaw += 1.0;
    let mut posed = scene.clone();
    posed.actors[0].bones[Bone::HandLeft.index()].translation.x += 0.2;
    let mut selected = scene.clone();
    selected.actors[0].selected = Some(Bone::Chest);
    for changed in [turned, relit, posed, selected] {
        assert_ne!(before, render(&renderer, &changed, SIZE));
    }
}

#[test]
fn export_composited_over_the_background_matches_the_viewport() {
    let renderer = renderer();
    let scene = neutral_scene();
    let viewport = render(&renderer, &scene, SIZE);
    let image = renderer
        .export(&scene, Framing::full(aspect(SIZE)), SIZE, None)
        .unwrap();

    let mut edges = 0;
    let composited: Vec<[u8; 4]> = pixels(&image)
        .into_iter()
        .map(|[r, g, b, a]| {
            edges += usize::from(a > 0 && a < 255);
            let alpha = f32::from(a) / 255.0;
            let over = |value: u8, behind: f32| {
                to_srgb(to_linear(value) * alpha + behind * (1.0 - alpha)).round() as u8
            };
            [over(r, GRAY.x), over(g, GRAY.y), over(b, GRAY.z), 255]
        })
        .collect();
    assert!(edges > 100, "faltam bordas suaves: {edges}");
    assert_eq!(pixels(&image)[0], [0; 4]);
    assert!(largest_difference(&composited, &viewport) <= 2);
}

fn to_linear(value: u8) -> f32 {
    let value = f32::from(value) / 255.0;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn to_srgb(value: f32) -> f32 {
    let value = if value <= 0.0031308 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    };
    value * 255.0
}

fn reduced(large: &[[u8; 4]], size: UVec2, factor: u32) -> Vec<[f32; 2]> {
    let mut reduced = Vec::new();
    for y in 0..size.y {
        for x in 0..size.x {
            let (mut light, mut alpha) = (0.0, 0.0);
            for row in 0..factor {
                let start = (y * factor + row) * size.x * factor + x * factor;
                for pixel in &large[start as usize..(start + factor) as usize] {
                    let coverage = f32::from(pixel[3]) / 255.0;
                    light += to_linear(pixel[1]) * coverage;
                    alpha += coverage;
                }
            }
            let color = if alpha > 0.0 { light / alpha } else { 0.0 };
            reduced.push([to_srgb(color), alpha / (factor * factor) as f32]);
        }
    }
    reduced
}

#[test]
fn edges_have_no_dark_halo() {
    const FACTOR: u32 = 8;
    let renderer = renderer();
    let scene = neutral_scene();
    let size = UVec2::new(300, 400);
    let framing = Framing::full(aspect(size));
    let image = pixels(&renderer.export(&scene, framing, size, None).unwrap());
    let large = pixels(
        &renderer
            .export(&scene, framing, size * FACTOR, None)
            .unwrap(),
    );
    let reference = reduced(&large, size, FACTOR);

    let edges: Vec<(f32, f32, f32)> = image
        .iter()
        .zip(&reference)
        .filter(|(pixel, truth)| pixel[3] > 0 && pixel[3] < 140 && truth[1] > 0.05)
        .map(|(pixel, truth)| {
            let green = f32::from(pixel[1]);
            (green, green * f32::from(pixel[3]) / 255.0, truth[0])
        })
        .collect();
    let count = edges.len() as f32;
    assert!(count > 300.0, "poucas bordas: {count}");
    let clean = edges.iter().map(|edge| edge.0 / edge.2).sum::<f32>() / count;
    let with_halo = edges.iter().map(|edge| edge.1 / edge.2).sum::<f32>() / count;
    println!("borda/referência {clean:.3}, com halo {with_halo:.3}, {count} bordas");
    assert!((clean - 1.0).abs() < 0.06, "cor da borda errada: {clean}");
    assert!(with_halo < 0.7, "o teste não percebe um halo: {with_halo}");
}

#[test]
fn tiles_join_without_seams() {
    let renderer = renderer();
    let scene = neutral_scene();
    let framing = Framing::full(aspect(SIZE));
    let whole = renderer.export(&scene, framing, SIZE, None).unwrap();
    for tile in [64, 77, 150] {
        let tiled = renderer
            .export_in_tiles(&scene, framing, SIZE, None, tile)
            .unwrap();
        let different = pixels(&whole)
            .iter()
            .zip(pixels(&tiled))
            .filter(|(a, b)| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > 3))
            .count();
        assert!(different < 12, "blocos de {tile}: {different} diferenças");
    }
}

#[test]
fn a_frame_exports_exactly_that_part_of_the_viewport() {
    let renderer = renderer();
    let scene = neutral_scene();
    let size = UVec2::new(400, 300);
    let whole = renderer
        .export(&scene, Framing::full(aspect(size)), size, None)
        .unwrap();
    let framing = Framing {
        half: Vec2::new(0.25, 0.8),
        ..Framing::full(aspect(size))
    };
    let frame = UVec2::new(100, 240);
    let part = renderer.export(&scene, framing, frame, None).unwrap();
    let (whole, part) = (pixels(&whole), pixels(&part));
    let cut: Vec<[u8; 4]> = (0..frame.y)
        .flat_map(|y| {
            let start = ((y + 30) * size.x + 150) as usize;
            whole[start..start + frame.x as usize].to_vec()
        })
        .collect();
    let different = cut
        .iter()
        .zip(&part)
        .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 3))
        .count();
    assert!(different < 12, "{different} pixels diferentes");
}

#[test]
fn selection_never_reaches_the_export() {
    let renderer = renderer();
    let scene = neutral_scene();
    let framing = Framing::full(aspect(SIZE));
    let clean = renderer.export(&scene, framing, SIZE, None).unwrap();
    let mut selected = scene;
    selected.actors[0].selected = Some(Bone::Chest);
    selected.actors[0].hovered = Some(Bone::Head);
    let image = renderer.export(&selected, framing, SIZE, None).unwrap();
    assert_eq!(pixels(&clean), pixels(&image));
}

#[test]
fn updated_shapes_draw_the_same_as_shapes_built_from_scratch() {
    let mut proportions = Proportions::default();
    proportions.head.length = 1.6;
    proportions.torso.width = 1.4;
    let shared = renderer();
    let build = |proportions: &Proportions| {
        let parts = mannequin::build(proportions);
        SceneRenderer::new(shared.device.clone(), shared.queue.clone(), &parts)
    };
    let mut updated = build(&Proportions::default());
    updated.update_shape(0, &mannequin::build(&proportions));
    let fresh = build(&proportions);
    let scene = neutral_scene();
    let standard = render(&shared, &scene, SIZE);
    let updated = render(&updated, &scene, SIZE);
    assert_ne!(updated, standard);
    assert_eq!(updated, render(&fresh, &scene, SIZE));
}

const STYLES: [Style; 6] = [
    Style::Clay,
    Style::Flat,
    Style::Atari,
    Style::Silhouette,
    Style::Construction,
    Style::Blocks,
];

fn styled(style: Style) -> Scene {
    let mut scene = neutral_scene();
    scene.look.style = style;
    scene
}

fn different_pixels(one: &[[u8; 4]], other: &[[u8; 4]], tolerance: u8) -> usize {
    assert_eq!(one.len(), other.len());
    let differs =
        |(a, b): &(&[u8; 4], &[u8; 4])| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > tolerance);
    one.iter().zip(other).filter(differs).count()
}

#[test]
fn every_style_is_distinct_and_joins_tiles_without_seams() {
    let renderer = renderer();
    let framing = Framing::full(aspect(SIZE));
    let images = STYLES.map(|style| {
        let scene = styled(style);
        let whole = renderer.export(&scene, framing, SIZE, None).unwrap();
        let tiled = renderer
            .export_in_tiles(&scene, framing, SIZE, None, 77)
            .unwrap();
        let seams = different_pixels(&pixels(&whole), &pixels(&tiled), 6);
        assert!(seams < 20, "{style:?}: {seams} pixels diferentes");
        pixels(&whole)
    });
    for (index, one) in images.iter().enumerate() {
        for other in &images[index + 1..] {
            assert!(different_pixels(one, other, 30) > 500);
        }
    }
}

#[test]
fn line_thickness_scales_with_the_exported_image() {
    let renderer = renderer();
    for style in [Style::Flat, Style::Atari, Style::Construction] {
        let ink_share = |size: UVec2| {
            let image = renderer
                .export(&styled(style), Framing::full(aspect(size)), size, None)
                .unwrap();
            let ink: f32 = pixels(&image)
                .iter()
                .filter(|pixel| pixel[1] < 90)
                .map(|pixel| f32::from(pixel[3]) / 255.0)
                .sum();
            ink / (size.x * size.y) as f32
        };
        let (small, large) = (
            ink_share(UVec2::new(600, 800)),
            ink_share(UVec2::new(1800, 2400)),
        );
        let ratio = small / large;
        assert!((0.8..1.25).contains(&ratio), "{style:?}: {ratio}");
    }
}

#[test]
fn chosen_line_colors_reach_the_export() {
    let renderer = renderer();
    let mut scene = styled(Style::Construction);
    let size = UVec2::new(600, 800);
    let mut count = |change: &dyn Fn(&mut Look), color: [u8; 3]| {
        change(&mut scene.look);
        let image = renderer
            .export(&scene, Framing::full(aspect(size)), size, None)
            .unwrap();
        let close = |pixel: &&[u8; 4]| {
            let channels = pixel[..3].iter().zip(color);
            pixel[3] == 255 && channels.into_iter().all(|(a, b)| a.abs_diff(b) <= 2)
        };
        pixels(&image).iter().filter(close).count()
    };
    let hues = [[200, 0, 0], [0, 180, 0], [0, 0, 220], [180, 0, 180]];
    let ink = |[r, g, b]: [u8; 3]| Vec3::new(to_linear(r), to_linear(g), to_linear(b));
    let paint = |look: &mut Look| {
        look.inks = crate::core::diagram::Inks {
            contour: ink(hues[0]),
            joints: ink(hues[1]),
            axes: ink(hues[2]),
            volume: ink(hues[3]),
        }
    };
    for hue in hues {
        assert!(count(&paint, hue) > 40, "{hue:?} não aparece");
    }
    assert_eq!(count(&|look| look.show_axes = false, hues[2]), 0);
    assert_eq!(count(&|look| look.show_volume = false, hues[3]), 0);
}

#[test]
fn silhouette_is_pure_black() {
    let image = renderer()
        .export(
            &styled(Style::Silhouette),
            Framing::full(aspect(SIZE)),
            SIZE,
            None,
        )
        .unwrap();
    let pixels = pixels(&image);
    assert!(pixels.iter().all(|pixel| pixel[..3] == [0; 3]));
    assert!(pixels.iter().any(|pixel| pixel[3] == 255));
}

#[test]
fn a_chosen_background_fills_the_export_with_the_exact_color() {
    let color = Vec3::new(to_linear(200), to_linear(30), to_linear(77));
    for style in STYLES {
        let image = renderer()
            .export(
                &styled(style),
                Framing::full(aspect(SIZE)),
                SIZE,
                Some(color),
            )
            .unwrap();
        let pixels = pixels(&image);
        assert_eq!(pixels[0], [200, 30, 77, 255]);
        assert!(pixels.iter().all(|pixel| pixel[3] == 255));
    }
}

#[test]
fn the_floor_adds_one_even_shadow_and_a_grid_without_seams() {
    let renderer = renderer();
    let size = UVec2::new(400, 300);
    let framing = Framing::full(aspect(size));
    let mut scene = neutral_scene();
    let export = |scene: &Scene| pixels(&renderer.export(scene, framing, size, None).unwrap());
    let bare = export(&scene);
    scene.floor.shadow = true;
    let shaded = export(&scene);
    let darkest = (scene.light.on_floor() * 255.0).round() as u8;
    let shadow: Vec<u8> = (bare.iter().zip(&shaded))
        .filter(|(bare, _)| bare[3] == 0)
        .map(|(_, shaded)| shaded[3])
        .collect();
    assert!(shadow.iter().all(|alpha| *alpha <= darkest + 1));
    let full = shadow.iter().filter(|a| a.abs_diff(darkest) <= 1).count();
    assert!(full > 300, "{full}");

    scene.floor.grid = true;
    let grid = export(&scene);
    assert!(different_pixels(&grid, &shaded, 10) > 1000);
    let tiled = renderer
        .export_in_tiles(&scene, framing, size, None, 77)
        .unwrap();
    let seams = different_pixels(&grid, &pixels(&tiled), 6);
    assert!(seams < 30, "{seams} pixels diferentes");

    let mut below = scene.clone();
    below.camera.pitch = -0.6;
    let hidden = export(&below);
    below.floor = Floor::default();
    assert_eq!(hidden, export(&below));
}

#[test]
fn the_frame_previews_the_exported_background() {
    let mut scene = neutral_scene();
    scene.backdrop = Backdrop::Checker;
    let plain = render(&renderer(), &scene, SIZE);
    scene.inset = Some(Inset {
        half: Vec2::new(0.5, 0.8),
        color: Vec3::ONE,
    });
    let framed = render(&renderer(), &scene, SIZE);
    let at = |pixels: &[[u8; 4]], x: u32, y: u32| pixels[(y * SIZE.x + x) as usize];
    assert_eq!(at(&framed, 80, 25), [255; 4]);
    for (x, y) in [(0, 0), (12, 0), (70, 100), (150, 15)] {
        assert_eq!(at(&framed, x, y), at(&plain, x, y));
    }
    assert_ne!(at(&plain, 0, 0), at(&plain, 12, 0));
}

fn version_scene(version: Version) -> Scene {
    let mut scene = neutral_scene();
    scene.version = version;
    scene.floor = Floor {
        grid: true,
        shadow: true,
    };
    scene
}

#[test]
fn every_version_is_distinct_opaque_and_joins_tiles_without_seams() {
    let renderer = renderer();
    let framing = Framing::full(aspect(SIZE));
    let images = Version::ALL.map(|version| {
        let scene = version_scene(version);
        let whole = renderer.export(&scene, framing, SIZE, None).unwrap();
        let tiled = renderer
            .export_in_tiles(&scene, framing, SIZE, None, 77)
            .unwrap();
        let seams = different_pixels(&pixels(&whole), &pixels(&tiled), 6);
        assert!(seams < 30, "{version:?}: {seams} pixels diferentes");
        let corner = match version {
            Version::Screen | Version::Shaded => [0; 4],
            Version::Normals => [128, 128, 255, 255],
            Version::Skeleton | Version::Depth | Version::Edges => [0, 0, 0, 255],
        };
        assert_eq!(pixels(&whole)[0], corner, "{version:?}");
        pixels(&whole)
    });
    for (index, one) in images.iter().enumerate() {
        for other in &images[index + 1..] {
            assert!(different_pixels(one, other, 30) > 500);
        }
    }
}

#[test]
fn the_preview_shows_the_exported_version() {
    let renderer = renderer();
    for version in &Version::ALL[2..] {
        let mut scene = version_scene(*version);
        let exported = renderer
            .export(&scene, Framing::full(aspect(SIZE)), SIZE, None)
            .unwrap();
        scene.actors[0].selected = Some(Bone::Chest);
        scene.inset = Some(Inset {
            half: Vec2::splat(0.5),
            color: Vec3::ONE,
        });
        let preview = render(&renderer, &scene, SIZE);
        assert!(largest_difference(&pixels(&exported), &preview) <= 1);
    }
}

#[test]
fn versions_keep_their_background_when_another_color_is_chosen() {
    let image = renderer()
        .export(
            &version_scene(Version::Depth),
            Framing::full(aspect(SIZE)),
            SIZE,
            Some(Vec3::ONE),
        )
        .unwrap();
    assert_eq!(pixels(&image)[0], [0, 0, 0, 255]);
}

#[test]
fn depth_is_brighter_near_the_camera_and_normals_follow_the_screen() {
    let renderer = renderer();
    let size = UVec2::new(600, 800);
    let framing = Framing::full(aspect(size));
    let mut scene = version_scene(Version::Depth);
    scene.camera.yaw = std::f32::consts::FRAC_PI_2;
    scene.camera.pitch = 0.0;
    let color_at = |scene: &Scene, point: Vec3| {
        let image = renderer.export(scene, framing, size, None).unwrap();
        let screen = scene.camera.project(point, framing.aspect).unwrap();
        let place = (screen * Vec2::new(0.5, -0.5) + 0.5) * size.as_vec2();
        pixels(&image)[(place.y as u32 * size.x + place.x as u32) as usize]
    };
    let mut raised = scene.clone();
    let hand = raised.actors[0].bones[Bone::HandRight.index()].translation;
    let apart = Affine3A::from_translation(Vec3::new(0.0, 0.0, 0.5));
    for bone in Bone::HandRight.branch() {
        raised.actors[0].bones[bone.index()] = apart * raised.actors[0].bones[bone.index()];
    }
    let palm = Vec3::NEG_Y * 0.05;
    let far = color_at(&raised, Vec3::from(hand) + Vec3::Z * 0.5 + palm);
    let near_hand = scene.actors[0].bones[Bone::HandLeft.index()].translation;
    let near = color_at(&scene, Vec3::from(near_hand) + palm);
    assert!(
        near[0] > 200 && (40..110).contains(&far[0]),
        "{near:?} {far:?}"
    );

    scene.version = Version::Normals;
    scene.camera.yaw = 0.0;
    let thigh =
        Vec3::from(scene.actors[0].bones[Bone::ThighLeft.index()].translation) + Vec3::NEG_Y * 0.2;
    let left = color_at(&scene, thigh + Vec3::NEG_X * 0.035);
    let right = color_at(&scene, thigh + Vec3::X * 0.035);
    assert!(right[0] > 150 && left[0] < 105, "{left:?} {right:?}");
    let head = Vec3::from(scene.actors[0].bones[Bone::Head.index()].translation);
    let top = color_at(&scene, head + Vec3::Y * 0.18);
    assert!(top[1] > 190, "{top:?}");
}

fn crowd(offsets: &[Vec3]) -> Scene {
    let mut scene = neutral_scene();
    let alone = scene.actors[0].clone();
    let moved = offsets.iter().map(|offset| {
        let shift = Affine3A::from_translation(*offset);
        Actor {
            bones: alone.bones.map(|bone| shift * bone),
            ..alone.clone()
        }
    });
    scene.actors = moved.collect();
    scene
}

fn with_slots(count: usize) -> SceneRenderer {
    let shared = renderer();
    let parts = mannequin::build(&Proportions::default());
    let (device, queue) = (shared.device.clone(), shared.queue.clone());
    let mut renderer = SceneRenderer::new(device, queue, &parts);
    for index in 1..count {
        renderer.update_shape(index, &parts);
    }
    renderer
}

#[test]
fn every_figure_is_drawn_in_every_version() {
    let renderer = with_slots(2);
    let side = Vec3::X * 0.7;
    let framing = Framing::full(aspect(SIZE));
    let export = |scene: &Scene, tile: u32| {
        let image = renderer.export_in_tiles(scene, framing, SIZE, None, tile);
        pixels(&image.unwrap())
    };
    for version in Version::ALL {
        let [mut left, mut right, mut both] =
            [crowd(&[-side]), crowd(&[side]), crowd(&[-side, side])];
        for scene in [&mut left, &mut right, &mut both] {
            scene.version = version;
            scene.camera.yaw = 0.0;
        }
        let empty = export(&left, TILE)[0];
        let marked = |pixels: &[[u8; 4]]| pixels.iter().filter(|p| **p != empty).count();
        let together = export(&both, TILE);
        let apart = marked(&export(&left, TILE)) + marked(&export(&right, TILE));
        assert!(marked(&together).abs_diff(apart) < 10, "{version:?}");
        let seams = different_pixels(&together, &export(&both, 77), 6);
        assert!(seams < 30, "{version:?}: {seams} pixels diferentes");
    }
}

#[test]
fn the_nearer_figure_hides_the_farther_one_and_is_brighter_in_depth() {
    let renderer = with_slots(2);
    let framing = Framing::full(aspect(SIZE));
    let mut scene = crowd(&[Vec3::ZERO, Vec3::Z * 0.9]);
    scene.camera.yaw = 0.0;
    scene.camera.pitch = 0.0;
    scene.version = Version::Depth;
    let middle = (SIZE.y / 2 * SIZE.x + SIZE.x / 2) as usize;
    let export = |scene: &Scene| {
        let image = renderer.export(scene, framing, SIZE, None).unwrap();
        pixels(&image)[middle]
    };
    let near = export(&scene);
    scene.actors.reverse();
    assert_eq!(export(&scene), near);
    assert!(near[0] > 200, "{near:?}");
}

#[test]
fn overlapping_shadows_are_not_darker() {
    let renderer = with_slots(2);
    let mut scene = crowd(&[Vec3::ZERO, Vec3::X * 0.3]);
    scene.floor.shadow = true;
    let size = UVec2::new(400, 300);
    let image = renderer
        .export(&scene, Framing::full(aspect(size)), size, None)
        .unwrap();
    let darkest = (scene.light.on_floor() * 255.0).round() as u8;
    let lone = pixels(&image);
    let shadow = lone.iter().filter(|p| p[..3] == [0; 3] && p[3] < 255);
    assert!(shadow.map(|p| p[3]).max().unwrap() <= darkest + 1);
}

fn with_props(renderer: &mut SceneRenderer, scene: &mut Scene, props: &[Prop]) {
    for (index, prop) in props.iter().enumerate() {
        let model = Model::new(prop);
        renderer.update_item(index, &model.mesh);
        scene.items.push(Item {
            place: prop.place(),
            color: prop.color,
            radius: model.radius,
            selected: false,
            hovered: false,
        });
    }
}

#[test]
fn props_are_drawn_by_depth_in_every_version_but_the_skeleton() {
    let mut renderer = renderer();
    let mut prop = Prop::new(Shape::Box);
    prop.position = Vec3::new(0.0, 1.0, 0.0);
    prop.size = Vec3::splat(0.8);
    let middle = (SIZE.y / 2 * SIZE.x + SIZE.x / 2) as usize;
    for version in Version::ALL {
        let mut scene = version_scene(version);
        let alone = render(&renderer, &scene, SIZE);
        with_props(&mut renderer, &mut scene, std::slice::from_ref(&prop));
        let covered = render(&renderer, &scene, SIZE);
        assert_eq!(
            alone != covered,
            version != Version::Skeleton,
            "{version:?}"
        );
    }
    let mut scene = neutral_scene();
    let alone = render(&renderer, &scene, SIZE);
    with_props(&mut renderer, &mut scene, &[prop]);
    let front = render(&renderer, &scene, SIZE);
    assert!(front[middle][2] > front[middle][0], "{:?}", front[middle]);
    scene.items[0].place.translation -= Vec3A::from(scene.camera.forward()) * -3.0;
    let behind = render(&renderer, &scene, SIZE);
    assert_eq!(behind[middle], alone[middle]);
}

#[test]
fn a_box_seen_from_its_corner_shows_the_inner_edges_and_no_selection_when_exported() {
    let mut renderer = renderer();
    let mut scene = styled(Style::Construction);
    scene.actors.clear();
    scene.look.thickness = 3.0;
    with_props(&mut renderer, &mut scene, &[Prop::new(Shape::Box)]);
    scene.camera.target = Vec3::Y * 0.2;
    scene.camera.yaw = std::f32::consts::FRAC_PI_4;
    scene.camera.pitch = 0.5;
    scene.camera.zoom(3.0);
    let size = UVec2::new(200, 200);
    let export = |scene: &Scene| {
        let image = renderer.export(scene, Framing::full(1.0), size, None);
        pixels(&image.unwrap())
    };
    let image = export(&scene);
    let post = (100..130).filter(|y| image[y * 200 + 100][0] < 150).count();
    assert!(
        post > 25,
        "a aresta da frente apareceu em {post} de 30 linhas"
    );
    assert!(image[115 * 200 + 85][0] > 240);
    scene.items[0].selected = true;
    assert_eq!(export(&scene), image);
}

#[test]
fn an_arm_in_front_of_the_sun_shades_the_chest_only_when_asked() {
    let renderer = renderer();
    let mut scene = neutral_scene();
    let skeleton = Skeleton::default();
    let mut pose = Pose::neutral(&skeleton);
    let forward = Quat::from_rotation_x(-1.4);
    pose.set_rotation(Bone::UpperArmLeft, forward);
    pose.set_rotation(Bone::UpperArmRight, forward);
    scene.actors[0].bones = skeleton.world_transforms(&pose);
    scene.light.yaw = 1.0;
    scene.light.elevation = 0.1;
    scene.light.strength = 1.0;
    let with = render(&renderer, &scene, SIZE);
    scene.light.on_body = false;
    let without = render(&renderer, &scene, SIZE);
    let darker = with
        .iter()
        .zip(&without)
        .filter(|(a, b)| a[0].saturating_add(15) < b[0])
        .count();
    let lighter = with.iter().zip(&without).filter(|(a, b)| a[0] > b[0] + 1);
    assert!(darker > 40, "{darker}");
    assert_eq!(lighter.count(), 0);

    let changes = |scene: &mut Scene, style: Style| {
        scene.look.style = style;
        scene.light.on_body = false;
        let plain = render(&renderer, scene, SIZE);
        scene.light.on_body = true;
        let shaded = render(&renderer, scene, SIZE);
        let pairs = shaded.iter().zip(&plain);
        pairs
            .filter(|(a, b)| a[0].saturating_add(15) < b[0])
            .count()
    };
    assert!(changes(&mut scene, Style::Flat) > 200);
    assert!(changes(&mut scene, Style::Construction) > 200);
    assert!(changes(&mut scene, Style::Blocks) > 200);
    assert_eq!(changes(&mut scene, Style::Atari), 0);
    assert_eq!(changes(&mut scene, Style::Silhouette), 0);
}

#[test]
fn a_soft_sun_keeps_the_shadow_in_place_and_blurs_its_edge() {
    let renderer = renderer();
    let mut scene = neutral_scene();
    scene.floor.shadow = true;
    scene.camera.pitch = 0.8;
    let size = UVec2::new(320, 320);
    let framing = Framing::full(aspect(size));
    let shades = |scene: &Scene| {
        let image = renderer
            .export(scene, framing, size, Some(Vec3::ONE))
            .unwrap();
        let pixels = pixels(&image);
        let gray = pixels.into_iter().filter(|pixel| pixel[0] == pixel[2]);
        let mut counts = [0usize; 256];
        gray.for_each(|pixel| counts[pixel[0] as usize] += 1);
        counts
    };
    let sharp = shades(&scene);
    scene.light.softness = 0.02;
    let nearly_sharp = shades(&scene);
    scene.light.softness = 1.0;
    let soft = shades(&scene);
    let amount = |counts: &[usize; 256]| -> f32 {
        let shade = |(value, count): (usize, &usize)| (255 - value) as f32 * *count as f32;
        counts.iter().enumerate().map(shade).sum()
    };
    let solid = (0..250).max_by_key(|value| sharp[*value]).unwrap();
    let between = |counts: &[usize; 256]| counts[solid + 4..250].iter().sum::<usize>();
    assert!((amount(&nearly_sharp) / amount(&sharp) - 1.0).abs() < 0.08);
    assert!((amount(&soft) / amount(&sharp) - 1.0).abs() < 0.25);
    let (blurred, crisp) = (between(&soft), between(&sharp));
    assert!(blurred > crisp * 3, "{blurred} contra {crisp}");
}

#[test]
fn each_figure_can_have_its_own_line_colors() {
    let renderer = with_slots(2);
    let mut scene = crowd(&[Vec3::X * -0.4, Vec3::X * 0.4]);
    scene.look.style = Style::Construction;
    scene.camera.yaw = 0.0;
    scene.camera.pitch = 0.0;
    scene.light.on_body = false;
    let red = Vec3::new(0.7, 0.0, 0.0);
    scene.actors[1].inks = Some(Inks::all(red));
    let pixels = render(&renderer, &scene, SIZE);
    let reds = |half: std::ops::Range<u32>| {
        let is_red = |x: u32, y: u32| {
            let [r, g, _, _] = pixels[(y * SIZE.x + x) as usize];
            r > g.saturating_add(90)
        };
        let places = half.flat_map(|x| (0..SIZE.y).map(move |y| (x, y)));
        places.filter(|(x, y)| is_red(*x, *y)).count()
    };
    assert_eq!(reds(0..SIZE.x / 2), 0);
    assert!(reds(SIZE.x / 2..SIZE.x) > 100);
}

#[test]
fn axes_show_faintly_behind_an_arm_only_when_asked() {
    let renderer = renderer();
    let mut scene = neutral_scene();
    scene.look.style = Style::Construction;
    scene.look.inks.axes = Vec3::new(0.8, 0.0, 0.0);
    scene.camera.yaw = std::f32::consts::FRAC_PI_2;
    scene.camera.pitch = 0.0;
    let mut reddish = |covered: f32| {
        scene.look.covered = covered;
        let pixels = render(&renderer, &scene, SIZE);
        let is_red = |pixel: &&[u8; 4]| pixel[0] > pixel[1].saturating_add(20);
        pixels.iter().filter(is_red).count()
    };
    let (none, some) = (reddish(0.0), reddish(0.4));
    assert!(some > none + 10, "{some} contra {none}");
}

#[test]
fn notes_come_out_the_same_on_screen_and_in_the_image_and_only_there() {
    let renderer = renderer();
    let mut scene = neutral_scene();
    let framing = Framing::full(aspect(SIZE));
    let export = |scene: &Scene, tile: u32| {
        let gray = Some(Vec3::splat(0.2));
        let image = renderer.export_in_tiles(scene, framing, SIZE, gray, tile);
        pixels(&image.unwrap())
    };
    let plain = Version::ALL.map(|version| {
        scene.version = version;
        export(&scene, TILE)
    });
    let mut note = Note::new(Place::World(
        scene.camera.target + scene.camera.sides().0 * 0.8,
    ));
    note.text = "luz".to_owned();
    note.letter = 0.36;
    note.rotation = standing(&scene.camera);
    note.color = Vec3::new(0.6, 0.0, 0.0);
    let notes = [note];
    let placed = Letterer::default().place(&notes, &[None]);
    scene.notes = placed[0]
        .as_ref()
        .unwrap()
        .ink(&notes[0], scene.camera.eye(), true);
    for (version, plain) in Version::ALL.into_iter().zip(&plain) {
        scene.version = version;
        let written = export(&scene, TILE);
        let changed = different_pixels(&written, plain, 6);
        if version != Version::Screen {
            assert_eq!(changed, 0, "{version:?}");
            continue;
        }
        assert!(changed > 100, "{changed}");
        let is_red = |pixel: &&[u8; 4]| pixel[0] > 180 && pixel[1] < 40;
        assert!(written.iter().filter(is_red).count() > 40);
        assert!(different_pixels(&written, &export(&scene, 77), 6) < 20);
        let screen = render(&renderer, &scene, SIZE);
        let red = |pixels: &[[u8; 4]]| pixels.iter().filter(is_red).count();
        assert!(red(&screen).abs_diff(red(&written)) < 5);
    }
}

#[test]
fn a_note_is_hidden_behind_the_body_and_shrinks_with_distance() {
    let renderer = renderer();
    let mut scene = neutral_scene();
    scene.camera.look_from(View::Front);
    let mut red_at = |place: Vec3| {
        let mut note = Note::new(Place::World(place));
        note.text = "ii".to_owned();
        note.letter = 0.12;
        note.color = Vec3::new(0.6, 0.0, 0.0);
        let notes = [note];
        let placed = Letterer::default().place(&notes, &[None]);
        let eye = scene.camera.eye();
        scene.notes = placed[0].as_ref().unwrap().ink(&notes[0], eye, true);
        let seen = render(&renderer, &scene, SIZE * 3);
        let is_red = |pixel: &&[u8; 4]| pixel[0] > 150 && pixel[1] < 60;
        seen.iter().filter(is_red).count()
    };
    let chest = Vec3::Y * 1.2;
    assert!(red_at(chest + Vec3::Z) > 40);
    assert_eq!(red_at(chest - Vec3::Z), 0);
    let aside = chest + Vec3::X * 0.8;
    assert!(red_at(aside) > 2 * red_at(aside - Vec3::Z * 3.0));
}

#[test]
fn the_sun_shows_on_screen_and_never_in_the_image() {
    let renderer = renderer();
    let mut scene = neutral_scene();
    let framing = Framing::full(aspect(SIZE));
    let export = |scene: &Scene| pixels(&renderer.export(scene, framing, SIZE, None).unwrap());
    let (screen, image) = (render(&renderer, &scene, SIZE), export(&scene));
    scene.ball = Some(Ball {
        center: scene.camera.target + Vec3::new(-0.7, 0.5, 0.2),
        radius: 0.06,
        engaged: true,
    });
    let sunny = render(&renderer, &scene, SIZE);
    let changed = sunny.iter().zip(&screen).filter(|(a, b)| a != b).count();
    assert!((60..4000).contains(&changed), "{changed}");
    assert_eq!(export(&scene), image);
}

#[test]
fn a_picture_behind_shows_through_the_empty_parts() {
    let renderer = renderer();
    let mut scene = neutral_scene();
    let opaque = render(&renderer, &scene, SIZE);
    scene.see_through = true;
    let pixels = render(&renderer, &scene, SIZE);
    assert_eq!(pixels[0], [0; 4]);
    let middle = (SIZE.y / 2 * SIZE.x + SIZE.x / 2) as usize;
    assert_eq!(pixels[middle], opaque[middle]);
    let is_sound = |pixel: &[u8; 4]| pixel[..3].iter().all(|color| *color <= pixel[3]);
    assert!(pixels.iter().all(is_sound));
}

#[test]
fn the_sun_map_is_drawn_again_only_when_a_shadow_moves() {
    let mut renderer = with_slots(1);
    let mut scene = neutral_scene();
    let first = render(&renderer, &scene, SIZE);
    let place = |renderer: &SceneRenderer| {
        let cast = renderer.cast.borrow();
        cast.as_ref().map(|cast| cast.bones.as_ptr())
    };
    let drawn = place(&renderer);
    scene.camera.yaw += 0.4;
    render(&renderer, &scene, SIZE);
    assert_eq!(place(&renderer), drawn);

    scene.camera.yaw -= 0.4;
    for change in [Bone::HandLeft, Bone::Head] {
        let mut moved = scene.clone();
        moved.actors[0].bones[change.index()].translation.z += 0.3;
        let after = render(&renderer, &moved, SIZE);
        let fresh = with_slots(1);
        assert_eq!(after, render(&fresh, &moved, SIZE));
    }
    assert_eq!(render(&renderer, &scene, SIZE), first);

    let mut large = Proportions::default();
    large.head.width = 1.4;
    renderer.update_shape(0, &mannequin::build(&large));
    let mut fresh = with_slots(1);
    fresh.update_shape(0, &mannequin::build(&large));
    let after = render(&renderer, &scene, SIZE);
    assert_eq!(after, render(&fresh, &scene, SIZE));
}

#[test]
fn the_sketch_lets_the_background_through_and_blocks_do_not() {
    let renderer = renderer();
    let size = UVec2::new(300, 400);
    let opaque = |style: Style| {
        let framing = Framing::full(aspect(size));
        let image = renderer.export(&styled(style), framing, size, None);
        let pixels = pixels(&image.unwrap());
        pixels.iter().filter(|pixel| pixel[3] == 255).count()
    };
    let (body, sketch) = (opaque(Style::Construction), opaque(Style::Atari));
    let blocks = opaque(Style::Blocks);
    assert!(sketch * 3 < body, "{sketch} contra {body}");
    assert!(blocks > body * 9 / 10, "{blocks} contra {body}");
}

#[test]
fn hidden_edges_of_the_blocks_show_only_when_asked() {
    let renderer = renderer();
    let mut scene = styled(Style::Blocks);
    scene.look.inks = Inks::all(Vec3::new(0.8, 0.0, 0.0));
    let mut reddish = |covered: f32| {
        scene.look.covered = covered;
        let pixels = render(&renderer, &scene, UVec2::new(450, 600));
        let is_red = |pixel: &&[u8; 4]| pixel[0] > pixel[1].saturating_add(20);
        pixels.iter().filter(is_red).count()
    };
    let (none, some) = (reddish(0.0), reddish(1.0));
    assert!(some > none * 5 / 4, "{some} contra {none}");
}

#[test]
fn blocks_cast_their_own_shadow_on_the_floor() {
    let renderer = with_slots(1);
    let shadow = |style: Style, softness: f32| {
        let mut scene = styled(style);
        scene.floor.shadow = true;
        scene.light.softness = softness;
        scene.camera.pitch = 0.6;
        let size = UVec2::new(300, 300);
        let image = renderer.export(&scene, Framing::full(1.0), size, None);
        let pixels = pixels(&image.unwrap());
        let is_shadow = |pixel: &[u8; 4]| pixel[0] < 12 && (20..200).contains(&pixel[3]);
        pixels.iter().map(is_shadow).collect::<Vec<bool>>()
    };
    for softness in [0.0, 0.3] {
        let (body, blocks) = (
            shadow(Style::Flat, softness),
            shadow(Style::Blocks, softness),
        );
        let count = blocks.iter().filter(|is_shadow| **is_shadow).count();
        let moved = blocks.iter().zip(&body).filter(|(a, b)| a != b).count();
        assert!(count > 200 && moved > 40, "{count} {moved}");
    }
}
