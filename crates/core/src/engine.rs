//! Owns the queue and runs jobs side by side.

use crate::config::Paths;
use crate::covers::{self, Covers};
use crate::history::Store;
use crate::ingest::{self, Ingest};
use crate::process::{self, Control, Exit};
use crate::runner::{self, Update};
use crate::tools::{self, ToolPaths};
use crate::{
    Command, Config, DownloadJob, Error, FormatPreset, HistoryEntry, JobId, JobRequest, JobStatus,
    MediaMetadata, Progress, Quality, QueueEvent, Result, ToolStatus, args, parse, spotify,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::watch;

const STOP_WAIT: Duration = Duration::from_secs(5);

pub struct Engine {
    inbox: UnboundedSender<Msg>,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    /// Starts the engine on its own threads. Events begin with the saved config, unfinished jobs and history.
    pub fn start(paths: Paths) -> Result<(Self, UnboundedReceiver<QueueEvent>)> {
        std::fs::create_dir_all(&paths.work).map_err(|e| Error::file(&paths.work, e))?;
        let db = Store::open(&paths.database)?;
        let jobs = db.unfinished()?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("sona-engine")
            .enable_all()
            .build()
            .map_err(|e| Error::Source(format!("Couldn't start the download engine: {e}")))?;

        let (events, receiver) = unbounded_channel();
        let (config, problem) =
            match Config::load(&paths.config).and_then(|c| c.validate().map(|()| c)) {
                Ok(config) => (config, None),
                Err(e) => {
                    let text = format!("{e} Default settings are in use until you save new ones.");
                    (Config::default(), Some(text))
                }
            };
        let work = Programs {
            paths: paths.clone(),
        };
        let (inbox, messages) = unbounded_channel();
        let mut supervisor = Supervisor::new(db, work, paths, config, events, inbox.clone());
        let thread = std::thread::Builder::new()
            .name("sona-queue".into())
            .spawn(move || {
                runtime.block_on(async {
                    supervisor.open(jobs, problem);
                    supervisor.serve(messages).await;
                });
                runtime.shutdown_timeout(Duration::from_secs(1));
            })
            .map_err(|e| Error::Source(format!("Couldn't start the download engine: {e}")))?;
        Ok((
            Self {
                inbox,
                thread: Some(thread),
            },
            receiver,
        ))
    }

    pub fn send(&self, command: Command) {
        let _ = self.inbox.send(Msg::Command(command));
    }

    /// Stops every running program and saves unfinished jobs as paused. Blocks briefly.
    pub fn shutdown(self) {}
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.inbox.send(Msg::Stop);
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            tracing::error!("the queue thread panicked");
        }
    }
}

enum Msg {
    Command(Command),
    ToolsEnded(Result<ToolPaths>),
    Found(Vec<JobRequest>),
    LookupEnded,
    Update(u64, Update),
    Ended(u64, JobStatus),
    Stop,
}

/// The slow outside steps, replaced in tests.
trait Work: Send + Sync + 'static {
    fn prepare(
        &self,
        config: &Config,
        report: &(dyn Fn(ToolStatus) + Send + Sync),
    ) -> impl Future<Output = Result<ToolPaths>> + Send;

    fn look_up(
        &self,
        target: &str,
        tools: &ToolPaths,
        config: &Config,
    ) -> impl Future<Output = Result<Vec<MediaMetadata>>> + Send;

    fn download(
        &self,
        request: &JobRequest,
        tools: &ToolPaths,
        config: &Config,
        folder: &Path,
        control: watch::Receiver<Control>,
        update: &(dyn Fn(Update) + Send + Sync),
    ) -> impl Future<Output = JobStatus> + Send;
}

struct Programs {
    paths: Paths,
}

impl Work for Programs {
    async fn prepare(
        &self,
        config: &Config,
        report: &(dyn Fn(ToolStatus) + Send + Sync),
    ) -> Result<ToolPaths> {
        tools::prepare(&self.paths, config, report).await
    }

    async fn look_up(
        &self,
        target: &str,
        tools: &ToolPaths,
        config: &Config,
    ) -> Result<Vec<MediaMetadata>> {
        if spotify::is_link(target) {
            let song = spotify::song(target, &config.proxy).await?;
            let results = resolve(&spotify::query(&song), tools, config).await?;
            return Ok(vec![spotify::pick(song, results)?]);
        }
        resolve(target, tools, config).await
    }

    async fn download(
        &self,
        request: &JobRequest,
        tools: &ToolPaths,
        config: &Config,
        folder: &Path,
        control: watch::Receiver<Control>,
        update: &(dyn Fn(Update) + Send + Sync),
    ) -> JobStatus {
        runner::run(request, tools, config, folder, control, update).await
    }
}

async fn resolve(target: &str, tools: &ToolPaths, config: &Config) -> Result<Vec<MediaMetadata>> {
    let (_keep, mut control) = watch::channel(Control::Run);
    let mut json = String::new();
    let exit = process::run(
        &tools.ytdlp,
        &args::resolve(target, tools, config),
        &mut control,
        &mut |line| {
            json.push_str(line);
            json.push('\n');
        },
    )
    .await?;
    match exit {
        Exit::Success => parse::resolved(&json),
        Exit::Failed(stderr) => Err(parse::error(&stderr)),
        Exit::Stopped(_) => Ok(Vec::new()),
    }
}

/// What the queue needs from the database, replaced in tests.
trait Db {
    fn add(&mut self, request: &JobRequest) -> Result<JobId>;
    fn set_status(&mut self, id: JobId, status: &JobStatus) -> Result<()>;
    fn set_media(&mut self, id: JobId, request: &JobRequest) -> Result<()>;
    fn history(&self, search: &str) -> Result<Vec<HistoryEntry>>;
    fn remove(&mut self, id: JobId) -> Result<()>;
}

impl Db for Store {
    fn add(&mut self, request: &JobRequest) -> Result<JobId> {
        Store::add(self, request)
    }
    fn set_status(&mut self, id: JobId, status: &JobStatus) -> Result<()> {
        Store::set_status(self, id, status)
    }
    fn set_media(&mut self, id: JobId, request: &JobRequest) -> Result<()> {
        Store::set_media(self, id, request)
    }
    fn history(&self, search: &str) -> Result<Vec<HistoryEntry>> {
        Store::history(self, search)
    }
    fn remove(&mut self, id: JobId) -> Result<()> {
        Store::remove(self, id)
    }
}

/// A job's process, which can outlive the status the user sees while it stops.
struct Run {
    job: JobId,
    control: watch::Sender<Control>,
}

struct Lookup {
    what: Ingest,
    format: FormatPreset,
    quality: Quality,
}

enum Tools {
    Preparing { again: bool },
    Ready(ToolPaths),
    Failed,
}

struct Supervisor<D, W> {
    db: D,
    work: Arc<W>,
    paths: Paths,
    config: Config,
    events: Arc<Covers>,
    inbox: UnboundedSender<Msg>,
    jobs: Vec<DownloadJob>,
    /// Keyed by a number that is new for every start, so late messages can't reach a newer run.
    runs: BTreeMap<u64, Run>,
    next_run: u64,
    tools: Tools,
    /// Lookups waiting for the tools.
    lookups: Vec<Lookup>,
    looking_up: usize,
    resolving: bool,
    search: String,
    stopping: bool,
}

impl<D: Db, W: Work> Supervisor<D, W> {
    fn new(
        db: D,
        work: W,
        paths: Paths,
        config: Config,
        events: UnboundedSender<QueueEvent>,
        inbox: UnboundedSender<Msg>,
    ) -> Self {
        Self {
            db,
            work: Arc::new(work),
            events: Covers::new(&paths, events),
            paths,
            config,
            inbox,
            jobs: Vec::new(),
            runs: BTreeMap::new(),
            next_run: 0,
            tools: Tools::Failed,
            lookups: Vec::new(),
            looking_up: 0,
            resolving: false,
            search: String::new(),
            stopping: false,
        }
    }

    fn open(&mut self, jobs: Vec<DownloadJob>, problem: Option<String>) {
        self.jobs = jobs;
        self.delete_orphans();
        covers::prune(&self.paths.art);
        // Broken settings may have named a proxy, so covers wait until they are saved again.
        if problem.is_none() {
            self.events.set_proxy(&self.config.proxy);
        }
        self.emit(QueueEvent::ConfigSaved(self.config.clone()));
        for job in &self.jobs {
            self.emit(QueueEvent::Added(job.clone()));
        }
        self.send_history();
        if let Some(problem) = problem {
            self.emit(QueueEvent::Problem(problem));
        }
        self.prepare_tools();
    }

    async fn serve(&mut self, mut messages: UnboundedReceiver<Msg>) {
        while let Some(msg) = messages.recv().await {
            if matches!(msg, Msg::Stop) {
                break;
            }
            self.handle(msg);
        }

        self.stopping = true;
        let running: Vec<JobId> = self.runs.values().map(|run| run.job).collect();
        for id in running {
            self.pause(id);
        }
        let ended = async {
            while !self.runs.is_empty()
                && let Some(msg) = messages.recv().await
            {
                self.handle(msg);
            }
        };
        if tokio::time::timeout(STOP_WAIT, ended).await.is_err() {
            tracing::warn!("some downloads did not stop in time");
        }
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Command(command) => self.command(command),
            Msg::ToolsEnded(result) => self.tools_ended(result),
            Msg::Found(requests) => {
                for request in requests {
                    self.add(request);
                }
            }
            Msg::LookupEnded => {
                self.looking_up -= 1;
                self.show_resolving();
            }
            Msg::Update(run, update) => self.update(run, update),
            Msg::Ended(run, status) => self.ended(run, status),
            Msg::Stop => {}
        }
        self.start_waiting();
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Submit {
                text,
                format,
                quality,
                site,
            } => match ingest::read(&text, site) {
                Ok(what) => {
                    self.lookups.push(Lookup {
                        what,
                        format,
                        quality,
                    });
                    self.start_lookups();
                }
                Err(e) => self.emit(QueueEvent::Problem(e.to_string())),
            },
            Command::Add(request) => self.add(request),
            Command::Pause(id) => self.pause(id),
            Command::Resume(id) => {
                if matches!(self.status(id), Some(JobStatus::Paused)) {
                    self.set_status(id, JobStatus::Waiting);
                }
            }
            Command::Cancel(id) => {
                if self.status(id).is_some_and(|status| !status.is_finished()) {
                    if !self.tell(id, Control::Cancel) {
                        self.delete_folder(id);
                    }
                    self.set_status(id, JobStatus::Cancelled);
                }
            }
            Command::Retry(id) => {
                if matches!(
                    self.status(id),
                    Some(JobStatus::Failed(_) | JobStatus::Cancelled)
                ) {
                    self.set_status(id, JobStatus::Waiting);
                }
            }
            Command::RetryFailed => {
                for id in self.ids(|status| matches!(status, JobStatus::Failed(_))) {
                    self.set_status(id, JobStatus::Waiting);
                }
            }
            Command::ClearFinished => self.clear_finished(),
            Command::SearchHistory(search) => {
                self.search = search;
                self.send_history();
            }
            Command::ForgetHistory(id) => {
                if matches!(self.status(id), None | Some(JobStatus::Done(_))) {
                    let removed = self.db.remove(id);
                    self.check(removed);
                    self.send_history();
                }
            }
            Command::SaveConfig(config) => self.save_config(config),
            Command::RetryTools => {
                if !matches!(self.tools, Tools::Preparing { .. }) {
                    self.prepare_tools();
                }
            }
        }
    }

    fn add(&mut self, request: JobRequest) {
        match self.db.add(&request) {
            Ok(id) => {
                let job = DownloadJob {
                    id,
                    request,
                    status: JobStatus::Waiting,
                };
                self.jobs.push(job.clone());
                self.emit(QueueEvent::Added(job));
            }
            Err(e) => self.emit(QueueEvent::Problem(e.to_string())),
        }
    }

    fn pause(&mut self, id: JobId) {
        if self
            .status(id)
            .is_some_and(|s| s.is_active() || *s == JobStatus::Waiting)
        {
            self.tell(id, Control::Pause);
            self.set_status(id, JobStatus::Paused);
        }
    }

    /// Asks the job's process to stop. False when it has none.
    fn tell(&self, id: JobId, control: Control) -> bool {
        let Some(run) = self.runs.values().find(|run| run.job == id) else {
            return false;
        };
        // A cancelled run stays cancelled: its folder must go even if the job is retried and paused.
        run.control.send_if_modified(|now| {
            let change = *now != Control::Cancel && *now != control;
            if change {
                *now = control;
            }
            change
        });
        true
    }

    /// Finished downloads stay in the database, which is what history shows.
    fn clear_finished(&mut self) {
        for id in self.ids(JobStatus::is_finished) {
            if !matches!(self.status(id), Some(JobStatus::Done(_))) {
                let removed = self.db.remove(id);
                self.check(removed);
            }
            self.jobs.retain(|job| job.id != id);
            self.emit(QueueEvent::Removed(id));
        }
    }

    fn save_config(&mut self, config: Config) {
        if let Err(e) = config
            .validate()
            .and_then(|()| config.save(&self.paths.config))
        {
            return self.emit(QueueEvent::Problem(e.to_string()));
        }
        let new_tools = config.ytdlp_path != self.config.ytdlp_path
            || config.ffmpeg_path != self.config.ffmpeg_path;
        self.config = config.clone();
        self.events.set_proxy(&config.proxy);
        self.emit(QueueEvent::ConfigSaved(config));
        if new_tools {
            match &mut self.tools {
                Tools::Preparing { again } => *again = true,
                _ => self.prepare_tools(),
            }
        }
    }

    fn prepare_tools(&mut self) {
        self.tools = Tools::Preparing { again: false };
        self.show_resolving();
        let (work, config, events) = (self.work.clone(), self.config.clone(), self.events.clone());
        let task = async move {
            let report = move |status| {
                events.send(QueueEvent::Tools(status));
            };
            work.prepare(&config, &report).await
        };
        self.spawn(task, |result| {
            Msg::ToolsEnded(result.unwrap_or_else(|| {
                Err(Error::Source(
                    "Setting up yt-dlp and ffmpeg stopped. Try again.".into(),
                ))
            }))
        });
    }

    fn tools_ended(&mut self, result: Result<ToolPaths>) {
        if matches!(self.tools, Tools::Preparing { again: true }) {
            return self.prepare_tools();
        }
        match result {
            Ok(paths) => {
                self.tools = Tools::Ready(paths);
                self.start_lookups();
            }
            Err(e) => {
                self.tools = Tools::Failed;
                self.emit(QueueEvent::Tools(ToolStatus::Failed(e.to_string())));
                self.show_resolving();
            }
        }
    }

    fn start_lookups(&mut self) {
        if let Tools::Ready(tools) = &self.tools
            && !self.stopping
        {
            let tools = tools.clone();
            for lookup in std::mem::take(&mut self.lookups) {
                self.looking_up += 1;
                let task = look_up(
                    self.work.clone(),
                    lookup,
                    tools.clone(),
                    self.config.clone(),
                    self.events.clone(),
                    self.inbox.clone(),
                );
                self.spawn(task, |_| Msg::LookupEnded);
            }
        }
        self.show_resolving();
    }

    fn show_resolving(&mut self) {
        let waiting = !self.lookups.is_empty() && !matches!(self.tools, Tools::Failed);
        let resolving = waiting || self.looking_up > 0;
        if resolving != self.resolving {
            self.resolving = resolving;
            self.emit(QueueEvent::Resolving(resolving));
        }
    }

    fn start_waiting(&mut self) {
        let Tools::Ready(tools) = &self.tools else {
            return;
        };
        let tools = tools.clone();
        // Counts processes, so one that is still stopping keeps its slot and its folder.
        while !self.stopping && self.runs.len() < self.config.max_downloads {
            let next = self.jobs.iter().find(|job| {
                job.status == JobStatus::Waiting && !self.runs.values().any(|run| run.job == job.id)
            });
            let Some(DownloadJob { id, request, .. }) = next.cloned() else {
                return;
            };

            let number = self.next_run;
            self.next_run += 1;
            let (control, receiver) = watch::channel(Control::Run);
            self.runs.insert(number, Run { job: id, control });
            self.set_status(id, JobStatus::Downloading(Progress::default()));

            let (work, tools, config) = (self.work.clone(), tools.clone(), self.config.clone());
            let (folder, inbox) = (self.folder(id), self.inbox.clone());
            let task = async move {
                let update = move |update| {
                    let _ = inbox.send(Msg::Update(number, update));
                };
                work.download(&request, &tools, &config, &folder, receiver, &update)
                    .await
            };
            self.spawn(task, move |status| {
                let stopped = || JobStatus::Failed("The download stopped. Try again.".into());
                Msg::Ended(number, status.unwrap_or_else(stopped))
            });
        }
    }

    fn update(&mut self, number: u64, update: Update) {
        let Some(run) = self.runs.get(&number) else {
            return;
        };
        if *run.control.borrow() != Control::Run {
            return;
        }
        let id = run.job;
        match update {
            Update::Status(status) => self.set_status(id, status),
            Update::Metadata(media) => {
                let Some(job) = self.jobs.iter_mut().find(|job| job.id == id) else {
                    return;
                };
                job.request.media = media.clone();
                let saved = self.db.set_media(id, &job.request);
                self.check(saved);
                self.emit(QueueEvent::Metadata(id, media));
            }
        }
    }

    fn ended(&mut self, number: u64, status: JobStatus) {
        let Some(run) = self.runs.remove(&number) else {
            return;
        };
        let asked = *run.control.borrow();
        if asked == Control::Cancel {
            self.delete_folder(run.job);
        }
        let done = matches!(status, JobStatus::Done(_));
        // The file can land just before the stop arrives. Say so unless the job was retried since.
        let counts = match asked {
            Control::Run => true,
            Control::Pause => done,
            Control::Cancel => done && self.status(run.job) == Some(&JobStatus::Cancelled),
        };
        if counts {
            self.set_status(run.job, status);
            if done {
                self.send_history();
            }
        }
    }

    fn set_status(&mut self, id: JobId, status: JobStatus) {
        let Some(job) = self.jobs.iter_mut().find(|job| job.id == id) else {
            return;
        };
        job.status = status.clone();
        if !status.is_active() {
            let saved = self.db.set_status(id, &status);
            self.check(saved);
        }
        self.emit(QueueEvent::Status(id, status));
    }

    fn status(&self, id: JobId) -> Option<&JobStatus> {
        self.jobs
            .iter()
            .find(|job| job.id == id)
            .map(|job| &job.status)
    }

    fn ids(&self, wanted: impl Fn(&JobStatus) -> bool) -> Vec<JobId> {
        self.jobs
            .iter()
            .filter(|job| wanted(&job.status))
            .map(|job| job.id)
            .collect()
    }

    fn send_history(&self) {
        self.emit(match self.db.history(&self.search) {
            Ok(entries) => QueueEvent::History(entries),
            Err(e) => QueueEvent::Problem(e.to_string()),
        });
    }

    fn check(&self, result: Result<()>) {
        if let Err(e) = result {
            self.emit(QueueEvent::Problem(e.to_string()));
        }
    }

    fn emit(&self, event: QueueEvent) {
        self.events.send(event);
    }

    /// `end` gets `None` if the task panicked, so nothing waits for it forever.
    fn spawn<T: Send + 'static>(
        &self,
        task: impl Future<Output = T> + Send + 'static,
        end: impl FnOnce(Option<T>) -> Msg + Send + 'static,
    ) {
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            let result = tokio::spawn(task).await.ok();
            let _ = inbox.send(end(result));
        });
    }

    fn folder(&self, id: JobId) -> PathBuf {
        self.paths.work.join(format!("job-{id}"))
    }

    fn delete_folder(&self, id: JobId) {
        delete(&self.folder(id));
    }

    fn delete_orphans(&self) {
        let Ok(entries) = std::fs::read_dir(&self.paths.work) else {
            return;
        };
        let keep: Vec<PathBuf> = self
            .ids(|s| *s == JobStatus::Paused)
            .into_iter()
            .map(|id| self.folder(id))
            .collect();
        for entry in entries.flatten() {
            let is_job = entry.file_name().to_string_lossy().starts_with("job-");
            if is_job && !keep.contains(&entry.path()) {
                delete(&entry.path());
            }
        }
    }
}

/// A leftover is deleted on the next start, so failing here is not worth showing.
fn delete(folder: &Path) {
    if let Err(e) = std::fs::remove_dir_all(folder)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!("couldn't delete {}: {e}", folder.display());
    }
}

/// Links go one at a time, which keeps their order and starts one yt-dlp rather than fifty.
async fn look_up<W: Work>(
    work: Arc<W>,
    lookup: Lookup,
    tools: ToolPaths,
    config: Config,
    events: Arc<Covers>,
    inbox: UnboundedSender<Msg>,
) {
    let problem = |text| events.send(QueueEvent::Problem(text));
    match lookup.what {
        Ingest::Links(links) => {
            for link in links {
                match work.look_up(&link, &tools, &config).await {
                    Ok(found) if found.is_empty() => {
                        problem(format!("{link}: Nothing to download was found."));
                    }
                    Ok(found) => {
                        let (format, quality) = (lookup.format, lookup.quality);
                        let request = |media| JobRequest {
                            media,
                            format,
                            quality,
                        };
                        let _ = inbox.send(Msg::Found(found.into_iter().map(request).collect()));
                    }
                    Err(e) => problem(format!("{link}: {e}")),
                }
            }
        }
        Ingest::Search { query, target } => match work.look_up(&target, &tools, &config).await {
            Ok(results) => {
                events.send(QueueEvent::SearchResults { query, results });
            }
            Err(e) => problem(e.to_string()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SearchSite;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};
    use tokio::sync::Mutex as AsyncMutex;

    #[derive(Clone, Default)]
    struct FakeDb(Arc<Mutex<Vec<DownloadJob>>>);

    impl FakeDb {
        fn status(&self, id: JobId) -> Option<JobStatus> {
            self.0
                .lock()
                .unwrap()
                .iter()
                .find(|j| j.id == id)
                .map(|j| j.status.clone())
        }
    }

    impl Db for FakeDb {
        fn add(&mut self, request: &JobRequest) -> Result<JobId> {
            let mut rows = self.0.lock().unwrap();
            let id = rows.last().map_or(1, |job| job.id + 1);
            rows.push(DownloadJob {
                id,
                request: request.clone(),
                status: JobStatus::Waiting,
            });
            Ok(id)
        }
        fn set_status(&mut self, id: JobId, status: &JobStatus) -> Result<()> {
            let mut rows = self.0.lock().unwrap();
            rows.iter_mut().find(|j| j.id == id).unwrap().status = status.clone();
            Ok(())
        }
        fn set_media(&mut self, id: JobId, request: &JobRequest) -> Result<()> {
            let mut rows = self.0.lock().unwrap();
            rows.iter_mut().find(|j| j.id == id).unwrap().request = request.clone();
            Ok(())
        }
        fn history(&self, _search: &str) -> Result<Vec<HistoryEntry>> {
            let rows = self.0.lock().unwrap();
            Ok(rows
                .iter()
                .filter_map(|job| match &job.status {
                    JobStatus::Done(path) => Some(HistoryEntry {
                        id: job.id,
                        request: job.request.clone(),
                        path: path.clone(),
                        finished_at: 0,
                        missing: false,
                    }),
                    _ => None,
                })
                .collect())
        }
        fn remove(&mut self, id: JobId) -> Result<()> {
            self.0.lock().unwrap().retain(|job| job.id != id);
            Ok(())
        }
    }

    enum Step {
        Update(Update),
        End(JobStatus),
        Panic,
    }

    /// One started download, driven by the test. It ends only when told to.
    struct Started {
        title: String,
        folder: PathBuf,
        control: watch::Receiver<Control>,
        steps: UnboundedSender<Step>,
    }

    impl Started {
        fn end(&self, status: JobStatus) {
            self.steps.send(Step::End(status)).unwrap();
        }
        fn asked(&self) -> Control {
            *self.control.borrow()
        }
    }

    struct FakeWork {
        started: UnboundedSender<Started>,
        tools: AsyncMutex<UnboundedReceiver<Result<ToolPaths>>>,
        lookups: AsyncMutex<UnboundedReceiver<Result<Vec<MediaMetadata>>>>,
    }

    impl Work for FakeWork {
        async fn prepare(
            &self,
            _config: &Config,
            _report: &(dyn Fn(ToolStatus) + Send + Sync),
        ) -> Result<ToolPaths> {
            self.tools.lock().await.recv().await.unwrap()
        }

        async fn look_up(
            &self,
            _target: &str,
            _tools: &ToolPaths,
            _config: &Config,
        ) -> Result<Vec<MediaMetadata>> {
            self.lookups.lock().await.recv().await.unwrap()
        }

        async fn download(
            &self,
            request: &JobRequest,
            _tools: &ToolPaths,
            _config: &Config,
            folder: &Path,
            control: watch::Receiver<Control>,
            update: &(dyn Fn(Update) + Send + Sync),
        ) -> JobStatus {
            std::fs::create_dir_all(folder).unwrap();
            let (steps, mut script) = unbounded_channel();
            let title = request.media.title.clone().unwrap();
            let folder = folder.to_path_buf();
            self.started
                .send(Started {
                    title,
                    folder,
                    control,
                    steps,
                })
                .unwrap();
            loop {
                match script.recv().await.unwrap() {
                    Step::Update(u) => update(u),
                    Step::End(status) => return status,
                    Step::Panic => panic!("expected by the test"),
                }
            }
        }
    }

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let name = format!(
                "sona-engine-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let folder = std::env::temp_dir().join(name);
            std::fs::create_dir_all(folder.join("work")).unwrap();
            Self(folder)
        }
        fn job(&self, id: JobId) -> PathBuf {
            self.0.join("work").join(format!("job-{id}"))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct Rig {
        inbox: UnboundedSender<Msg>,
        events: UnboundedReceiver<QueueEvent>,
        started: UnboundedReceiver<Started>,
        tools: UnboundedSender<Result<ToolPaths>>,
        db: FakeDb,
        task: tokio::task::JoinHandle<()>,
        folder: Folder,
    }

    fn config(max_downloads: usize) -> Config {
        Config {
            output_dir: PathBuf::new(),
            template: String::new(),
            format: FormatPreset::Mp3,
            quality: Quality::Best,
            search_site: SearchSite::YouTube,
            max_downloads,
            proxy: String::new(),
            ytdlp_path: None,
            ffmpeg_path: None,
        }
    }

    fn media(title: &str) -> MediaMetadata {
        MediaMetadata {
            title: Some(title.into()),
            ..Default::default()
        }
    }

    fn request(title: &str) -> JobRequest {
        JobRequest {
            media: media(title),
            format: FormatPreset::Mp3,
            quality: Quality::Best,
        }
    }

    fn done() -> JobStatus {
        JobStatus::Done("song.mp3".into())
    }

    fn failed() -> JobStatus {
        JobStatus::Failed("no".into())
    }

    fn downloading() -> JobStatus {
        JobStatus::Downloading(Progress::default())
    }

    fn tool_paths() -> ToolPaths {
        ToolPaths {
            ytdlp: "yt-dlp".into(),
            ffmpeg: None,
        }
    }

    fn rig_with(max: usize, saved: Vec<DownloadJob>, folder: Folder) -> Rig {
        let db = FakeDb(Arc::new(Mutex::new(saved.clone())));
        let (inbox, messages) = unbounded_channel();
        let (events_in, events) = unbounded_channel();
        let (started_in, started) = unbounded_channel();
        let (tools, tools_out) = unbounded_channel();
        let (_, lookups_out) = unbounded_channel();
        let work = FakeWork {
            started: started_in,
            tools: AsyncMutex::new(tools_out),
            lookups: AsyncMutex::new(lookups_out),
        };
        let paths = Paths::in_folder(&folder.0);
        let mut supervisor = Supervisor::new(
            db.clone(),
            work,
            paths,
            config(max),
            events_in,
            inbox.clone(),
        );
        let task = tokio::spawn(async move {
            supervisor.open(saved, None);
            supervisor.serve(messages).await;
        });
        Rig {
            inbox,
            events,
            started,
            tools,
            db,
            task,
            folder,
        }
    }

    /// Ready tools and jobs named "1", "2" and so on, whose IDs match.
    async fn rig(max: usize, jobs: usize) -> Rig {
        let mut rig = rig_with(max, Vec::new(), Folder::new());
        rig.tools.send(Ok(tool_paths())).unwrap();
        for n in 1..=jobs {
            rig.send(Command::Add(request(&n.to_string())));
        }
        for n in 1..=jobs.min(max) {
            rig.until(QueueEvent::Status(n as JobId, downloading()))
                .await;
        }
        rig
    }

    impl Rig {
        fn send(&self, command: Command) {
            self.inbox.send(Msg::Command(command)).unwrap();
        }

        async fn next(&mut self) -> QueueEvent {
            let wait = Duration::from_secs(10);
            tokio::time::timeout(wait, self.events.recv())
                .await
                .expect("no event")
                .unwrap()
        }

        /// Everything up to and including `wanted`.
        async fn until(&mut self, wanted: QueueEvent) -> Vec<QueueEvent> {
            let mut seen = Vec::new();
            loop {
                let event = self.next().await;
                seen.push(event.clone());
                if event == wanted {
                    return seen;
                }
            }
        }

        async fn until_status(&mut self, id: JobId, status: JobStatus) -> Vec<QueueEvent> {
            self.until(QueueEvent::Status(id, status)).await
        }

        /// Events from everything sent so far.
        async fn settle(&mut self) -> Vec<QueueEvent> {
            self.send(Command::SearchHistory(String::new()));
            let mut seen = Vec::new();
            loop {
                match self.next().await {
                    QueueEvent::History(_) => return seen,
                    event => seen.push(event),
                }
            }
        }

        async fn started(&mut self) -> Started {
            let wait = Duration::from_secs(10);
            tokio::time::timeout(wait, self.started.recv())
                .await
                .expect("not started")
                .unwrap()
        }
    }

    fn starts(events: &[QueueEvent]) -> usize {
        events
            .iter()
            .filter(|e| matches!(e, QueueEvent::Status(_, s) if s.is_active()))
            .count()
    }

    #[tokio::test]
    async fn runs_in_order_up_to_the_limit() {
        let mut rig = rig(2, 4).await;
        let (one, two) = (rig.started().await, rig.started().await);
        assert_eq!((one.title.as_str(), two.title.as_str()), ("1", "2"));
        assert_eq!(starts(&rig.settle().await), 0);
        two.end(done());
        rig.until_status(2, done()).await;
        rig.until_status(3, downloading()).await;
        one.end(failed());
        rig.until_status(1, failed()).await;
        rig.until_status(4, downloading()).await;
    }

    #[tokio::test]
    async fn done_refreshes_history() {
        let mut rig = rig(1, 1).await;
        rig.settle().await;
        rig.started().await.end(done());
        rig.until_status(1, done()).await;
        assert!(matches!(rig.next().await, QueueEvent::History(h) if h.len() == 1));
    }

    #[tokio::test]
    async fn jobs_wait_for_tools_and_retry_tools_runs_again() {
        let mut rig = rig_with(1, Vec::new(), Folder::new());
        rig.send(Command::Add(request("1")));
        rig.tools.send(Err(Error::Network("down".into()))).unwrap();
        let why = Error::Network("down".into()).to_string();
        let seen = rig.until(QueueEvent::Tools(ToolStatus::Failed(why))).await;
        assert_eq!(starts(&seen), 0);
        rig.send(Command::RetryTools);
        rig.tools.send(Ok(tool_paths())).unwrap();
        rig.until_status(1, downloading()).await;
    }

    #[tokio::test]
    async fn resume_waits_for_the_paused_process_to_end() {
        let mut rig = rig(2, 1).await;
        let old = rig.started().await;
        rig.send(Command::Pause(1));
        rig.send(Command::Resume(1));
        let seen = rig.settle().await;
        assert!(seen.contains(&QueueEvent::Status(1, JobStatus::Paused)));
        assert!(seen.contains(&QueueEvent::Status(1, JobStatus::Waiting)));
        assert_eq!(starts(&seen), 0);
        assert_eq!(old.asked(), Control::Pause);

        old.steps
            .send(Step::Update(Update::Status(JobStatus::Converting)))
            .unwrap();
        old.end(JobStatus::Paused);
        assert_eq!(rig.next().await, QueueEvent::Status(1, downloading()));
        assert_eq!(rig.started().await.asked(), Control::Run);
        assert!(rig.folder.job(1).exists());
    }

    #[tokio::test]
    async fn an_old_run_cannot_change_a_retried_job() {
        for ending in [JobStatus::Cancelled, JobStatus::Paused, done(), failed()] {
            let mut rig = rig(1, 1).await;
            let old = rig.started().await;
            rig.send(Command::Cancel(1));
            rig.send(Command::Retry(1));
            assert_eq!(starts(&rig.settle().await), 0);
            assert_eq!(old.asked(), Control::Cancel);
            std::fs::write(old.folder.join("old.part"), "x").unwrap();
            old.end(ending);
            assert_eq!(rig.next().await, QueueEvent::Status(1, downloading()));
            let new = rig.started().await;
            assert!(!new.folder.join("old.part").exists());
            new.end(done());
            rig.until_status(1, done()).await;
        }
    }

    #[tokio::test]
    async fn retry_then_pause_keeps_the_old_run_cancelled() {
        let mut rig = rig(1, 1).await;
        let old = rig.started().await;
        for command in [Command::Cancel(1), Command::Retry(1), Command::Pause(1)] {
            rig.send(command);
        }
        rig.settle().await;
        assert_eq!(old.asked(), Control::Cancel);
        old.end(JobStatus::Cancelled);
        rig.send(Command::Resume(1));
        rig.until_status(1, downloading()).await;
    }

    #[tokio::test]
    async fn cancel_deletes_the_folder_of_a_paused_job() {
        let folder = Folder::new();
        let job = |id, status| DownloadJob {
            id,
            request: request("x"),
            status,
        };
        for id in 1..=3 {
            std::fs::create_dir_all(folder.job(id)).unwrap();
        }
        let saved = vec![job(1, JobStatus::Paused), job(2, failed())];
        let mut rig = rig_with(1, saved.clone(), folder);
        assert!(matches!(rig.next().await, QueueEvent::ConfigSaved(_)));
        assert_eq!(rig.next().await, QueueEvent::Added(saved[0].clone()));
        assert_eq!(rig.next().await, QueueEvent::Added(saved[1].clone()));
        assert!(matches!(rig.next().await, QueueEvent::History(_)));
        let exist = [1, 2, 3].map(|id| rig.folder.job(id).exists());
        assert_eq!(exist, [true, false, false]);

        rig.send(Command::Cancel(1));
        rig.until_status(1, JobStatus::Cancelled).await;
        assert!(!rig.folder.job(1).exists());
    }

    #[tokio::test]
    async fn cancel_soon_after_pause_deletes_the_folder_once_stopped() {
        let mut rig = rig(1, 2).await;
        let old = rig.started().await;
        rig.send(Command::Pause(1));
        rig.send(Command::Cancel(1));
        rig.send(Command::ClearFinished);
        assert!(rig.settle().await.contains(&QueueEvent::Removed(1)));
        assert!(rig.folder.job(1).exists());
        old.end(JobStatus::Paused);
        rig.until_status(2, downloading()).await;
        assert!(!rig.folder.job(1).exists());
    }

    #[tokio::test]
    async fn a_file_saved_just_before_the_stop_counts() {
        for command in [Command::Pause(1), Command::Cancel(1)] {
            let mut rig = rig(1, 1).await;
            let run = rig.started().await;
            rig.send(command);
            rig.settle().await;
            run.end(done());
            assert_eq!(rig.next().await, QueueEvent::Status(1, done()));
        }
    }

    #[tokio::test]
    async fn commands_that_make_no_sense_are_ignored() {
        let mut rig = rig(1, 3).await;
        rig.started().await.end(done());
        rig.until_status(2, downloading()).await;
        rig.settle().await;
        for command in [
            Command::Pause(1),
            Command::Resume(1),
            Command::Cancel(1),
            Command::Retry(1),
            Command::Resume(2),
            Command::Retry(2),
            Command::Resume(3),
            Command::Retry(3),
            Command::ForgetHistory(2),
            Command::Cancel(99),
            Command::RetryFailed,
        ] {
            rig.send(command);
        }
        assert_eq!(rig.settle().await, []);
        assert!(rig.db.status(2).is_some());
    }

    #[tokio::test]
    async fn retry_failed_and_clear_finished() {
        let mut rig = rig(4, 4).await;
        for ending in [done(), failed(), failed()] {
            rig.started().await.end(ending);
        }
        rig.until_status(3, failed()).await;
        rig.send(Command::Retry(2));
        rig.until_status(2, downloading()).await;
        rig.send(Command::RetryFailed);
        rig.until_status(3, downloading()).await;
        let _four = rig.started().await;
        rig.started().await.end(failed());
        rig.started().await.end(failed());
        rig.until_status(3, failed()).await;
        rig.settle().await;

        rig.send(Command::ClearFinished);
        let removed = [1, 2, 3].map(QueueEvent::Removed);
        assert_eq!(rig.settle().await, removed);
        assert_eq!(rig.db.status(1), Some(done()));
        assert_eq!(rig.db.status(2), None);
        assert!(rig.db.status(4).is_some());
    }

    #[tokio::test]
    async fn updates_and_panics_reach_the_job() {
        let mut rig = rig(1, 1).await;
        let run = rig.started().await;
        run.steps
            .send(Step::Update(Update::Metadata(media("Better"))))
            .unwrap();
        run.steps
            .send(Step::Update(Update::Status(JobStatus::Converting)))
            .unwrap();
        run.steps.send(Step::Panic).unwrap();
        rig.until(QueueEvent::Metadata(1, media("Better"))).await;
        assert_eq!(
            rig.next().await,
            QueueEvent::Status(1, JobStatus::Converting)
        );
        assert!(matches!(
            rig.next().await,
            QueueEvent::Status(1, JobStatus::Failed(_))
        ));
        assert_eq!(rig.db.0.lock().unwrap()[0].request, request("Better"));
    }

    #[tokio::test]
    async fn jobs_updates_and_history_bring_their_covers() {
        let covered = |title: &str, url: &str| MediaMetadata {
            thumbnail: Some(url.into()),
            ..media(title)
        };
        let folder = Folder::new();
        let art = folder.0.join("art");
        std::fs::create_dir_all(&art).unwrap();
        // SHA-256 of "a", "b" and "c".
        let events = [
            (
                "a",
                "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb",
            ),
            (
                "b",
                "3e23e8160039594a33894f6564e1b1348bbd7a0088d42c4acb73eeaed59c009d",
            ),
            (
                "c",
                "2e7d2c03a9507ae265ecf5b5356885a53393a2029d241394997265a1a25aefc6",
            ),
        ]
        .map(|(url, name)| {
            let path = art.join(format!("{name}.webp"));
            std::fs::write(&path, "x").unwrap();
            let url = url.into();
            QueueEvent::Art { url, path }
        });
        let [a, b, c] = events;
        let past = DownloadJob {
            id: 1,
            request: JobRequest {
                media: covered("old", "a"),
                ..request("")
            },
            status: done(),
        };
        let mut rig = rig_with(1, Vec::new(), folder);
        rig.db.0.lock().unwrap().push(past);
        rig.send(Command::SearchHistory(String::new()));
        rig.until(a).await;
        rig.tools.send(Ok(tool_paths())).unwrap();
        rig.send(Command::Add(JobRequest {
            media: covered("2", "b"),
            ..request("")
        }));
        rig.until(b).await;
        let update = Update::Metadata(covered("2", "c"));
        let run = rig.started().await;
        run.steps.send(Step::Update(update)).unwrap();
        rig.until(c).await;
        let again = rig.settle().await;
        assert!(!again.iter().any(|e| matches!(e, QueueEvent::Art { .. })));
    }

    #[tokio::test]
    async fn lookups_queue_links_and_show_one_resolving_period() {
        let folder = Folder::new();
        let (inbox, mut messages) = unbounded_channel();
        let (events_in, mut events) = unbounded_channel();
        let (started, _started) = unbounded_channel();
        let (tools, tools_out) = unbounded_channel();
        let (lookups, lookups_out) = unbounded_channel();
        let work = FakeWork {
            started,
            tools: AsyncMutex::new(tools_out),
            lookups: AsyncMutex::new(lookups_out),
        };
        let paths = Paths::in_folder(&folder.0);
        let mut sup = Supervisor::new(FakeDb::default(), work, paths, config(1), events_in, inbox);
        sup.prepare_tools();
        let lookup = |what| Lookup {
            what,
            format: FormatPreset::Mp3,
            quality: Quality::Best,
        };
        sup.lookups.push(lookup(Ingest::Links(vec![
            "a".into(),
            "b".into(),
            "c".into(),
        ])));
        sup.start_lookups();
        sup.lookups.push(lookup(Ingest::Search {
            query: "q".into(),
            target: "ytsearch5:q".into(),
        }));
        sup.start_lookups();
        assert_eq!(events.try_recv().unwrap(), QueueEvent::Resolving(true));
        assert!(events.try_recv().is_err());

        tools.send(Err(Error::RateLimited)).unwrap();
        sup.handle(messages.recv().await.unwrap());
        assert!(matches!(
            events.try_recv().unwrap(),
            QueueEvent::Tools(ToolStatus::Failed(_))
        ));
        assert_eq!(events.try_recv().unwrap(), QueueEvent::Resolving(false));

        sup.prepare_tools();
        assert_eq!(events.try_recv().unwrap(), QueueEvent::Resolving(true));
        sup.lookups.pop();
        tools.send(Ok(tool_paths())).unwrap();
        lookups.send(Ok(vec![media("1"), media("2")])).unwrap();
        lookups.send(Err(Error::RateLimited)).unwrap();
        lookups.send(Ok(Vec::new())).unwrap();
        while sup.resolving {
            sup.handle(messages.recv().await.unwrap());
        }
        assert_eq!(sup.jobs.len(), 2);
        let mut seen = Vec::new();
        while let Ok(event) = events.try_recv() {
            seen.push(event);
        }
        let problems = seen
            .iter()
            .filter(|e| matches!(e, QueueEvent::Problem(_)))
            .count();
        assert_eq!(problems, 2);
        assert_eq!(seen.last(), Some(&QueueEvent::Resolving(false)));

        sup.lookups.push(lookup(Ingest::Search {
            query: "q".into(),
            target: "ytsearch5:q".into(),
        }));
        lookups.send(Ok(vec![media("3")])).unwrap();
        sup.start_lookups();
        while sup.resolving {
            sup.handle(messages.recv().await.unwrap());
        }
        let results = QueueEvent::SearchResults {
            query: "q".into(),
            results: vec![media("3")],
        };
        assert!(std::iter::from_fn(|| events.try_recv().ok()).any(|e| e == results));
        assert_eq!(sup.jobs.len(), 2);
    }

    #[tokio::test]
    async fn stopping_pauses_running_jobs_and_starts_nothing() {
        let mut rig = rig(2, 3).await;
        let (one, two) = (rig.started().await, rig.started().await);
        rig.inbox.send(Msg::Stop).unwrap();
        rig.until_status(2, JobStatus::Paused).await;
        assert_eq!((one.asked(), two.asked()), (Control::Pause, Control::Pause));
        one.end(JobStatus::Paused);
        two.end(done());
        rig.task.await.unwrap();
        assert_eq!(rig.db.status(1), Some(JobStatus::Paused));
        assert_eq!(rig.db.status(2), Some(done()));
        assert_eq!(rig.db.status(3), Some(JobStatus::Waiting));
    }

    #[tokio::test]
    async fn keeps_going_when_nobody_listens() {
        let Rig {
            inbox,
            events,
            mut started,
            db,
            task,
            folder,
            ..
        } = rig(1, 2).await;
        drop(events);
        started.recv().await.unwrap().end(done());
        started.recv().await.unwrap().end(done());
        while db.status(2) != Some(done()) {
            tokio::task::yield_now().await;
        }
        inbox.send(Msg::Stop).unwrap();
        task.await.unwrap();
        drop(folder);
    }
}
