use eframe::egui;

use crate::files::{self, Job, Outcome};
use crate::worker::Worker;

pub struct FilePanel {
    worker: Worker<Job, Outcome>,
}

impl FilePanel {
    pub fn new(ctx: &egui::Context) -> Self {
        let ctx = ctx.clone();
        Self {
            worker: Worker::new(move || ctx.request_repaint(), files::perform),
        }
    }

    pub fn start(&mut self, job: Job) {
        if !self.worker.is_busy() {
            self.worker.start(job);
        }
    }

    pub fn is_busy(&self) -> bool {
        self.worker.is_busy()
    }

    pub fn finished(&mut self) -> Option<Outcome> {
        self.worker.finished()
    }
}
