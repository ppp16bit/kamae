use std::cell::RefCell;
use std::rc::Rc;

use bytemuck::{Pod, Zeroable};
use glam::{Affine3A, IVec4, Mat4, UVec2, Vec2, Vec3, Vec4};
use wgpu::util::DeviceExt;

use crate::core::camera::OrbitCamera;
use crate::core::diagram::{INK, InkVertex, Inks, Look, OUTLINE, Style, Subject};
use crate::core::forms::Forms;
use crate::core::light::Light;
use crate::core::mesh::{Mesh, Surface};
use crate::core::openpose::{Sheet, Stamp};
use crate::core::skeleton::{Bone, Guides};
use crate::core::version::Version;
use crate::export::Image;
use crate::mannequin::Part;

const SCENE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;
const SUN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const OUTPUT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SAMPLES: u32 = 4;
const TILE: u32 = 2048;

const TRANSPARENT: Vec4 = Vec4::ZERO;
pub const GRAY: Vec3 = Vec3::new(0.13, 0.13, 0.135);
const LIGHT_SQUARE: Vec3 = Vec3::splat(0.80);
const DARK_SQUARE: Vec3 = Vec3::splat(0.55);
const DARK_BACKDROP: f32 = 0.08;
const GRID_OPACITY: f32 = 0.45;
const SUN_MAP: u32 = 2048;
const CASTERS: [u32; 6] = [
    Surface::Body as u32,
    Surface::Joint as u32,
    Surface::Waist as u32,
    Surface::Face as u32,
    Surface::Block as u32,
    Surface::Knob as u32,
];
const BONE_ROOM: f32 = 0.24;
const SOFTEST_EDGE: f32 = 0.6;
const FLOOR_RADIUS: f32 = 4.0;
const FARTHEST_SHADOW: f32 = 18.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GpuVertex {
    position: [f32; 3],
    normal: [f32; 3],
    surface: u32,
    bone: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_projection: Mat4,
    eye: Vec4,
    to_light: Vec4,
    fill: Vec4,
    mode: IVec4,
    screen: Vec4,
    ball: Vec4,
    ghost: Vec4,
    floor: Vec4,
    grid_ink: Vec4,
    shadow: Vec4,
    crop: Vec4,
    right: Vec4,
    up: Vec4,
    forward: Vec4,
    reach: Vec4,
    sun: Mat4,
    sun_shape: Vec4,
    sun_reach: Vec4,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GpuActor {
    highlight: IVec4,
    contour_ink: Vec4,
    volume_ink: Vec4,
    flat_fills: [Vec4; Bone::COUNT],
    bones: [Mat4; Bone::COUNT],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GpuInk {
    position: [f32; 3],
    color: [f32; 3],
}

impl GpuInk {
    fn new(position: Vec3, color: Vec3) -> Self {
        Self {
            position: position.to_array(),
            color: color.to_array(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GpuBackground {
    color: Vec4,
    other_squares: Vec4,
    inset: Vec4,
    inset_color: Vec4,
    options: Vec4,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Backdrop {
    Solid(Vec3),
    Checker,
}

impl Backdrop {
    pub fn average(self) -> Vec3 {
        match self {
            Self::Solid(color) => color,
            Self::Checker => LIGHT_SQUARE.midpoint(DARK_SQUARE),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Floor {
    pub grid: bool,
    pub shadow: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inset {
    pub half: Vec2,
    pub color: Vec3,
}

impl GpuBackground {
    fn plain(color: Option<Vec3>) -> Self {
        let color = color.map_or(TRANSPARENT, |color| color.extend(1.0));
        Self {
            color,
            other_squares: color,
            inset: Vec4::ZERO,
            inset_color: TRANSPARENT,
            options: Vec4::ZERO,
        }
    }

    fn behind(scene: &Scene, size: UVec2) -> Self {
        if let Some(color) = scene.version.background() {
            return Self::plain(Some(color));
        }
        if scene.see_through {
            return Self {
                options: Vec4::X,
                ..Self::plain(None)
            };
        }
        let mut background = match scene.backdrop {
            Backdrop::Solid(color) => Self::plain(Some(color)),
            Backdrop::Checker => Self {
                other_squares: DARK_SQUARE.extend(1.0),
                ..Self::plain(Some(LIGHT_SQUARE))
            },
        };
        if let Some(inset) = scene.inset {
            let middle = size.as_vec2() / 2.0;
            let half = middle * inset.half;
            background.inset = Vec4::from((middle - half, middle + half));
            background.inset_color = inset.color.extend(1.0);
        }
        background
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Actor {
    pub bones: [Affine3A; Bone::COUNT],
    pub guides: Guides,
    pub forms: Rc<Forms>,
    pub inks: Option<Inks>,
    pub selected: Option<Bone>,
    pub hovered: Option<Bone>,
}

impl Actor {
    fn place(&self) -> Vec2 {
        let place = self.bones[Bone::Pelvis.index()].translation;
        Vec2::new(place.x, place.z)
    }

    fn unmarked(&self) -> Self {
        Self {
            selected: None,
            hovered: None,
            ..self.clone()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item {
    pub place: Affine3A,
    pub color: Vec3,
    pub radius: f32,
    pub selected: bool,
    pub hovered: bool,
}

impl Item {
    fn unmarked(&self) -> Self {
        Self {
            selected: false,
            hovered: false,
            ..*self
        }
    }

    fn uniforms(&self, look: &Look) -> GpuActor {
        let color = match look.style {
            Style::Construction => Vec3::ONE,
            _ => self.color,
        };
        let marked = |is_marked: bool| if is_marked { 0 } else { -1 };
        GpuActor {
            highlight: IVec4::new(marked(self.selected), marked(self.hovered), 1, 0),
            contour_ink: look.inks.contour.extend(1.0),
            volume_ink: look.inks.volume.extend(1.0),
            flat_fills: [color.extend(1.0); Bone::COUNT],
            bones: [Mat4::from(self.place); Bone::COUNT],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    pub camera: OrbitCamera,
    pub light: Light,
    pub actors: Vec<Actor>,
    pub items: Vec<Item>,
    pub notes: Vec<InkVertex>,
    pub look: Look,
    pub backdrop: Backdrop,
    pub floor: Floor,
    pub inset: Option<Inset>,
    pub version: Version,
    pub frame: Vec2,
    pub ball: Option<Ball>,
    pub see_through: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ball {
    pub center: Vec3,
    pub radius: f32,
    pub engaged: bool,
}

impl Scene {
    fn unmarked_actors(&self) -> Vec<Actor> {
        self.actors.iter().map(Actor::unmarked).collect()
    }

    fn unmarked_items(&self) -> Vec<Item> {
        self.items.iter().map(Item::unmarked).collect()
    }

    fn floor_disc(&self) -> Vec3 {
        let items = || self.items.iter().map(|item| item.place.translation);
        let items = || items().map(|place| Vec2::new(place.x, place.z));
        let places = || self.actors.iter().map(Actor::place).chain(items());
        let middle = places().sum::<Vec2>() / places().count().max(1) as f32;
        let spread = places().map(|place| place.distance(middle));
        middle.extend(FLOOR_RADIUS + spread.fold(0.0, f32::max))
    }

    fn drawn(&self) -> Self {
        let plain = |ink: Vec3| Self {
            actors: self
                .unmarked_actors()
                .into_iter()
                .map(|actor| Actor {
                    inks: None,
                    ..actor
                })
                .collect(),
            items: self.unmarked_items(),
            notes: Vec::new(),
            floor: Floor::default(),
            ball: None,
            look: Look {
                inks: Inks::all(ink),
                ..Look::default()
            },
            ..self.clone()
        };
        match self.version {
            Version::Screen => self.clone(),
            Version::Edges => plain(Vec3::ONE),
            _ => plain(INK),
        }
    }

    fn paint_code(&self) -> i32 {
        const FIRST_VERSION: i32 = 6;
        match self.version {
            Version::Screen => self.look.style as i32,
            Version::Shaded => FIRST_VERSION,
            Version::Depth => FIRST_VERSION + 1,
            Version::Normals => FIRST_VERSION + 2,
            Version::Edges | Version::Skeleton => FIRST_VERSION + 3,
        }
    }

    fn has_outline(&self) -> bool {
        match self.version {
            Version::Screen => matches!(
                self.look.style,
                Style::Flat | Style::Construction | Style::Blocks
            ),
            Version::Shaded | Version::Edges => true,
            Version::Skeleton | Version::Depth | Version::Normals => false,
        }
    }

    fn reach(&self) -> Vec2 {
        let (eye, forward) = (self.camera.eye(), self.camera.forward());
        let mut span = Vec2::new(f32::MAX, f32::MIN);
        for actor in &self.actors {
            for (place, radius) in actor.bones.iter().zip(actor.guides.joint_radii) {
                let away = (Vec3::from(place.translation) - eye).dot(forward);
                let body = radius * 1.6;
                span = Vec2::new(span.x.min(away - body), span.y.max(away + body));
            }
        }
        for item in &self.items {
            let away = (Vec3::from(item.place.translation) - eye).dot(forward);
            span = Vec2::new(
                span.x.min(away - item.radius),
                span.y.max(away + item.radius),
            );
        }
        Vec2::new(span.x.max(0.0), span.y.max(0.001))
    }

    fn sun_box(&self) -> SunBox {
        let toward = self.light.casting();
        let right = Vec3::Y.cross(toward).try_normalize().unwrap_or(Vec3::X);
        let up = toward.cross(right);
        let seen = |point: Vec3| Vec3::new(point.dot(right), point.dot(up), -point.dot(toward));
        let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
        let mut include = |place: Vec3, room: f32| {
            low = low.min(seen(place) - room);
            high = high.max(seen(place) + room);
        };
        for bone in self.actors.iter().flat_map(|actor| &actor.bones) {
            include(bone.translation.into(), BONE_ROOM);
        }
        for item in &self.items {
            include(item.place.translation.into(), item.radius);
        }
        if low.x > high.x {
            (low, high) = (Vec3::NEG_ONE, Vec3::ONE);
        }
        let (middle, size) = ((low + high) / 2.0, high - low);
        let width = size.x.max(size.y);
        let rows = Mat4::from_cols(
            right.extend(0.0),
            up.extend(0.0),
            (-toward).extend(0.0),
            Vec4::W,
        )
        .transpose();
        let scale = Vec3::new(2.0 / width, 2.0 / width, 1.0 / size.z);
        let origin = Vec3::new(middle.x, middle.y, low.z);
        SunBox {
            matrix: Mat4::from_scale(scale) * Mat4::from_translation(-origin) * rows,
            width,
            depth: size.z,
        }
    }

    fn shades_bodies(&self) -> bool {
        let is_shaded = match self.version {
            Version::Screen => matches!(
                self.look.style,
                Style::Clay | Style::Flat | Style::Construction | Style::Blocks
            ),
            version => version == Version::Shaded,
        };
        is_shaded && self.light.on_bodies() > 0.0
    }

    pub fn visible_floor(&self) -> Floor {
        let seen_from_above = self.camera.eye().y > 0.0;
        if self.look.style == Style::Silhouette || !seen_from_above {
            return Floor::default();
        }
        Floor {
            grid: self.floor.grid,
            shadow: self.floor.shadow && self.light.is_up() && self.light.strength > 0.0,
        }
    }

    fn grid_ink(&self, background: Option<Vec3>) -> Vec3 {
        let behind = background
            .or(self.inset.map(|inset| inset.color))
            .unwrap_or(match self.backdrop {
                Backdrop::Solid(color) => color,
                Backdrop::Checker => LIGHT_SQUARE,
            });
        if behind.element_sum() / 3.0 > DARK_BACKDROP {
            Vec3::ZERO
        } else {
            Vec3::ONE
        }
    }
}

struct SunBox {
    matrix: Mat4,
    width: f32,
    depth: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Framing {
    pub aspect: f32,
    pub center: Vec2,
    pub half: Vec2,
}

impl Framing {
    pub fn full(aspect: f32) -> Self {
        Self {
            aspect,
            center: Vec2::ZERO,
            half: Vec2::ONE,
        }
    }

    fn part(&self, center: Vec2, half: Vec2) -> Self {
        Self {
            aspect: self.aspect,
            center: self.center + self.half * center,
            half: self.half * half,
        }
    }

    fn view_projection(&self, camera: &OrbitCamera) -> Mat4 {
        let scale = self.half.recip();
        let shift = -self.center * scale;
        let crop = Mat4::from_cols(
            Vec4::X * scale.x,
            Vec4::Y * scale.y,
            Vec4::Z,
            Vec3::ZERO.with_x(shift.x).with_y(shift.y).extend(1.0),
        );
        crop * camera.view_projection(self.aspect)
    }
}

pub struct SceneRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    scene_pipeline: wgpu::RenderPipeline,
    outline_pipeline: wgpu::RenderPipeline,
    ink_pipeline: wgpu::RenderPipeline,
    stamp_pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    floor_pipeline: wgpu::RenderPipeline,
    covered_pipeline: wgpu::RenderPipeline,
    ball_pipeline: wgpu::RenderPipeline,
    veil_pipeline: wgpu::RenderPipeline,
    cast_pipeline: wgpu::RenderPipeline,
    ghost_pipeline: wgpu::RenderPipeline,
    sun_map: wgpu::TextureView,
    sun_bind_group: wgpu::BindGroup,
    grid_pipeline: wgpu::RenderPipeline,
    output_pipeline: wgpu::RenderPipeline,
    globals: wgpu::Buffer,
    globals_bind_group: wgpu::BindGroup,
    background: wgpu::Buffer,
    actor_layout: wgpu::BindGroupLayout,
    slots: Vec<Slot>,
    item_slots: Vec<Slot>,
    indices: Indices,
    cast: RefCell<Option<Cast>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quality {
    Screen,
    Export,
}

#[derive(PartialEq)]
struct Cast {
    is_blocky: bool,
    sun: Mat4,
    bones: Vec<[Affine3A; Bone::COUNT]>,
    items: Vec<Affine3A>,
}

#[derive(Clone)]
struct Indices {
    all: wgpu::Buffer,
    casters: Option<wgpu::Buffer>,
}

struct Slot {
    vertices: wgpu::Buffer,
    indices: Indices,
    uniforms: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

pub struct RenderTarget {
    size: UVec2,
    multisampled: wgpu::TextureView,
    depth: wgpu::TextureView,
    scene: wgpu::TextureView,
    scene_bind_group: wgpu::BindGroup,
    output: wgpu::Texture,
}

impl RenderTarget {
    pub fn size(&self) -> UVec2 {
        self.size
    }

    pub fn output_view(&self) -> wgpu::TextureView {
        self.output.create_view(&Default::default())
    }
}

impl SceneRenderer {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, parts: &[Part]) -> Self {
        let globals = uniform_buffer(&device, "globals", size_of::<Globals>());
        let background = uniform_buffer(&device, "background", size_of::<GpuBackground>());

        let [
            scene_pipeline,
            outline_pipeline,
            ink_pipeline,
            stamp_pipeline,
            shadow_pipeline,
            floor_pipeline,
            grid_pipeline,
            covered_pipeline,
            ball_pipeline,
            veil_pipeline,
            cast_pipeline,
            ghost_pipeline,
        ] = scene_pipelines(&device);
        let (sun_map, sun_bind_group) = sun_map(&device, &scene_pipeline.get_bind_group_layout(2));
        let output_pipeline = output_pipeline(&device);
        let globals_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &scene_pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });

        let actor_layout = scene_pipeline.get_bind_group_layout(1);
        let mut indices: Vec<u32> = Vec::new();
        let mut offset = 0;
        for part in parts {
            for mesh in [&part.mesh, &part.blocks] {
                indices.extend(mesh.indices.iter().map(|index| index + offset));
                offset += mesh.vertices.len() as u32;
            }
        }
        let indices = Indices::new(&device, &gpu_vertices(parts), &indices);

        let mut renderer = Self {
            device,
            queue,
            scene_pipeline,
            outline_pipeline,
            ink_pipeline,
            stamp_pipeline,
            shadow_pipeline,
            floor_pipeline,
            covered_pipeline,
            ball_pipeline,
            veil_pipeline,
            cast_pipeline,
            ghost_pipeline,
            sun_map,
            sun_bind_group,
            grid_pipeline,
            output_pipeline,
            globals,
            globals_bind_group,
            background,
            actor_layout,
            slots: Vec::new(),
            item_slots: Vec::new(),
            indices,
            cast: RefCell::new(None),
        };
        renderer.update_shape(0, parts);
        renderer
    }

    pub fn update_shape(&mut self, index: usize, parts: &[Part]) {
        self.cast.replace(None);
        let vertices = gpu_vertices(parts);
        let contents = bytemuck::cast_slice(&vertices);
        if let Some(slot) = self.slots.get(index) {
            self.queue.write_buffer(&slot.vertices, 0, contents);
            return;
        }
        let slot = self.slot(contents, self.indices.clone());
        self.slots.push(slot);
    }

    pub fn update_item(&mut self, index: usize, mesh: &Mesh) {
        self.cast.replace(None);
        let vertices: Vec<GpuVertex> = mesh_vertices(mesh, Bone::Root).collect();
        let indices = Indices::new(&self.device, &vertices, &mesh.indices);
        let slot = self.slot(bytemuck::cast_slice(&vertices), indices);
        match self.item_slots.get_mut(index) {
            Some(old) => *old = slot,
            None => self.item_slots.push(slot),
        }
    }

    fn slot(&self, vertices: &[u8], indices: Indices) -> Slot {
        let vertices = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("vertices"),
                contents: vertices,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            });
        let uniforms = uniform_buffer(&self.device, "actor", size_of::<GpuActor>());
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("actor"),
            layout: &self.actor_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        Slot {
            vertices,
            indices,
            uniforms,
            bind_group,
        }
    }

    pub fn create_target(&self, size: UVec2) -> RenderTarget {
        let size = self.supported_size(size);
        let texture = |label, format, sample_count, usage| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size.x,
                    height: size.y,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
                view_formats: &[],
            })
        };
        let view = |texture: wgpu::Texture| texture.create_view(&Default::default());

        let none = wgpu::TextureUsages::empty();
        let sampled = wgpu::TextureUsages::TEXTURE_BINDING;
        let scene = view(texture("scene", SCENE_FORMAT, 1, sampled));
        let scene_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene"),
            layout: &self.output_pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&scene),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.background.as_entire_binding(),
                },
            ],
        });
        RenderTarget {
            size,
            multisampled: view(texture("multisampled", SCENE_FORMAT, SAMPLES, none)),
            depth: view(texture("depth", DEPTH_FORMAT, SAMPLES, none)),
            scene,
            scene_bind_group,
            output: texture(
                "output",
                OUTPUT_FORMAT,
                1,
                sampled | wgpu::TextureUsages::COPY_SRC,
            ),
        }
    }

    pub fn supported_size(&self, size: UVec2) -> UVec2 {
        size.clamp(
            UVec2::ONE,
            UVec2::splat(self.device.limits().max_texture_dimension_2d),
        )
    }

    pub fn render(&self, target: &RenderTarget, scene: &Scene) {
        let aspect = target.size.x as f32 / target.size.y as f32;
        let background = GpuBackground::behind(scene, target.size);
        let grid_ink = scene.grid_ink(None);
        let framing = Framing::full(aspect);
        self.draw(
            target,
            scene,
            framing,
            background,
            grid_ink,
            Quality::Screen,
        );
    }

    pub fn export(
        &self,
        scene: &Scene,
        framing: Framing,
        size: UVec2,
        background: Option<Vec3>,
    ) -> Result<Image, String> {
        self.export_in_tiles(scene, framing, size, background, TILE)
    }

    fn export_in_tiles(
        &self,
        scene: &Scene,
        framing: Framing,
        size: UVec2,
        background: Option<Vec3>,
        tile: u32,
    ) -> Result<Image, String> {
        let scene = Scene {
            actors: scene.unmarked_actors(),
            items: scene.unmarked_items(),
            frame: framing.half,
            ball: None,
            ..scene.clone()
        };
        let background = scene.version.background().or(background);
        let target = self.create_target(size.min(UVec2::splat(tile)));
        let tile = target.size;
        let row_bytes = (tile.x * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: u64::from(row_bytes) * u64::from(tile.y),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut image = Image::new(size);
        for top in (0..size.y).step_by(tile.y as usize) {
            for left in (0..size.x).step_by(tile.x as usize) {
                let corner = UVec2::new(left, top);
                let half = tile.as_vec2() / size.as_vec2();
                let middle = (corner.as_vec2() * 2.0 + tile.as_vec2()) / size.as_vec2();
                let center = Vec2::new(middle.x - 1.0, 1.0 - middle.y);
                let grid_ink = scene.grid_ink(background);
                let background = GpuBackground::plain(background);
                let framing = framing.part(center, half);
                self.draw(
                    &target,
                    &scene,
                    framing,
                    background,
                    grid_ink,
                    Quality::Export,
                );
                self.read_tile(&target, &buffer, row_bytes, corner, &mut image)?;
            }
        }
        Ok(image)
    }

    fn read_tile(
        &self,
        target: &RenderTarget,
        buffer: &wgpu::Buffer,
        row_bytes: u32,
        corner: UVec2,
        image: &mut Image,
    ) -> Result<(), String> {
        let covered = target.size.min(image.size - corner);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.output.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row_bytes),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: covered.x,
                height: covered.y,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);

        buffer.map_async(wgpu::MapMode::Read, .., |_| {});
        let failed =
            |error: &dyn std::fmt::Display| format!("a GPU não devolveu a imagem: {error}");
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            })
            .map_err(|error| failed(&error))?;
        {
            let bytes = buffer
                .get_mapped_range(..)
                .map_err(|error| failed(&error))?;
            let rows = bytes.chunks_exact(row_bytes as usize);
            for (row, line) in rows.take(covered.y as usize).enumerate() {
                let start = corner + UVec2::new(0, row as u32);
                image.write_row(start, &line[..covered.x as usize * 4]);
            }
        }
        buffer.unmap();
        Ok(())
    }

    fn draw(
        &self,
        target: &RenderTarget,
        scene: &Scene,
        framing: Framing,
        background: GpuBackground,
        grid_ink: Vec3,
        quality: Quality,
    ) {
        let scene = &scene.drawn();
        let floor = scene.visible_floor();
        let disc = scene.floor_disc();
        let (right, up) = scene.camera.sides();
        let slope = scene.light.slope();
        let sun = scene.sun_box();
        let shades_bodies = scene.shades_bodies();
        let is_soft = scene.light.spread() > 0.0;
        let subjects: Vec<Subject> = scene
            .actors
            .iter()
            .map(|actor| Subject {
                bones: &actor.bones,
                guides: &actor.guides,
                forms: &actor.forms,
                camera: &scene.camera,
                look: Look {
                    inks: actor.inks.unwrap_or(scene.look.inks),
                    ..scene.look
                },
                selected: actor.selected,
                hovered: actor.hovered,
            })
            .collect();
        let is_skeleton = scene.version == Version::Skeleton;
        let gpu_stamp = |stamp: Stamp| GpuInk::new(stamp.position.extend(0.0), stamp.color);
        let ink: Vec<GpuInk> = if is_skeleton {
            let mut sheets: Vec<Sheet> = scene
                .actors
                .iter()
                .map(|actor| Sheet {
                    bones: &actor.bones,
                    guides: &actor.guides,
                    camera: &scene.camera,
                    aspect: framing.aspect,
                    half: scene.frame,
                })
                .collect();
            sheets.sort_by(|a, b| b.distance().total_cmp(&a.distance()));
            sheets
                .iter()
                .flat_map(Sheet::stamps)
                .map(gpu_stamp)
                .collect()
        } else {
            let gpu = |vertex: InkVertex| GpuInk::new(vertex.position, vertex.color);
            subjects.iter().flat_map(Subject::ink).map(gpu).collect()
        };
        let mut covered: Vec<GpuInk> = Vec::new();
        let mut covered_ranges = Vec::new();
        if !is_skeleton {
            for subject in &subjects {
                let first = covered.len() as u32;
                let ink = subject.covered_ink().into_iter();
                covered.extend(ink.map(|vertex| GpuInk::new(vertex.position, vertex.color)));
                covered_ranges.push(first..covered.len() as u32);
            }
        }
        let buffer_of = |ink: &[GpuInk]| {
            (!ink.is_empty()).then(|| {
                self.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("ink"),
                        contents: bytemuck::cast_slice(ink),
                        usage: wgpu::BufferUsages::VERTEX,
                    })
            })
        };
        let (ink_buffer, covered_buffer) = (buffer_of(&ink), buffer_of(&covered));
        let notes = scene.notes.iter();
        let notes = notes.map(|vertex| GpuInk::new(vertex.position, vertex.color));
        let notes: Vec<GpuInk> = notes.collect();
        let note_buffer = buffer_of(&notes);
        self.queue
            .write_buffer(&self.background, 0, bytemuck::bytes_of(&background));
        self.queue.write_buffer(
            &self.globals,
            0,
            bytemuck::bytes_of(&Globals {
                view_projection: framing.view_projection(&scene.camera),
                eye: scene.camera.eye().extend(1.0),
                to_light: scene.light.direction().extend(0.0),
                fill: Vec4::splat(scene.light.fill),
                mode: IVec4::new(
                    scene.paint_code(),
                    i32::from(scene.look.show_volume),
                    i32::from(quality == Quality::Export),
                    0,
                ),
                screen: Vec4::new(
                    framing.half.x * framing.aspect,
                    framing.half.y,
                    2.0 * OUTLINE * scene.look.thickness,
                    0.0,
                ),
                ball: scene
                    .ball
                    .map_or(Vec4::ZERO, |ball| ball.center.extend(ball.radius)),
                ghost: Vec4::new(
                    scene.look.covered,
                    scene.light.softness * SOFTEST_EDGE,
                    f32::from(u8::from(scene.ball.is_some_and(|ball| ball.engaged))),
                    if scene.light.is_up() { 1.0 } else { 0.35 },
                ),
                floor: disc.extend(target.size.y as f32 / framing.half.y),
                grid_ink: grid_ink.extend(GRID_OPACITY),
                shadow: slope.extend(scene.light.on_floor()),
                crop: Vec4::from((framing.center, framing.half)),
                right: right.extend(0.0),
                up: up.extend(0.0),
                forward: scene.camera.forward().extend(0.0),
                reach: scene.reach().extend(0.0).extend(0.0),
                sun: sun.matrix,
                sun_shape: Vec4::new(
                    sun.depth,
                    sun.width,
                    scene.light.spread(),
                    if shades_bodies {
                        scene.light.on_bodies()
                    } else {
                        0.0
                    },
                ),
                sun_reach: Vec4::splat(disc.z + FARTHEST_SHADOW),
            }),
        );
        for (slot, subject) in self.slots.iter().zip(&subjects) {
            let actor = GpuActor {
                highlight: IVec4::new(
                    highlight_index(subject.selected),
                    highlight_index(subject.hovered),
                    0,
                    0,
                ),
                contour_ink: subject.look.inks.contour.extend(1.0),
                volume_ink: subject.look.inks.volume.extend(1.0),
                flat_fills: subject
                    .fills()
                    .map(|fill| fill.map_or(Vec4::ZERO, |color| color.extend(1.0))),
                bones: subject.bones.map(Mat4::from),
            };
            let bytes = bytemuck::bytes_of(&actor);
            self.queue.write_buffer(&slot.uniforms, 0, bytes);
        }
        for (slot, item) in self.item_slots.iter().zip(&scene.items) {
            let uniforms = item.uniforms(&scene.look);
            let bytes = bytemuck::bytes_of(&uniforms);
            self.queue.write_buffer(&slot.uniforms, 0, bytes);
        }
        let bodies = self.slots.iter().take(subjects.len());
        let items = self.item_slots.iter().take(scene.items.len());
        let slots: Vec<&Slot> = bodies.chain(items).collect();

        type Pick = fn(&Indices) -> Option<&wgpu::Buffer>;
        let all: Pick = |indices| Some(&indices.all);
        let casters: Pick = |indices| indices.casters.as_ref();
        let draw = |pass: &mut wgpu::RenderPass, pipeline: &wgpu::RenderPipeline, pick: Pick| {
            pass.set_pipeline(pipeline);
            for (index, slot) in slots.iter().enumerate() {
                let Some(indices) = pick(&slot.indices) else {
                    continue;
                };
                let owner = if index < subjects.len() { index + 1 } else { 0 };
                pass.set_stencil_reference(owner as u32);
                pass.set_bind_group(1, &slot.bind_group, &[]);
                pass.set_vertex_buffer(0, slot.vertices.slice(..));
                pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                let count = indices.size() / size_of::<u32>() as u64;
                pass.draw_indexed(0..count as u32, 0, 0..1);
            }
        };

        let mut encoder = self.device.create_command_encoder(&Default::default());
        let is_blocky = scene.version == Version::Screen && scene.look.style == Style::Blocks;
        let cast = Cast {
            is_blocky,
            sun: sun.matrix,
            bones: scene.actors.iter().map(|actor| actor.bones).collect(),
            items: scene.items.iter().map(|item| item.place).collect(),
        };
        let needs_sun = shades_bodies || (floor.shadow && is_soft);
        if needs_sun && self.cast.borrow().as_ref() != Some(&cast) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sun"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.sun_map,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            draw(&mut pass, &self.cast_pipeline, casters);
            self.cast.replace(Some(cast));
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.multisampled,
                    depth_slice: None,
                    resolve_target: Some(&target.scene),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Discard,
                    }),
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            pass.set_bind_group(1, &self.slots[0].bind_group, &[]);
            pass.set_bind_group(2, &self.sun_bind_group, &[]);
            if floor.shadow && is_soft {
                pass.set_pipeline(&self.floor_pipeline);
                pass.draw(0..4, 0..1);
            } else if floor.shadow {
                draw(&mut pass, &self.shadow_pipeline, casters);
            }
            if floor.grid {
                pass.set_pipeline(&self.grid_pipeline);
                pass.draw(0..4, 0..1);
            }
            if !is_skeleton {
                draw(&mut pass, &self.scene_pipeline, all);
            }
            if scene.has_outline() {
                draw(&mut pass, &self.outline_pipeline, all);
            }
            if is_blocky && scene.look.covered > 0.0 {
                draw(&mut pass, &self.ghost_pipeline, all);
            }
            if let Some(buffer) = &covered_buffer {
                pass.set_pipeline(&self.covered_pipeline);
                pass.set_vertex_buffer(0, buffer.slice(..));
                for (index, range) in covered_ranges.iter().enumerate() {
                    pass.set_stencil_reference(index as u32 + 1);
                    pass.draw(range.clone(), 0..1);
                }
            }
            if let Some(buffer) = &ink_buffer {
                pass.set_pipeline(if is_skeleton {
                    &self.stamp_pipeline
                } else {
                    &self.ink_pipeline
                });
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..ink.len() as u32, 0..1);
            }
            if let Some(buffer) = &note_buffer {
                pass.set_pipeline(&self.ink_pipeline);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..notes.len() as u32, 0..1);
            }
            if scene.ball.is_some() {
                for pipeline in [&self.ball_pipeline, &self.veil_pipeline] {
                    pass.set_pipeline(pipeline);
                    pass.draw(0..4, 0..1);
                }
            }
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("output"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.output_view(),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.output_pipeline);
            pass.set_bind_group(0, &target.scene_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
    }
}

fn gpu_vertices(parts: &[Part]) -> Vec<GpuVertex> {
    parts
        .iter()
        .flat_map(|part| [&part.mesh, &part.blocks].map(|mesh| mesh_vertices(mesh, part.bone)))
        .flatten()
        .collect()
}

fn mesh_vertices(mesh: &Mesh, bone: Bone) -> impl Iterator<Item = GpuVertex> {
    mesh.vertices.iter().map(move |vertex| GpuVertex {
        position: vertex.position.to_array(),
        normal: vertex.normal.to_array(),
        surface: vertex.surface as u32,
        bone: bone as u32,
    })
}

impl Indices {
    fn new(device: &wgpu::Device, vertices: &[GpuVertex], all: &[u32]) -> Self {
        let casts =
            |triangle: &&[u32; 3]| CASTERS.contains(&vertices[triangle[0] as usize].surface);
        let triangles = all.as_chunks::<3>().0.iter().filter(casts);
        let casters: Vec<u32> = triangles.flatten().copied().collect();
        Self {
            all: index_buffer(device, all),
            casters: (!casters.is_empty()).then(|| index_buffer(device, &casters)),
        }
    }
}

fn index_buffer(device: &wgpu::Device, indices: &[u32]) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("indices"),
        contents: bytemuck::cast_slice(indices),
        usage: wgpu::BufferUsages::INDEX,
    })
}

fn highlight_index(bone: Option<Bone>) -> i32 {
    bone.map_or(-1, |bone| bone.index() as i32)
}

fn uniform_buffer(device: &wgpu::Device, label: &str, size: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

#[derive(Clone, Copy)]
enum Layer {
    Solid,
    Outline,
    Ink,
    Stamp,
    Shadow,
    Floor,
    Grid,
    Covered,
    Ball,
    Veil,
}

fn scene_pipelines(device: &wgpu::Device) -> [wgpu::RenderPipeline; 12] {
    let shader = device.create_shader_module(wgpu::include_wgsl!("scene.wgsl"));
    let uniform = |name| {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(name),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        })
    };
    let (globals, actor) = (uniform("globals"), uniform("actor"));
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("scene"),
        bind_group_layouts: &[Some(&globals), Some(&actor), Some(&sun_layout(device))],
        immediate_size: 0,
    });
    let cast_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("cast"),
        bind_group_layouts: &[Some(&globals), Some(&actor)],
        immediate_size: 0,
    });
    let shapes = wgpu::VertexBufferLayout {
        array_stride: size_of::<GpuVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Uint32, 3 => Uint32],
    };
    let ink = wgpu::VertexBufferLayout {
        array_stride: size_of::<GpuInk>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3],
    };
    let pipeline = |name: &str, vertices: Option<&wgpu::VertexBufferLayout>, layer: Layer| {
        let buffers: Vec<_> = vertices
            .map(|layout| Some(layout.clone()))
            .into_iter()
            .collect();
        let flat = matches!(
            layer,
            Layer::Stamp | Layer::Shadow | Layer::Floor | Layer::Grid
        );
        let is_over = matches!(layer, Layer::Covered | Layer::Ball | Layer::Veil);
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(name),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some(&format!("vs_{name}")),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: match layer {
                    Layer::Solid => Some(wgpu::Face::Back),
                    Layer::Outline => Some(wgpu::Face::Front),
                    _ => None,
                },
                topology: match layer {
                    Layer::Floor | Layer::Grid | Layer::Ball | Layer::Veil => {
                        wgpu::PrimitiveTopology::TriangleStrip
                    }
                    _ => wgpu::PrimitiveTopology::TriangleList,
                },
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(!flat && !is_over),
                depth_compare: Some(match layer {
                    Layer::Covered | Layer::Veil => wgpu::CompareFunction::Greater,
                    _ if flat => wgpu::CompareFunction::Always,
                    _ => wgpu::CompareFunction::Less,
                }),
                stencil: stencil(layer),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: SAMPLES,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(&format!("fs_{name}")),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: SCENE_FORMAT,
                    blend: (is_over || matches!(layer, Layer::Grid))
                        .then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    };
    let cast = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("cast"),
        layout: Some(&cast_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_cast"),
            compilation_options: Default::default(),
            buffers: &[Some(shapes.clone())],
        },
        primitive: Default::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: SUN_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: None,
        multiview_mask: None,
        cache: None,
    });
    [
        pipeline("main", Some(&shapes), Layer::Solid),
        pipeline("outline", Some(&shapes), Layer::Outline),
        pipeline("ink", Some(&ink), Layer::Ink),
        pipeline("stamp", Some(&ink), Layer::Stamp),
        pipeline("shadow", Some(&shapes), Layer::Shadow),
        pipeline("floor", None, Layer::Floor),
        pipeline("grid", None, Layer::Grid),
        pipeline("covered", Some(&ink), Layer::Covered),
        pipeline("ball", None, Layer::Ball),
        pipeline("veil", None, Layer::Veil),
        cast,
        pipeline("ghost", Some(&shapes), Layer::Covered),
    ]
}

fn stencil(layer: Layer) -> wgpu::StencilState {
    let (compare, pass_op) = match layer {
        Layer::Solid | Layer::Outline => (
            wgpu::CompareFunction::Always,
            wgpu::StencilOperation::Replace,
        ),
        Layer::Covered => (wgpu::CompareFunction::Equal, wgpu::StencilOperation::Zero),
        _ => return wgpu::StencilState::default(),
    };
    let face = wgpu::StencilFaceState {
        compare,
        pass_op,
        ..Default::default()
    };
    wgpu::StencilState {
        front: face,
        back: face,
        read_mask: 0xff,
        write_mask: 0xff,
    }
}

fn sun_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("sun"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                count: None,
            },
        ],
    })
}

fn sun_map(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
) -> (wgpu::TextureView, wgpu::BindGroup) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sun"),
        size: wgpu::Extent3d {
            width: SUN_MAP,
            height: SUN_MAP,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: SUN_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("sun"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        compare: Some(wgpu::CompareFunction::LessEqual),
        ..Default::default()
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("sun"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
        ],
    });
    (view, bind_group)
}

fn output_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::include_wgsl!("output.wgsl"));
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("output"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(OUTPUT_FORMAT.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests;
