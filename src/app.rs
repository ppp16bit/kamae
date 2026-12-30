use eframe::egui;
use glam::{Vec2, Vec3};

use crate::core::camera::OrbitCamera;
use crate::core::diagram::Look;
use crate::core::document::Document;
use crate::core::history::History;
use crate::core::light::Light;
use crate::core::pose::Pose;
use crate::core::posture::Posture;
use crate::core::prop::{Prop, Shape};
use crate::core::skeleton::Bone;
use crate::core::studio::Studio;
use crate::core::version::Version;
use crate::files::{Job, Outcome, Photo};
use crate::render::{Backdrop, Floor, GRAY, Scene};
use crate::ui::export::ExportPanel;
use crate::ui::files::FilePanel;
use crate::ui::kit;
use crate::ui::notes::{Desk, Notes};
use crate::ui::picture::Picture;
use crate::ui::poses::PosePicker;
use crate::ui::posing::Posing;
use crate::ui::shortcuts::{self, Command, Shot};
use crate::ui::sun::Sun;
use crate::ui::viewport::{Projection, Viewport, camera_gestures, camera_keys};
use crate::ui::window;

mod bars;
mod panel;

use panel::Docks;

pub struct App {
    scene: Scene,
    studio: Studio,
    poses: PosePicker,
    posing: Posing,
    sun: Sun,
    notes: Notes,
    picture: Picture,
    history: History<Studio>,
    resizing: Option<Studio>,
    files: FilePanel,
    viewport: Viewport,
    export: ExportPanel,
    view_rect: egui::Rect,
    show_diagnostics: bool,
    status: Option<Result<String, String>>,
    docks: Docks,
    canvas_only: bool,
    show_help: bool,
    frame_count: u64,
}

impl App {
    pub fn new(context: &eframe::CreationContext<'_>) -> Result<Self, String> {
        let render_state = context
            .wgpu_render_state
            .as_ref()
            .ok_or("o eframe não iniciou o wgpu")?;
        kit::dress(&context.egui_ctx);
        let studio = Studio::default();
        let posing = Posing::new(&studio);
        Ok(Self {
            scene: Scene {
                camera: OrbitCamera::default(),
                light: Light::default(),
                actors: posing.actors(&studio),
                items: posing.items(&studio),
                notes: Vec::new(),
                look: Look::default(),
                backdrop: Backdrop::Solid(GRAY),
                floor: Floor {
                    grid: true,
                    shadow: true,
                },
                inset: None,
                version: Version::Screen,
                frame: Vec2::ONE,
                ball: None,
                see_through: false,
            },
            viewport: Viewport::new(render_state, &posing.bodies()[0]),
            studio,
            poses: PosePicker::new(),
            posing,
            sun: Sun::default(),
            notes: Notes::default(),
            picture: Picture::default(),
            history: History::default(),
            resizing: None,
            files: FilePanel::new(&context.egui_ctx),
            export: ExportPanel::new(&context.egui_ctx),
            view_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(850.0, 760.0)),
            show_diagnostics: false,
            status: None,
            docks: Docks::default(),
            canvas_only: false,
            show_help: false,
            frame_count: 0,
        })
    }

    fn finished_jobs(&mut self, ctx: &egui::Context) {
        match self.files.finished() {
            Some(Outcome::Message(message)) => self.status = Some(Ok(message)),
            Some(Outcome::Failed(message)) => self.status = Some(Err(message)),
            Some(Outcome::Photo(photo)) => {
                self.status = Some(Ok(format!("Referência: {}", photo.name)));
                self.picture.put(ctx, photo);
                self.show_picture_tab();
            }
            Some(Outcome::Opened(opened, message)) => {
                self.status = Some(Ok(message));
                self.finish_note();
                self.notes.deselect();
                let before = std::mem::replace(&mut self.studio, opened.studio);
                self.posing.deselect();
                self.posing.dress(&self.studio);
                self.posing.settle(&mut self.studio);
                self.history.record(before, &self.studio);
                self.scene.camera = opened.camera;
                self.scene.light = opened.light;
            }
            None => {}
        }
        if let Some(status) = self.export.finished() {
            self.status = Some(status);
        }
    }

    fn paste_picture(&mut self, ctx: &egui::Context) {
        let pasted = ctx.input(|input| {
            input.events.iter().rev().find_map(|event| match event {
                egui::Event::PasteImage(image) => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = pasted {
            let pixels = image.pixels().iter();
            let photo = Photo {
                size: image.resolution(),
                pixels: pixels
                    .flat_map(|pixel| pixel.to_srgba_unmultiplied())
                    .collect(),
                name: "Imagem colada".to_owned(),
            };
            self.picture.put(ctx, photo);
            self.show_picture_tab();
        }
    }

    fn finish_resizing(&mut self, ctx: &egui::Context) {
        if !ctx.input(|input| input.pointer.primary_down())
            && !ctx.text_edit_focused()
            && let Some(before) = self.resizing.take()
        {
            self.history.record(before, &self.studio);
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let is_busy = self.posing.is_busy() || self.sun.is_held() || self.notes.is_held();
        if is_busy || self.resizing.is_some() {
            return;
        }
        if let Some(command) = shortcuts::pressed(ctx) {
            if command == Command::ShowPanels && self.notes.is_aiming() {
                return;
            }
            if command == Command::CanvasOnly {
                ctx.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
            }
            self.perform(command);
        }
    }

    fn show_canvas_only(&mut self, canvas_only: bool) {
        if canvas_only && !self.canvas_only {
            self.status = None;
        }
        self.canvas_only = canvas_only;
    }

    fn finish_note(&mut self) {
        if let Some(before) = self.notes.finish(&mut self.studio) {
            self.history.record(before, &self.studio);
        }
    }

    fn aim_note(&mut self, was_placing: bool) {
        if !was_placing {
            self.notes.toggle_placing();
        }
        self.posing.deselect();
        self.notes.deselect();
        let hint = "Clique no corpo, num objeto ou no chão para prender a nota; \
                    no vazio, ela fica solta. Esc cancela.";
        self.status = (!was_placing).then(|| Ok(hint.to_owned()));
    }

    fn change_notes(&mut self, change: impl FnOnce(&mut Notes, &mut Studio)) {
        let before = self.studio.clone();
        change(&mut self.notes, &mut self.studio);
        self.history.record(before, &self.studio);
    }

    fn perform(&mut self, command: Command) {
        let was_placing = self.notes.is_placing();
        self.finish_note();
        match command {
            Command::AddNote => self.aim_note(was_placing),
            Command::SelectNote(index) => {
                self.posing.deselect();
                self.notes.select(index);
                self.docks.show_selection();
            }
            Command::Duplicate if self.notes.selected().is_some() => {
                self.change_notes(Notes::duplicate);
            }
            Command::Remove if self.notes.selected().is_some() => {
                self.change_notes(Notes::remove);
            }
            Command::Undo => self.change_cast(|app| app.history.undo(&mut app.studio)),
            Command::Redo => self.change_cast(|app| app.history.redo(&mut app.studio)),
            Command::Activate(index) => {
                self.posing.deselect();
                self.notes.deselect();
                self.change_cast(|app| app.studio.activate(index));
            }
            Command::SelectProp(index) => self.pick_prop(Some(index)),
            Command::AddProp(shape) => self.add_prop(shape),
            Command::Duplicate if self.posing.selected_prop().is_some() => {
                let prop = self.posing.selected_prop();
                self.change_props(|studio, side| studio.duplicate_prop(prop?, side));
            }
            Command::Remove if self.posing.selected_prop().is_some() => {
                let prop = self.posing.selected_prop();
                self.change_props(|studio, _| {
                    studio.remove_prop(prop?);
                    None
                });
            }
            Command::Add => self.recast(Studio::add),
            Command::Duplicate => self.recast(Studio::duplicate),
            Command::Remove => self.recast(|studio, _| studio.remove()),
            Command::Mirror => self.change_studio(|_, studio| studio.mirror()),
            Command::Look(view) => self.scene.camera.look_from(view),
            Command::Recenter => {
                let height = self.posing.body(&self.studio).skeleton.standing_height();
                self.scene.camera = OrbitCamera::framing(height);
                if self.studio.figures().len() > 1 || !self.studio.props().is_empty() {
                    self.perform(Command::Frame(Shot::Everyone));
                }
            }
            Command::Frame(Shot::Everyone) => {
                let points = self.posing.all_points(&self.studio);
                let room = self.export.room(self.view_rect);
                self.scene.camera.frame(&points, room);
            }
            Command::Frame(shot) => {
                let prop = self.posing.selected_prop();
                let points = match prop.filter(|_| shot == Shot::Selected) {
                    Some(prop) => self.posing.prop_points(&self.studio, prop),
                    None => {
                        let bones = shot.bones(self.posing.selected());
                        self.posing.active_points(&self.studio, &bones)
                    }
                };
                let room = self.export.room(self.view_rect);
                self.scene.camera.frame(&points, room);
            }
            Command::CanvasOnly => self.show_canvas_only(!self.canvas_only),
            Command::ToggleSun => self.sun.shown = !self.sun.shown,
            Command::ShowPanels => self.show_canvas_only(false),
            Command::CopyImage => self.export.copy(),
            Command::SavePose => self.files.start(Job::Save(Box::new(self.document()))),
            Command::OpenPose => self.files.start(Job::Open),
            Command::OpenPicture => self.files.start(Job::OpenPhoto),
        }
    }

    fn change_pose(&mut self, change: impl FnOnce(&mut Pose)) {
        self.change_studio(|_, studio| change(&mut studio.active_mut().pose));
    }

    fn change_studio(&mut self, change: impl FnOnce(&Posing, &mut Studio)) {
        let before = self.studio.clone();
        change(&self.posing, &mut self.studio);
        self.posing.settle(&mut self.studio);
        self.history.record(before, &self.studio);
    }

    fn strike(&mut self, posture: &Posture) {
        let was_seen = self.is_active_seen();
        let body = self.posing.bodies()[self.studio.active_index()].clone();
        self.change_studio(|_, studio| {
            studio.repose(|pose| posture.apply(&body.skeleton, &body.ground, pose));
        });
        if was_seen && !self.is_active_seen() {
            let shot = if self.studio.figures().len() > 1 {
                Shot::Everyone
            } else {
                Shot::Body
            };
            self.perform(Command::Frame(shot));
        }
    }

    fn is_active_seen(&self) -> bool {
        self.is_seen(&self.posing.active_points(&self.studio, &Bone::ALL))
    }

    fn is_seen(&self, points: &[Vec3]) -> bool {
        let room = self.export.room(self.view_rect);
        points.iter().all(|point| {
            let screen = self.scene.camera.project(*point, 1.0);
            screen.is_some_and(|screen| screen.abs().cmple(room).all())
        })
    }

    fn change_cast(&mut self, change: impl FnOnce(&mut Self)) {
        let active = self.studio.active_index();
        change(self);
        if self.studio.active_index() != active {
            self.posing.deselect();
        }
        self.posing.dress(&self.studio);
    }

    fn recast(&mut self, change: impl FnOnce(&mut Studio, Vec3)) {
        let before = self.studio.clone();
        let (side, _) = self.scene.camera.sides();
        change(&mut self.studio, side);
        if before == self.studio {
            return;
        }
        self.posing.deselect();
        self.posing.dress(&self.studio);
        self.history.record(before, &self.studio);
        if !self.is_active_seen() {
            self.perform(Command::Frame(Shot::Everyone));
        }
    }

    fn pick_prop(&mut self, prop: Option<usize>) {
        match prop {
            Some(index) => {
                self.notes.deselect();
                self.posing.select_prop(index);
                self.docks.show_selection();
            }
            None => self.posing.deselect(),
        }
    }

    fn add_prop(&mut self, shape: Shape) {
        self.change_props(|studio, side| studio.add_prop(Prop::new(shape), side));
    }

    fn change_props(&mut self, change: impl FnOnce(&mut Studio, Vec3) -> Option<usize>) {
        let before = self.studio.clone();
        let (side, _) = self.scene.camera.sides();
        let chosen = change(&mut self.studio, side);
        if before == self.studio {
            return;
        }
        self.posing.dress(&self.studio);
        self.posing.settle(&mut self.studio);
        self.history.record(before, &self.studio);
        self.pick_prop(chosen);
        if let Some(prop) = chosen
            && !self.is_seen(&self.posing.prop_points(&self.studio, prop))
        {
            self.perform(Command::Frame(Shot::Everyone));
        }
    }

    fn shadow_top(&self) -> Option<Vec3> {
        let points = self.posing.active_points(&self.studio, &Bone::ALL);
        let top = points.into_iter().max_by(|a, b| a.y.total_cmp(&b.y));
        top.filter(|_| self.scene.visible_floor().shadow)
    }

    fn document(&self) -> Document {
        Document {
            studio: self.studio.clone(),
            camera: self.scene.camera,
            light: self.scene.light,
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.frame_count += 1;
        self.finished_jobs(ui.ctx());
        self.paste_picture(ui.ctx());
        self.shortcuts(ui.ctx());
        self.export.end_preview();
        if !self.canvas_only {
            self.toolbar(ui);
            self.status_bar(ui);
            self.side_panel(ui);
        }
        window::controls(ui.ctx(), self.window_ink());
        window::edges(ui.ctx());
        self.help_window(ui.ctx());
        self.finish_resizing(ui.ctx());
        self.posing.dress(&self.studio);

        let Some(render_state) = frame.wgpu_render_state() else {
            return;
        };
        egui::CentralPanel::no_frame().show(ui, |ui| {
            let response = Viewport::allocate(ui);
            let rect = response.rect;
            self.view_rect = rect;
            let camera = self.scene.camera;
            let view = Projection {
                camera: &camera,
                rect,
            };
            let frame = self.export.frame(rect);
            let floor = self.scene.visible_floor();
            let has_floor = floor.grid || floor.shadow;
            let noted = self.notes.selected();
            let was_aiming = self.notes.is_aiming();
            let is_free = !self.posing.is_busy() && !self.sun.is_held();
            let was_noting = is_free && self.notes.is_engaged();
            if is_free {
                let desk = Desk {
                    view,
                    frame,
                    posing: &self.posing,
                    has_floor,
                };
                let before = self.notes.interact(ui, &response, &desk, &mut self.studio);
                if let Some(before) = before {
                    self.history.record(before, &self.studio);
                }
            }
            let is_noting = is_free && (was_noting || self.notes.is_engaged());
            if was_aiming && !self.notes.is_aiming() {
                self.status = None;
            }
            if self.notes.selected() != noted && self.notes.selected().is_some() {
                self.posing.deselect();
                self.docks.show_selection();
            }
            let shown = self.posing.selected_prop();
            if !self.posing.is_busy() && !is_noting {
                let top = self.shadow_top();
                let light = &mut self.scene.light;
                self.sun.interact(ui, &response, view, light, top);
            }
            if is_noting || self.sun.is_engaged() {
                self.posing.look_away();
            } else if let Some(before) = self.posing.interact(ui, &response, view, &mut self.studio)
            {
                self.history.record(before, &self.studio);
            }
            if self.posing.selected_prop() != shown {
                self.docks.show_selection();
            }
            if !self.export.is_rendering() {
                self.viewport.update_shapes(self.posing.bodies());
                self.viewport.update_items(self.posing.models());
            }
            camera_keys(ui, &mut self.scene.camera);
            let is_busy = self.posing.is_busy() || self.sun.is_held() || self.notes.is_held();
            camera_gestures(ui, &response, &mut self.scene.camera, is_busy);

            self.scene.actors = self.posing.actors(&self.studio);
            self.scene.items = self.posing.items(&self.studio);
            self.scene.inset = self.export.inset(rect);
            self.scene.version = self.export.preview();
            self.scene.frame = self.export.frame(rect);
            let view = Projection {
                camera: &self.scene.camera,
                rect,
            };
            self.scene.ball = self.sun.ball(view, &self.scene.light);
            let desk = Desk {
                view,
                frame,
                posing: &self.posing,
                has_floor,
            };
            let before = self.notes.write(ui.ctx(), &desk, &mut self.studio);
            self.scene.notes = self.notes.ink(&desk, &self.studio);
            if let Some(before) = before {
                self.history.record(before, &self.studio);
            }
            let is_screen = self.scene.version == Version::Screen;
            self.scene.see_through = is_screen && self.picture.is_behind();
            let painter = ui.painter().with_clip_rect(rect);
            if is_screen {
                let (backdrop, inset) = (self.scene.backdrop, self.scene.inset);
                self.picture.paint_behind(&painter, rect, backdrop, inset);
            }
            self.viewport.paint(ui, render_state, rect, &self.scene);
            if is_screen {
                self.picture.paint_front(&painter, rect);
                self.picture.interact(ui.ctx(), rect);
            }
            if let Some(status) = self.export.run(&self.viewport, &self.scene, rect) {
                self.status = Some(status);
            }
            self.export
                .paint_frame(&ui.painter().with_clip_rect(rect), rect);
            let view = Projection {
                camera: &self.scene.camera,
                rect,
            };
            if self.scene.version == Version::Screen {
                let painter = ui.painter().with_clip_rect(rect);
                self.posing.paint(&painter, view, &self.studio);
                let top = self.shadow_top();
                self.sun.paint(&painter, view, &self.scene.light, top);
                let desk = Desk {
                    view,
                    frame,
                    posing: &self.posing,
                    has_floor,
                };
                self.notes.paint(&painter, &desk);
            }
            let cursor = self.notes.cursor().or(self.sun.cursor());
            if let Some(cursor) = cursor.or(self.posing.cursor()) {
                response.on_hover_cursor(cursor);
            }
            if self.canvas_only {
                self.canvas_overlay(ui.ctx(), rect);
            }
            if self.show_diagnostics {
                ui.painter().text(
                    rect.left_top() + egui::vec2(10.0, 10.0),
                    egui::Align2::LEFT_TOP,
                    format!(
                        "cena desenhada: {}\nquadros da interface: {}",
                        self.viewport.render_count(),
                        self.frame_count
                    ),
                    egui::FontId::monospace(12.0),
                    egui::Color32::WHITE,
                );
            }
        });
    }
}
