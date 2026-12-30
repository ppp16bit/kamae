use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

pub struct Worker<Job, Outcome> {
    jobs: Option<Sender<Job>>,
    outcomes: Receiver<Outcome>,
    thread: Option<JoinHandle<()>>,
    busy: bool,
}

impl<Job: Send + 'static, Outcome: Send + 'static> Worker<Job, Outcome> {
    pub fn new(
        notify: impl Fn() + Send + 'static,
        mut perform: impl FnMut(Job) -> Outcome + Send + 'static,
    ) -> Self {
        let (jobs, waiting) = channel();
        let (finished, outcomes) = channel();
        let thread = std::thread::spawn(move || {
            for job in waiting {
                if finished.send(perform(job)).is_err() {
                    break;
                }
                notify();
            }
        });
        Self {
            jobs: Some(jobs),
            outcomes,
            thread: Some(thread),
            busy: false,
        }
    }
}

impl<Job, Outcome> Worker<Job, Outcome> {
    pub fn is_busy(&self) -> bool {
        self.busy
    }

    pub fn start(&mut self, job: Job) {
        if let Some(jobs) = &self.jobs {
            self.busy = jobs.send(job).is_ok();
        }
    }

    pub fn finished(&mut self) -> Option<Outcome> {
        let outcome = self.outcomes.try_recv().ok()?;
        self.busy = false;
        Some(outcome)
    }
}

impl<Job, Outcome> Drop for Worker<Job, Outcome> {
    fn drop(&mut self) {
        self.jobs = None;
        if !self.busy
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
    }
}
