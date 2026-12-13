//! mdedit-ai: mdedit's AI engine.
//!
//! mdedit starts it on the first AI command and talks to it over JSON lines: requests on stdin,
//! events on stdout (`proto`). It reaches four kinds of connection: the Claude Code and Codex
//! command-line programs the user has signed in to (`cli`), the Claude API and OpenAI-compatible
//! APIs (`api`). API keys are kept in the system's credential store (`keys`) and never leave this
//! process.
//!
//! It is a separate program so that nothing here (network, TLS, JSON, child processes) can end
//! the editor: if this process fails, mdedit says so and the text stays as it was. It ends when
//! its stdin closes.

mod api;
mod cli;
mod keys;
mod pictures;
#[path = "../../process_tree.rs"]
mod process_tree;
mod proto;
mod reply;
mod resize;
mod sse;

use std::collections::HashMap;
use std::io::BufRead;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use proto::{Fail, Out, Request};

/// A run in progress, so `cancel` can stop it.
#[derive(Clone, Default)]
pub struct Job {
    transport: Arc<AtomicU8>,
    /// The CLI process of a run, killed on cancel.
    child: Arc<Mutex<Option<(std::process::Child, process_tree::Tree)>>>,
    #[cfg(test)]
    before_send: Arc<Mutex<Option<OnSend>>>,
    /// Called once, by the sender, as the request leaves: a run with pictures says `sent` then,
    /// and never for a run that failed before anything went (Fable's review of V1, 17).
    pub on_send: Arc<Mutex<Option<OnSend>>>,
}

pub type OnSend = Box<dyn FnOnce() + Send>;

const STARTED: u8 = 1;
const CANCELLED: u8 = 2;

impl Job {
    pub fn is_cancelled(&self) -> bool {
        self.transport.load(Ordering::Acquire) & CANCELLED != 0
    }

    /// The request is leaving: what was waiting for it is told, once.
    pub fn sending(&self) {
        let f = self.on_send.lock().ok().and_then(|mut f| f.take());
        if let Some(f) = f {
            f();
        }
    }

    /// The final gate after all credentials and request bytes have been prepared. A shutdown
    /// publishes its signal independently of stdin, so a line already in the pipe cannot
    /// admit a new transport after that signal. The guard is released before I/O.
    pub fn send_with<T>(&self, send: impl FnOnce() -> T) -> Result<T, Fail> {
        #[cfg(test)]
        if let Some(before) = self
            .before_send
            .lock()
            .ok()
            .and_then(|mut before| before.take())
        {
            before();
        }
        // A cross-process gate orders admission against Off. The job's atomic state orders
        // admission against an individual cancellation. No network or event write holds the gate.
        let admission = std::env::var_os("MDEDIT_AI_ADMISSION")
            .map(|p| {
                let lock = std::fs::File::options().read(true).write(true).open(p)?;
                lock.lock()?;
                Ok::<_, std::io::Error>(lock)
            })
            .transpose()
            .map_err(|_| Fail::new("cancelled", "The AI engine is stopping."))?;
        if stopping()
            || self
                .transport
                .compare_exchange(0, STARTED, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
        {
            return Err(Fail::new("cancelled", "Cancelled."));
        }
        drop(admission);
        let result = send();
        self.transport.fetch_and(!STARTED, Ordering::Release);
        Ok(result)
    }

    /// A response confirms transport. DNS, TLS, connection and write failures do not.
    fn send_http<T>(
        &self,
        send: impl FnOnce() -> Result<T, ureq::Error>,
    ) -> Result<Result<T, ureq::Error>, Fail> {
        let response = self.send_with(send)?;
        if matches!(response, Ok(_) | Err(ureq::Error::StatusCode(_))) {
            self.sending();
        }
        Ok(response)
    }

    fn cancel(&self) {
        self.transport.fetch_or(CANCELLED, Ordering::AcqRel);
    }
}

fn stopping() -> bool {
    std::env::var_os("MDEDIT_AI_STOP_FILE").is_some_and(|p| {
        !std::fs::symlink_metadata(p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    })
}

type Jobs = Arc<Mutex<HashMap<u64, Job>>>;

fn main() {
    let out = Out::stdout();
    out.send(proto::hello());
    // What a killed engine left of a Codex run's pictures goes now, off the greeting's path.
    let _ = spawn(|| cli::sweep(&std::env::temp_dir(), cli::PICTURES_STALE));
    let jobs: Jobs = Arc::default();
    let key_out = out.clone();
    let (keys, key_worker) = credential_worker(move |request| credential(request, &key_out));
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Request>(&line) {
            Ok(
                req @ (Request::KeySet { id, .. }
                | Request::KeyClear { id, .. }
                | Request::KeyHas { id, .. }),
            ) => {
                if keys.send(req).is_err() {
                    out.send(proto::error(
                        id,
                        &Fail::new("keystore", "The credential worker is unavailable."),
                    ));
                }
            }
            Ok(req) => handle(req, &out, &jobs),
            Err(e) => out.send(proto::error(
                0,
                &Fail::new(
                    "bad_request",
                    format!("mdedit-ai did not understand a request: {e}"),
                ),
            )),
        }
    }
    // mdedit closed the pipe (it quit or stopped using AI): stop the runs, let the rest (a key
    // being saved) finish for a moment, and end.
    if let Ok(jobs) = jobs.lock() {
        for job in jobs.values() {
            job.cancel();
        }
    }
    drop(keys);
    if let Some(worker) = key_worker {
        let _ = worker.join();
    }
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while BUSY.load(Ordering::Acquire) > 0 && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// One ordered input queue for credential operations. Dropping its sender lets the
/// worker complete the queue before it exits.
fn credential_worker(
    mut handle: impl FnMut(Request) + Send + 'static,
) -> (
    std::sync::mpsc::Sender<Request>,
    Option<std::thread::JoinHandle<()>>,
) {
    let (send, next) = std::sync::mpsc::channel();
    let worker = std::thread::Builder::new()
        .name("ai-credentials".into())
        .spawn(move || {
            for request in next {
                handle(request);
            }
        })
        .ok();
    (send, worker)
}

#[cfg(test)]
#[test]
fn clear_of_a_slot_waits_for_the_earlier_set_and_both_drain() {
    let (started, entered) = std::sync::mpsc::channel();
    let (unblock, proceed) = std::sync::mpsc::channel();
    let (seen, changes) = std::sync::mpsc::channel();
    let (send, worker) = credential_worker(move |request| match request {
        Request::KeySet { slot, .. } => {
            assert_eq!(slot, "one");
            started.send(()).unwrap();
            proceed.recv().unwrap();
            seen.send(true).unwrap();
        }
        Request::KeyClear { slot, .. } => {
            assert_eq!(slot, "one");
            seen.send(false).unwrap();
        }
        _ => panic!("unexpected credential operation"),
    });
    let set =
        serde_json::from_str(r#"{"op":"key_set","id":1,"slot":"one","key":"dummy"}"#).unwrap();
    let clear = serde_json::from_str(r#"{"op":"key_clear","id":2,"slot":"one"}"#).unwrap();
    send.send(set).unwrap();
    entered
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    send.send(clear).unwrap();
    drop(send);
    assert_eq!(
        changes.recv_timeout(std::time::Duration::from_millis(100)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
    );
    unblock.send(()).unwrap();
    worker.unwrap().join().unwrap();
    assert_eq!(changes.into_iter().collect::<Vec<_>>(), [true, false]);
}

/// Answers being worked on.
static BUSY: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn handle(req: Request, out: &Out, jobs: &Jobs) {
    if stopping()
        && matches!(
            &req,
            Request::Run { .. }
                | Request::Models { .. }
                | Request::Detect { .. }
                | Request::Prepare { .. }
        )
    {
        return;
    }
    match req {
        Request::Hello => out.send(proto::hello()),
        Request::Cancel { id } => {
            if let Ok(jobs) = jobs.lock()
                && let Some(job) = jobs.get(&id)
            {
                job.cancel();
            }
        }
        Request::Run {
            id,
            conn,
            model,
            effort,
            system,
            prompt,
            images,
            long_side,
            strip,
        } => {
            let job = Job::default();
            if let Ok(mut j) = jobs.lock() {
                j.insert(id, job.clone());
            }
            spawn_job(out, jobs, id, move |out, jobs| {
                let progress = |chars: usize| out.send(proto::delta(id, chars));
                // The pictures are made ready and checked before anything is sent; `sent` says
                // what goes as it goes: the sender calls `Job::sending` where the request leaves.
                let ready = pictures::for_run(&images, &pictures::options(long_side, strip));
                let r = match ready {
                    Err(f) => Err(f),
                    Ok(_) if job.is_cancelled() => Err(Fail::new("cancelled", "Cancelled.")),
                    Ok(imgs) => {
                        if !imgs.is_empty() {
                            let event = pictures::sent(id, &imgs, system.len() + prompt.len());
                            let out = out.clone();
                            if let Ok(mut f) = job.on_send.lock() {
                                *f = Some(Box::new(move || out.send(event)));
                            }
                        }
                        let (m, e, s, p) = (&model, &effort, &system, &prompt);
                        match &conn {
                            proto::Conn::ClaudeCode { program } => {
                                cli::run_claude(program, m, e, s, p, &imgs, &job, &progress)
                            }
                            proto::Conn::Codex { program } => {
                                cli::run_codex(program, m, e, s, p, &imgs, &job, &progress)
                            }
                            proto::Conn::ClaudeApi => {
                                api::run_claude(m, e, s, p, &imgs, &job, &progress)
                            }
                            proto::Conn::Openai { base_url, slot } => {
                                api::run_openai(base_url, slot, m, e, s, p, &imgs, &job, &progress)
                            }
                        }
                    }
                };
                complete_job(&jobs, &out, id, &job, r, |text| {
                    proto::done(id, &reply::unwrap_fence(&text))
                });
            });
        }
        Request::Prepare {
            id,
            images,
            long_side,
            strip,
        } => {
            let job = Job::default();
            if let Ok(mut j) = jobs.lock() {
                j.insert(id, job.clone());
            }
            spawn_job(out, jobs, id, move |out, jobs| {
                let opts = pictures::options(long_side, strip);
                for (i, p) in images.iter().enumerate() {
                    if job.is_cancelled() {
                        break;
                    }
                    let r = pictures::prepare_one(&p.path, &opts);
                    out.send(pictures::picture_event(id, i, &p.path, &r));
                }
                complete_job(&jobs, &out, id, &job, Ok(()), |()| {
                    proto::prepared(id, images.len())
                });
            });
        }
        Request::Models { id, conn } => {
            let job = Job::default();
            if let Ok(mut j) = jobs.lock() {
                j.insert(id, job.clone());
            }
            spawn_job(out, jobs, id, move |out, jobs| {
                let r = match &conn {
                    proto::Conn::ClaudeApi => api::models_claude(&job),
                    proto::Conn::Openai { base_url, slot } => {
                        api::models_openai(base_url, slot, &job)
                    }
                    proto::Conn::ClaudeCode { .. } | proto::Conn::Codex { .. } => Err(Fail::new(
                        "bad_request",
                        "A command-line program has no model list.",
                    )),
                };
                complete_job(&jobs, &out, id, &job, r, |list| proto::models(id, &list));
            });
        }
        Request::Detect { id, cli, program } => {
            let job = Job::default();
            if let Ok(mut table) = jobs.lock() {
                table.insert(id, job.clone());
            }
            spawn_job(out, jobs, id, move |out, jobs| {
                let result = cli::detect(cli, &program, &job);
                complete_job(&jobs, &out, id, &job, result, |(path, version)| {
                    proto::detected(id, &path, &version)
                });
            });
        }
        Request::KeySet { .. } | Request::KeyClear { .. } | Request::KeyHas { .. } => {}
    }
}

fn credential(req: Request, out: &Out) {
    match req {
        Request::KeySet { id, slot, key } => match keys::set(&slot, &key) {
            Ok(()) => out.send(proto::key(id, &slot, true)),
            Err(f) => out.send(proto::error(id, &f)),
        },
        Request::KeyClear { id, slot } => match keys::clear(&slot) {
            Ok(()) => out.send(proto::key(id, &slot, false)),
            Err(f) => out.send(proto::error(id, &f)),
        },
        Request::KeyHas { id, slot } => match keys::get(&slot) {
            Ok(k) => out.send(proto::key(id, &slot, k.is_some())),
            Err(f) => out.send(proto::error(id, &f)),
        },
        _ => {}
    }
}

fn complete_job<T>(
    jobs: &Jobs,
    out: &Out,
    id: u64,
    job: &Job,
    result: Result<T, Fail>,
    success: impl FnOnce(T) -> serde_json::Value,
) {
    let cancelled = jobs
        .lock()
        .ok()
        .and_then(|mut table| table.remove(&id).map(|_| job.is_cancelled()));
    let Some(cancelled) = cancelled else { return };
    let result = if cancelled
        && !matches!(&result, Err(f) if matches!(f.kind, "termination" | "provider_io"))
    {
        Err(Fail::new("cancelled", "Cancelled."))
    } else {
        result
    };
    match result {
        Ok(value) => out.send(success(value)),
        Err(f) => out.send(proto::error(id, &f)),
    }
}

fn spawn_job(out: &Out, jobs: &Jobs, id: u64, work: impl FnOnce(Out, Jobs) + Send + 'static) {
    let (worker_out, worker_jobs) = (out.clone(), jobs.clone());
    if let Err(e) = spawn(move || work(worker_out, worker_jobs)) {
        if let Ok(mut jobs) = jobs.lock() {
            jobs.remove(&id);
        }
        out.send(proto::error(
            id,
            &Fail::new("cli", format!("Could not start the provider worker: {e}")),
        ));
    }
}

fn spawn(f: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    BUSY.fetch_add(1, Ordering::AcqRel);
    let r = std::thread::Builder::new()
        .name("ai".into())
        .spawn(move || {
            f();
            BUSY.fetch_sub(1, Ordering::AcqRel);
        });
    if r.is_err() {
        BUSY.fetch_sub(1, Ordering::AcqRel);
    }
    r.map(|_| ())
}

#[test]
fn cancel_waits_for_the_owner_and_reports_termination_failure() {
    #[derive(Clone, Default)]
    struct Mail(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Mail {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mail = Mail::default();
    let out = Out::test_writer(mail.clone());
    let jobs: Jobs = Arc::default();
    let job = Job::default();
    jobs.lock().unwrap().insert(9, job.clone());
    handle(Request::Cancel { id: 9 }, &out, &jobs);
    assert!(mail.0.lock().unwrap().is_empty());
    assert!(jobs.lock().unwrap().contains_key(&9) && job.is_cancelled());
    complete_job(
        &jobs,
        &out,
        9,
        &job,
        Err::<(), _>(Fail::new("termination", "The helper did not stop.")),
        |_| unreachable!(),
    );
    let message: serde_json::Value = serde_json::from_slice(&mail.0.lock().unwrap()).unwrap();
    assert_eq!(message["kind"], "termination");
}
