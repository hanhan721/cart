use super::{folders, load_cached_folder, project, save_cached_folder};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, Weak, mpsc},
    thread,
    time::Duration,
};

pub(super) enum Navigation {
    Restore(Option<PathBuf>, PathBuf),
    Locate(PathBuf),
    Confirm(PathBuf),
    Executable(PathBuf),
}

pub(super) enum Response {
    Target(Result<PathBuf, String>, bool),
    Children(PathBuf, Result<Vec<folders::Entry>, String>),
}

enum Job {
    Navigate(Navigation),
    Read(PathBuf, bool),
}

impl Job {
    fn run(self, token: &Weak<()>) -> Response {
        match self {
            Self::Read(path, executables) => {
                let children =
                    folders::read_entries(&path, executables, || token.strong_count() == 0);
                Response::Children(path, children)
            }
            Self::Navigate(Navigation::Restore(last, root)) => {
                let target = last
                    .or_else(load_cached_folder)
                    .and_then(|path| folders::accessible_directory(&path))
                    .or_else(folders::home_directory)
                    .or_else(|| {
                        std::env::current_dir()
                            .ok()
                            .and_then(|p| folders::accessible_directory(&p))
                    })
                    .unwrap_or(root);
                Response::Target(Ok(target), false)
            }
            Self::Navigate(Navigation::Executable(path)) if !path.is_dir() => {
                let result =
                    cart::gui_service::project_launch::Override::parse(&path.to_string_lossy(), "")
                        .map(|entry| entry.executable)
                        .map_err(|error| error.to_string());
                Response::Target(result, true)
            }
            Self::Navigate(nav) => {
                let confirm = matches!(nav, Navigation::Confirm(_));
                let (Navigation::Locate(path)
                | Navigation::Confirm(path)
                | Navigation::Executable(path)) = nav
                else {
                    unreachable!()
                };
                Response::Target(
                    project::directory(&path).map(|p| folders::clean_path(&p)),
                    confirm,
                )
            }
        }
    }
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<(Weak<()>, Job)>,
    closed: bool,
}

struct Pool {
    queue: Arc<(Mutex<Queue>, Condvar)>,
    replies: mpsc::Receiver<(Weak<()>, Response)>,
}

impl Pool {
    fn new(wake: Option<Arc<dyn Fn() + Send + Sync>>) -> Self {
        let (tx, replies) = mpsc::sync_channel(6);
        let queue = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
        for _ in 0..3 {
            let (queue, tx, wake) = (queue.clone(), tx.clone(), wake.clone());
            thread::spawn(move || {
                loop {
                    let (lock, ready) = &*queue;
                    let (token, job) = {
                        let mut q = ready
                            .wait_while(lock.lock().unwrap(), |q| !q.closed && q.jobs.is_empty())
                            .unwrap();
                        if q.closed {
                            return;
                        }
                        q.jobs.pop_front().unwrap()
                    };
                    if token.strong_count() == 0 {
                        continue;
                    }
                    let result = job.run(&token);
                    if token.strong_count() == 0 {
                        continue;
                    }
                    if tx.send((token, result)).is_err() {
                        return;
                    }
                    if let Some(wake) = &wake {
                        wake();
                    }
                }
            });
        }
        Self { queue, replies }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        let (lock, ready) = &*self.queue;
        lock.lock().unwrap().closed = true;
        ready.notify_all();
    }
}

// Navigation can be superseded without cancelling unrelated open branches.
#[derive(Default)]
pub(super) struct Loader {
    pool: Option<Pool>,
    session: Arc<()>,
    target: Option<Arc<()>>,
    writer: Option<(mpsc::Sender<PathBuf>, thread::JoinHandle<()>)>,
    last_saved: Option<PathBuf>,
}

impl Loader {
    pub fn navigating(&self) -> bool {
        self.target.is_some()
    }
    pub fn cancel_target(&mut self) {
        self.target = None;
    }
    pub fn cancel(&mut self) {
        self.cancel_target();
        self.session = Arc::new(());
        if let Some(pool) = &self.pool {
            pool.queue.0.lock().unwrap().jobs.clear();
            while pool.replies.try_recv().is_ok() {}
        }
    }

    pub fn navigate(&mut self, nav: Navigation, wake: Option<Arc<dyn Fn() + Send + Sync>>) {
        let pool = self.pool.get_or_insert_with(|| Pool::new(wake));
        let token = self.target.insert(Arc::new(()));
        let (lock, ready) = &*pool.queue;
        let mut queue = lock.lock().unwrap();
        queue.jobs.retain(|(token, _)| token.strong_count() != 0);
        queue
            .jobs
            .push_front((Arc::downgrade(token), Job::Navigate(nav)));
        ready.notify_one();
    }

    pub fn read(
        &mut self,
        path: PathBuf,
        executables: bool,
        wake: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<(), PathBuf> {
        let pool = self.pool.get_or_insert_with(|| Pool::new(wake));
        let (lock, ready) = &*pool.queue;
        let mut queue = lock.lock().unwrap();
        if queue.jobs.len() >= 128 {
            return Err(path);
        }
        queue
            .jobs
            .push_back((Arc::downgrade(&self.session), Job::Read(path, executables)));
        ready.notify_one();
        Ok(())
    }

    pub fn next(&mut self) -> Option<Response> {
        let pool = self.pool.as_ref()?;
        while let Ok((token, reply)) = pool.replies.try_recv() {
            if token.strong_count() != 0 {
                if matches!(reply, Response::Target(..)) {
                    self.target = None;
                }
                return Some(reply);
            }
        }
        None
    }

    pub fn remember(&mut self, path: &Path) {
        if cfg!(test) || self.last_saved.as_deref() == Some(path) {
            return;
        }
        self.last_saved = Some(path.to_owned());
        let (sender, _) = self.writer.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel::<PathBuf>();
            let worker = thread::spawn(move || {
                while let Ok(mut path) = rx.recv() {
                    while let Ok(next) = rx.recv_timeout(Duration::from_millis(300)) {
                        path = next;
                    }
                    save_cached_folder(&path);
                }
            });
            (tx, worker)
        });
        let _ = sender.send(path.to_owned());
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        // Disconnecting flushes the most recent choice without waiting for debounce.
        if let Some((sender, worker)) = self.writer.take() {
            drop(sender);
            let _ = worker.join();
        }
    }
}
