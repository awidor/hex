//! The macOS dictation worker: ordered inference, processing, and output on
//! their own threads, over the transcription engine's model.
//!
//! Every transcript comes from MAI-Transcribe on the person's Azure
//! resource: there is no model to load, park, or download here, so the worker's engine starts as a cheap client
//! construction and `WorkerEvent::ModelFailed` can only mean an invalid
//! selection. What the worker owns is the pipeline around the request:
//! admission-capped, sequence-ordered output (a fast dictation never pastes
//! ahead of the one submitted before it), the shared output policy in
//! [`crate::dictation::modes::output`], Paste Last, and YOLO mode's Return,
//! which waits out its Escape window on the output worker's own loop.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::thread;
use std::time::Instant;

use color_eyre::eyre::Result;

use crate::continuation::InputActivity;
use crate::dictation::context::ContextSnapshot;
use crate::dictation::paste_last::LastDictation;
use crate::dictation::processor::ProcessingObservation;
use crate::dictation::{DictationClip, correction_watch};
use crate::history::History;
#[cfg(test)]
use crate::history::HistoryKind;
use crate::paste::{PasteMode, Paster};
use crate::transcription::engine::{PendingTranscript, TranscriptionEngine};
use crate::transcription::models::TranscriptionSelection;
use crate::transcription::transcriber::Transcriber;

const MAX_PENDING_OUTPUTS: usize = 16;

pub enum WorkerEvent {
    /// The engine never started, or a reload's activation failed.
    /// MAI-Transcribe holds no weights here, so this is never a download or a load failure: a
    /// missing API key fails the request that needs it instead, with the
    /// dictation's own error.
    ModelFailed(String),
    Completed {
        job_id: DictationJobId,
        target: TranscriptionTarget,
        result: Result<String, String>,
        processing: Option<ProcessingObservation>,
    },
    Stage {
        job_id: DictationJobId,
        stage: DictationJobStage,
    },
    Pasted {
        kind: PasteKind,
        result: Result<String, String>,
    },
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct DictationJobId(u64);

impl DictationJobId {
    pub const fn value(self) -> u64 {
        self.0
    }

    #[cfg(test)]
    pub(crate) const fn for_test(value: u64) -> Self {
        Self(value)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DictationJobStage {
    Transcribing,
    Processing,
}

#[derive(Clone, Copy, Debug)]
pub enum PasteKind {
    LastTranscript,
}

pub use crate::dictation::modes::output::OutputTarget as TranscriptionTarget;

struct InferenceJob {
    ticket: OutputTicket,
    job_id: DictationJobId,
    control: Arc<JobControl>,
    submitted_at: Instant,
    transcript: PendingTranscript,
    audio_ms: u64,
    prepare_ms: u128,
    target: TranscriptionTarget,
    context: ContextSnapshot,
    /// Labs › Return to app: the app the capture started in, which the
    /// paste returns to (macOS).
    return_to: Option<i32>,
    /// The language the model was asked for at submission.
    language: String,
    /// The clip, kept for History while Labs › Keep recordings is on.
    recording: Option<crate::history::Recording>,
    /// See [`JobTimings::send_gate`].
    send_gate: Option<crate::dictation::yolo_mode::SendGate>,
    /// Labs › Stop phrase: the words its capture ended with, read when the
    /// phrase was heard, removed from the transcript before processing.
    stop_phrase: Option<String>,
}

struct ProcessorJob {
    ticket: OutputTicket,
    job_id: DictationJobId,
    control: Arc<JobControl>,
    target: TranscriptionTarget,
    text: String,
    context: ContextSnapshot,
    return_to: Option<i32>,
    language: String,
    timings: JobTimings,
    recording: Option<crate::history::Recording>,
}

/// Pipeline timings carried from inference through output for the final log.
#[derive(Clone, Copy)]
struct JobTimings {
    total_started: Instant,
    queue_ms: u128,
    audio_ms: u64,
    prepare_ms: u128,
    inference_ms: u128,
    /// Only a shortcut's processed paste can send. An Escape after
    /// submission lets the text paste but skips Return.
    send_gate: Option<crate::dictation::yolo_mode::SendGate>,
}

struct CompletedTranscript {
    text: String,
    /// Labs › Rewrite by voice asked for nothing: finish without output even if
    /// some later stage left text behind.
    nothing: bool,
    /// Corrected transcript before mode processing.
    raw: String,
    application: Option<String>,
    /// [`crate::dictation::context::ContextSnapshot::bundle_name`].
    bundle_name: Option<String>,
    /// Labs › Return to app: the app the capture started in, which the
    /// paste returns to (macOS).
    return_to: Option<i32>,
    timings: JobTimings,
    processing: Option<ProcessingObservation>,
    recording: Option<crate::history::Recording>,
}

enum OutputJob {
    PreparePaste,
    Skipped {
        sequence: u64,
    },
    #[cfg(hex_capture)]
    Recent {
        ticket: OutputTicket,
        request: crate::paste::recent::Request,
    },
    Completed {
        ticket: OutputTicket,
        job_id: DictationJobId,
        control: Arc<JobControl>,
        target: TranscriptionTarget,
        result: Box<Result<CompletedTranscript, String>>,
    },
    Paste {
        ticket: OutputTicket,
        kind: PasteKind,
    },
}

impl OutputJob {
    fn sequence(&self) -> u64 {
        match self {
            Self::PreparePaste => u64::MAX,
            Self::Skipped { sequence } => *sequence,
            #[cfg(hex_capture)]
            Self::Recent { ticket, .. } => ticket.sequence(),
            Self::Completed { ticket, .. } => ticket.sequence(),
            Self::Paste { ticket, .. } => ticket.sequence(),
        }
    }

    fn disarm_ticket(self) {
        match self {
            Self::PreparePaste | Self::Skipped { .. } => {}
            #[cfg(hex_capture)]
            Self::Recent { ticket, .. } => ticket.disarm(),
            Self::Completed { ticket, .. } => ticket.disarm(),
            Self::Paste { ticket, .. } => ticket.disarm(),
        }
    }
}

#[derive(Default)]
struct JobControl {
    /// A printing stop's reply; dropping the job unanswered tells it the
    /// dictation was cancelled or failed.
    print: Mutex<Option<crate::control::PrintReply>>,
}

impl JobControl {
    fn answer_print(&self, transcript: crate::control::PrintedTranscript) {
        if let Some(reply) = self
            .print
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take()
        {
            reply.send(transcript);
        }
    }
}

mod ordered;
use ordered::{OrderedOutputs, OutputTicket, TicketKind};

pub struct DictationWorker {
    engine: Option<Arc<TranscriptionEngine>>,
    inference_jobs: Option<SyncSender<InferenceJob>>,
    output_jobs: Option<SyncSender<OutputJob>>,
    events: Receiver<WorkerEvent>,
    event_sender: mpsc::Sender<WorkerEvent>,
    state: Arc<Mutex<WorkerState>>,
    inference_worker: Option<thread::JoinHandle<()>>,
    processor_workers: Vec<thread::JoinHandle<()>>,
    output_worker: Option<thread::JoinHandle<()>>,
}

#[derive(Default)]
struct WorkerState {
    next_sequence: u64,
    jobs: BTreeSet<DictationJobId>,
    pending_pastes: usize,
    /// Sequences whose [`OutputTicket`] dropped unsettled; drained by the
    /// output worker so [`OrderedOutputs`] never wedges even if the output
    /// channel was full when the drop occurred.
    skipped: BTreeSet<u64>,
    /// Labs › Return to app: the app in front when the capture started,
    /// which its output returns to (macOS).
    return_to: Option<i32>,
    /// Whether the dictation shortcut, rather than `hex dictation`, started
    /// the capture now recording (Labs › YOLO mode).
    started_by_shortcut: bool,
}

impl WorkerState {
    fn next_output_sequence(&self) -> Result<u64, &'static str> {
        // Count accepted work even after it leaves a channel for ordered buffering.
        if self.jobs.len() + self.pending_pastes >= MAX_PENDING_OUTPUTS {
            return Err("dictation queue is full");
        }
        Ok(self.next_sequence)
    }
}

impl DictationWorker {
    pub fn start(
        activity: InputActivity,
        transformations: Arc<crate::personal_commands::TransformationClient>,
        history: Option<History>,
    ) -> Self {
        const PROCESSOR_WORKERS: usize = 2;
        // Admission caps accepted jobs, so a submitted job always has a slot.
        let (inference_jobs, inference_receiver) =
            mpsc::sync_channel::<InferenceJob>(MAX_PENDING_OUTPUTS);
        let (processor_jobs, processor_receiver) = mpsc::sync_channel::<ProcessorJob>(4);
        let (output_jobs, output_receiver) = mpsc::sync_channel::<OutputJob>(8);
        let (event_sender, events) = mpsc::channel();
        let state = Arc::new(Mutex::new(WorkerState::default()));

        let (_, selection) = crate::app_settings::transcription_selection();
        // Nothing is loaded or sent here: the transcriber only remembers the
        // language, and each dictation activates its own selection. A missing
        // API key is not a model failure: it fails the first request instead.
        let engine = Transcriber::load(&selection).and_then(TranscriptionEngine::start);
        let engine = match engine {
            Ok(engine) => {
                let _ = engine.run(|_| prioritize_inference_thread());
                let engine = Arc::new(engine);
                engine.share();
                Some(engine)
            }
            Err(error) => {
                let _ = event_sender.send(WorkerEvent::ModelFailed(error.to_string()));
                None
            }
        };

        let output_worker = thread::spawn({
            let state = state.clone();
            let events = event_sender.clone();
            move || run_output_worker(output_receiver, activity, history, &state, &events)
        });

        let processor_receiver = Arc::new(Mutex::new(processor_receiver));
        let processor_workers = (0..PROCESSOR_WORKERS)
            .map(|_| {
                let jobs = processor_receiver.clone();
                let output = output_jobs.clone();
                let events = event_sender.clone();
                let transformations = transformations.clone();
                thread::spawn(move || {
                    run_processor_worker(&jobs, &output, &events, &transformations)
                })
            })
            .collect();

        let inference_worker = thread::spawn({
            let output = output_jobs.clone();
            let events = event_sender.clone();
            move || run_inference_worker(inference_receiver, &processor_jobs, &output, &events)
        });

        Self {
            engine,
            inference_jobs: Some(inference_jobs),
            output_jobs: Some(output_jobs),
            events,
            event_sender,
            state,
            inference_worker: Some(inference_worker),
            processor_workers,
            output_worker: Some(output_worker),
        }
    }

    /// Labs › Return to app (macOS): remembers the app in front as this
    /// capture starts, so its paste can bring it back. Read only while the
    /// lab is on, and never Hex itself.
    pub fn remember_return_to_app(&self) {
        let return_to = crate::paste::return_to_app::capture_start();
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.return_to = return_to;
    }

    /// Records who started the capture now recording: a dictation shortcut,
    /// or a `hex dictation` command. Only a shortcut's paste may send
    /// (Labs › YOLO mode).
    pub fn set_started_by_shortcut(&self, by_shortcut: bool) {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.started_by_shortcut = by_shortcut;
    }

    #[cfg(hex_capture)]
    pub(crate) fn started_by_shortcut(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .started_by_shortcut
    }

    /// Hands the clip to the engine at once, so its live stream finishes
    /// before any later capture begins one; the job then waits in order.
    pub fn transcribe(
        &self,
        clip: DictationClip,
        target: TranscriptionTarget,
        context: ContextSnapshot,
        stop_phrase: Option<String>,
    ) -> Result<DictationJobId, &'static str> {
        self.submit(clip, target, context, None, stop_phrase)
    }

    /// Like a paste, but the transcript (processed unless `raw`) goes to
    /// `print`.
    pub fn transcribe_printed(
        &self,
        clip: DictationClip,
        print: crate::control::PrintReply,
        raw: bool,
        context: ContextSnapshot,
        stop_phrase: Option<String>,
    ) -> Result<DictationJobId, &'static str> {
        let target = if raw {
            TranscriptionTarget::RawPrint
        } else {
            TranscriptionTarget::Print
        };
        self.submit(clip, target, context, Some(print), stop_phrase)
    }

    fn submit(
        &self,
        mut clip: DictationClip,
        target: TranscriptionTarget,
        context: ContextSnapshot,
        print: Option<crate::control::PrintReply>,
        stop_phrase: Option<String>,
    ) -> Result<DictationJobId, &'static str> {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let job_id = DictationJobId(state.next_output_sequence()?);
        // Labs › Return to app: only a paste returns to an app; a printing
        // stop and the service never paste.
        let return_to = matches!(
            target,
            TranscriptionTarget::Paste | TranscriptionTarget::RawPaste
        )
        .then(|| state.return_to.take())
        .flatten();
        let (Some(engine), Some(jobs), Some(output)) =
            (&self.engine, &self.inference_jobs, &self.output_jobs)
        else {
            return Err("dictation worker is unavailable");
        };
        let control = Arc::new(JobControl {
            print: Mutex::new(print),
        });
        let (_, selection) = crate::app_settings::transcription_selection();
        let language = selection.language.clone();
        let submitted_at = Instant::now();
        let audio_ms = clip.duration_ms();
        let send_gate = (matches!(target, TranscriptionTarget::Paste) && state.started_by_shortcut)
            .then(crate::dictation::yolo_mode::SendGate::open);
        // Labs › Words on screen: this capture's terms belong to its
        // whole-clip run and no other job. A live session takes no phrases,
        // so a capture with terms gives up its stream for the whole-clip
        // request, whose phrase list is read as it is sent; a capture
        // without terms keeps it.
        let screen_terms = context.screen_terms.clone();
        let keeps_stream = screen_terms.is_empty() || !crate::dictation::vocabulary::uses_terms();
        let stream = clip.take_stream().filter(|_| keeps_stream);
        let _capture = clip.take_capture_marker();
        let samples = clip.into_transcription_samples();
        crate::dictation::diagnostics::persist(&samples);
        let recording = match target {
            TranscriptionTarget::Service => None,
            _ => crate::history::Recording::keep(&samples),
        };
        let prepare_ms = submitted_at.elapsed().as_millis();
        let offline = Box::new(move |model: &mut Transcriber, samples: Vec<f32>| {
            let _busy = DictationInference::begin();
            let transcriber = model
                .activate(&selection)
                .map_err(|error| error.to_string())?;
            crate::dictation::vocabulary::for_capture(&screen_terms, || {
                transcriber.transcribe(&samples)
            })
            // A clip that could not be sent is kept to transcribe later.
            .map_err(|error| crate::transcription::failed_clips::describe(&samples, &error))
        });
        let transcript = engine
            .finish_with(stream, samples, offline)
            .map_err(|_| "dictation worker is unavailable")?;
        let ticket = OutputTicket::new(
            job_id.0,
            TicketKind::Dictation { job_id, target },
            self.state.clone(),
            output.clone(),
            self.event_sender.clone(),
        );
        match jobs.try_send(InferenceJob {
            ticket,
            job_id,
            control,
            submitted_at,
            transcript,
            audio_ms,
            prepare_ms,
            target,
            context,
            return_to,
            language,
            recording,
            send_gate,
            stop_phrase,
        }) {
            Ok(()) => {
                state.next_sequence += 1;
                state.jobs.insert(job_id);
                Ok(job_id)
            }
            Err(error) => {
                let message = match error {
                    TrySendError::Full(job) => {
                        job.ticket.disarm();
                        "dictation queue is full"
                    }
                    TrySendError::Disconnected(job) => {
                        job.ticket.disarm();
                        "dictation worker is unavailable"
                    }
                };
                Err(message)
            }
        }
    }

    /// The engine that streams hotkey captures while they are recorded.
    pub fn engine(&self) -> Option<Arc<TranscriptionEngine>> {
        self.engine.clone()
    }

    pub fn prepare_paste(&self) {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if !state.jobs.is_empty() || state.pending_pastes > 0 {
            return;
        }
        drop(state);
        let Some(output_jobs) = &self.output_jobs else {
            return;
        };
        let _ = output_jobs.try_send(OutputJob::PreparePaste);
    }

    /// Switches the language after the work already handed to the engine.
    pub fn reload(&self, selection: TranscriptionSelection) -> Result<(), &'static str> {
        let events = self.event_sender.clone();
        self.engine
            .as_ref()
            .ok_or("dictation worker is unavailable")?
            .run(move |model| {
                let _busy = DictationInference::begin();
                if let Err(error) = model.activate(&selection) {
                    let _ = events.send(WorkerEvent::ModelFailed(error.to_string()));
                }
            })
            .map_err(|_| "dictation worker is unavailable")
    }

    pub fn paste_last(&self) -> Result<(), &'static str> {
        #[cfg(hex_capture)]
        if crate::paste::recent::enabled() {
            return self.paste_recent(crate::paste::recent::Request {
                id: None,
                target: crate::paste::recent::Target::capture()
                    .ok_or("could not confirm the paste target")?,
            });
        }
        self.submit_paste(PasteKind::LastTranscript)
    }

    fn submit_paste(&self, kind: PasteKind) -> Result<(), &'static str> {
        self.enqueue_paste(kind, |ticket| OutputJob::Paste { ticket, kind })
    }

    #[cfg(hex_capture)]
    pub(crate) fn paste_recent(
        &self,
        request: crate::paste::recent::Request,
    ) -> Result<(), &'static str> {
        self.enqueue_paste(PasteKind::LastTranscript, |ticket| OutputJob::Recent {
            ticket,
            request,
        })
    }

    fn enqueue_paste(
        &self,
        kind: PasteKind,
        job: impl FnOnce(OutputTicket) -> OutputJob,
    ) -> Result<(), &'static str> {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let sequence = state.next_output_sequence()?;
        let output = self
            .output_jobs
            .as_ref()
            .ok_or("dictation worker is unavailable")?;
        let ticket = OutputTicket::new(
            sequence,
            TicketKind::Paste(kind),
            self.state.clone(),
            output.clone(),
            self.event_sender.clone(),
        );
        match output.try_send(job(ticket)) {
            Ok(()) => {
                state.next_sequence += 1;
                state.pending_pastes += 1;
                Ok(())
            }
            Err(error) => {
                let message = match error {
                    TrySendError::Full(job) => {
                        job.disarm_ticket();
                        "dictation queue is full"
                    }
                    TrySendError::Disconnected(job) => {
                        job.disarm_ticket();
                        "dictation worker is unavailable"
                    }
                };
                Err(message)
            }
        }
    }

    pub fn try_recv(&self) -> Option<WorkerEvent> {
        self.events.try_recv().ok()
    }

    pub fn is_busy(&self) -> bool {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        !state.jobs.is_empty() || state.pending_pastes > 0
    }

    pub fn pending_count(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .jobs
            .len()
    }

    fn shutdown(&mut self) {
        // Accepted jobs still finish: the inference worker drains its queue.
        self.inference_jobs.take();
        join_worker(self.inference_worker.take(), "dictation inference");
        for worker in self.processor_workers.drain(..) {
            join_worker(Some(worker), "dictation processing");
        }
        self.output_jobs.take();
        join_worker(self.output_worker.take(), "dictation output");
    }
}

impl Drop for DictationWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_output_worker(
    jobs: Receiver<OutputJob>,
    activity: InputActivity,
    history: Option<History>,
    state: &Mutex<WorkerState>,
    events: &mpsc::Sender<WorkerEvent>,
) {
    let mut paster = Paster::new(activity);
    let mut last_transcript = None;
    let mut ordered = OrderedOutputs::default();
    let mut pending = PendingSend::default();
    'jobs: loop {
        // A YOLO Return waits out its window here, not in a sleep: the worker
        // keeps taking jobs, and wakes when Return is due.
        let job = match pending.deadline() {
            None => jobs
                .recv()
                .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
            Some(due) => jobs.recv_timeout(due.saturating_duration_since(Instant::now())),
        };
        let job = match job {
            Ok(job) => job,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                pending.resolve(
                    crate::dictation::context::frontmost_pid(),
                    &mut |text, mode| paster.paste(text, mode),
                    history.as_ref(),
                );
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        // Any job (a new dictation starting, a paste, a cancel) means the
        // person moved on before Return went.
        pending.cancel(history.as_ref());
        if matches!(job, OutputJob::PreparePaste) {
            paster.prepare();
            continue;
        }
        let skipped = {
            let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
            std::mem::take(&mut state.skipped)
        };
        let mut ready = Vec::new();
        for sequence in skipped {
            ready.extend(ordered.skip(sequence));
        }
        ready.extend(ordered.push(job));
        for job in ready {
            let event = match job {
                OutputJob::PreparePaste | OutputJob::Skipped { .. } => continue,
                #[cfg(hex_capture)]
                OutputJob::Recent { ticket, request } => {
                    let result = request
                        .insert(&mut paster, history.as_ref())
                        .map_err(|e| e.to_string());
                    ticket.settle();
                    WorkerEvent::Pasted {
                        kind: PasteKind::LastTranscript,
                        result,
                    }
                }
                job => finish_output(
                    job,
                    &mut |text, mode| paster.paste(text, mode),
                    &mut last_transcript,
                    history.as_ref(),
                    &mut pending,
                ),
            };
            if events.send(event).is_err() {
                break 'jobs;
            }
        }
    }
    // Stopping: a waiting Return still gets its window, and History saves
    // what its worker hasn't yet.
    pending.drain(
        crate::dictation::context::frontmost_pid,
        &mut |text, mode| paster.paste(text, mode),
        history.as_ref(),
    );
    if let Some(history) = &history {
        history.flush();
    }
}

fn run_processor_worker(
    jobs: &Mutex<Receiver<ProcessorJob>>,
    output: &SyncSender<OutputJob>,
    events: &mpsc::Sender<WorkerEvent>,
    transformations: &crate::personal_commands::TransformationClient,
) {
    loop {
        let job = jobs
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .recv();
        let Ok(job) = job else { break };
        let mut processed =
            process_job_text(&job, crate::dictation::config::dictation_profiles, || {
                let _ = events.send(WorkerEvent::Stage {
                    job_id: job.job_id,
                    stage: DictationJobStage::Processing,
                });
            });
        processed.apply_transformations(
            transformations,
            &job.context,
            &AtomicBool::new(false),
            crate::dictation::processor::Source::Dictation,
        );
        if let Some(observation) = &processed.observation
            && let Some(error) = &observation.fallback
        {
            tracing::warn!(
                profile = observation.profile,
                %error,
                "dictation processing fell back to the previous pipeline output"
            );
        }
        if output
            .send(OutputJob::Completed {
                ticket: job.ticket,
                job_id: job.job_id,
                control: job.control,
                target: job.target,
                result: Box::new(Ok(CompletedTranscript {
                    text: processed.text,
                    nothing: processed.nothing,
                    raw: job.text,
                    application: job.context.application,
                    bundle_name: job.context.bundle_name,
                    return_to: job.return_to,
                    timings: job.timings,
                    processing: processed.observation,
                    recording: job.recording,
                })),
            })
            .is_err()
        {
            break;
        }
    }
}

/// Select processing when the worker reaches the job; the stage precedes processing.
fn process_job_text(
    job: &ProcessorJob,
    profiles: impl FnOnce() -> crate::dictation::processor::Profiles,
    processing: impl FnOnce(),
) -> crate::dictation::processor::Processed {
    let profiles = profiles();
    // A voice prompt can run a request even when the mode's own rewrite and
    // transformations are off, so the HUD shows its stage too.
    if profiles.processes(&job.context)
        || profiles.voice_prompts(
            &job.text,
            &job.language,
            &job.context,
            crate::dictation::processor::Source::Dictation,
        )
    {
        processing();
    }
    profiles.process_cancellable(
        &job.text,
        &job.language,
        &job.context,
        &AtomicBool::new(false),
        crate::dictation::processor::Source::Dictation,
    )
}

#[cfg(hex_capture)]
mod words;
#[cfg(hex_capture)]
pub use words::transcribe_with_words;
#[cfg(all(test, hex_capture))]
use words::{WORD_CHUNK_SAMPLES, transcribe_in_chunks};

/// Waits for each accepted job's transcript in submission order, then hands
/// it to processing. The engine thread runs the inference itself.
fn run_inference_worker(
    jobs: Receiver<InferenceJob>,
    processor_jobs: &SyncSender<ProcessorJob>,
    output: &SyncSender<OutputJob>,
    events: &mpsc::Sender<WorkerEvent>,
) {
    while let Ok(job) = jobs.recv() {
        let _busy = DictationInference::begin();
        let _ = events.send(WorkerEvent::Stage {
            job_id: job.job_id,
            stage: DictationJobStage::Transcribing,
        });
        let total_started = job.submitted_at;
        let queue_ms = total_started.elapsed().as_millis();
        let inference_started = Instant::now();
        let audio_ms = job.audio_ms;
        let result = job.transcript.wait().map(|transcribed| {
            tracing::info!(
                source = transcribed.source.label(),
                finish_ms = transcribed.finish_ms,
                audio_ms,
                "transcribed dictation"
            );
            let raw = transcribed.text;
            // Labs › Stop phrase: the words that finished this capture never
            // reach the text, and a capture that was only the phrase reads as
            // empty.
            let corrected = match crate::dictation::modes::output::prepare_transcript(
                raw.clone(),
                job.stop_phrase.as_deref(),
                job.target,
            ) {
                crate::dictation::modes::output::PreparedTranscript::Ready(text) => text,
                crate::dictation::modes::output::PreparedTranscript::StopPhraseOnly
                | crate::dictation::modes::output::PreparedTranscript::Empty => String::new(),
            };
            tracing::debug!(
                raw_transcript = raw,
                corrected_transcript = corrected,
                "prepared transcript"
            );
            corrected
        });
        let timings = JobTimings {
            total_started,
            queue_ms,
            audio_ms,
            prepare_ms: job.prepare_ms,
            inference_ms: inference_started.elapsed().as_millis(),
            send_gate: job.send_gate,
        };
        let target = job.target;
        match result {
            Ok(text) if target.processes() && !text.trim().is_empty() => {
                if processor_jobs
                    .send(ProcessorJob {
                        ticket: job.ticket,
                        job_id: job.job_id,
                        control: job.control,
                        target,
                        text,
                        context: job.context,
                        return_to: job.return_to,
                        language: job.language,
                        timings,
                        recording: job.recording,
                    })
                    .is_err()
                {
                    break;
                }
            }
            result => {
                let application = job.context.application;
                let bundle_name = job.context.bundle_name;
                let recording = job.recording;
                let result = result.map(|text| CompletedTranscript {
                    raw: text.clone(),
                    text,
                    nothing: false,
                    application,
                    bundle_name,
                    return_to: job.return_to,
                    timings,
                    processing: None,
                    recording,
                });
                if output
                    .send(OutputJob::Completed {
                        ticket: job.ticket,
                        job_id: job.job_id,
                        control: job.control,
                        target,
                        result: Box::new(result),
                    })
                    .is_err()
                {
                    break;
                }
            }
        }
    }
}

fn join_worker(worker: Option<thread::JoinHandle<()>>, name: &str) {
    if let Some(worker) = worker
        && worker.join().is_err()
    {
        tracing::error!(worker = name, "worker panicked during shutdown");
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn prioritize_inference_thread() {
    // The engine thread sends each dictation's request and waits for its
    // transcript, so it runs at the class the person waiting is served at.
    const QOS_CLASS_USER_INTERACTIVE: u32 = 0x21;
    unsafe extern "C" {
        fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
    }
    // SAFETY: This configures only the calling worker thread using the public
    // macOS pthread QoS API. Relative priority zero is valid for this class.
    let status = unsafe { pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0) };
    if status == 0 {
        tracing::info!("dictation inference worker uses user-interactive QoS");
    } else {
        tracing::warn!(status, "could not raise dictation inference worker QoS");
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn prioritize_inference_thread() {}

static DICTATION_INFERENCE: AtomicUsize = AtomicUsize::new(0);

struct DictationInference;

impl DictationInference {
    fn begin() -> Self {
        DICTATION_INFERENCE.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for DictationInference {
    fn drop(&mut self) {
        DICTATION_INFERENCE.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Whether dictation is capturing or running inference. Meeting
/// transcription starts no chunk while this holds. A capture counts from its
/// press: a chunk already running then finishes during the hold threshold
/// and release tail, before the clip needs the model.
pub(crate) fn dictation_busy() -> bool {
    DICTATION_INFERENCE.load(Ordering::Acquire) > 0
        || crate::audio::recording_environment::capture_active()
        || crate::audio::recording_environment::intentional_recording_active()
}

/// Runs `work` at utility QoS on the dictation inference thread, then
/// restores its user-interactive class.
pub(crate) fn at_background_priority<R>(work: impl FnOnce() -> R) -> R {
    const QOS_CLASS_USER_INTERACTIVE: u32 = 0x21;
    const QOS_CLASS_UTILITY: u32 = 0x11;
    unsafe extern "C" {
        fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
    }
    // SAFETY: These configure only the calling thread using the public macOS
    // pthread QoS API. Relative priority zero is valid for both classes.
    unsafe { pthread_set_qos_class_self_np(QOS_CLASS_UTILITY, 0) };
    let result = work();
    unsafe { pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0) };
    result
}

/// Runs the calling thread at utility QoS for background transcription.
pub(crate) fn deprioritize_background_thread() {
    const QOS_CLASS_UTILITY: u32 = 0x11;
    unsafe extern "C" {
        fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
    }
    // SAFETY: This configures only the calling thread using the public macOS
    // pthread QoS API. Relative priority zero is valid for this class.
    let status = unsafe { pthread_set_qos_class_self_np(QOS_CLASS_UTILITY, 0) };
    if status != 0 {
        tracing::warn!(status, "could not lower background transcription QoS");
    }
}

fn finish_output(
    job: OutputJob,
    paste: &mut impl FnMut(&str, PasteMode) -> Result<String>,
    last_transcript: &mut Option<LastDictation>,
    history: Option<&History>,
    pending: &mut PendingSend,
) -> WorkerEvent {
    match job {
        OutputJob::PreparePaste => unreachable!("paste preparation bypasses ordered output"),
        OutputJob::Skipped { .. } => unreachable!("skipped sequences never reach finish_output"),
        #[cfg(hex_capture)]
        OutputJob::Recent { .. } => unreachable!("a recent paste uses its own insertion adapter"),
        OutputJob::Completed {
            ticket,
            job_id,
            control,
            target,
            result,
        } => {
            let result = *result;
            let processing = result
                .as_ref()
                .ok()
                .and_then(|result| result.processing.clone());
            let result = result.and_then(|completed| {
                output_history::deliver_completed(
                    target,
                    completed,
                    paste,
                    last_transcript,
                    history,
                    pending,
                )
            });
            if target.is_print() {
                control.answer_print(match &result {
                    Ok(text) if text.trim().is_empty() => {
                        crate::control::PrintedTranscript::NoSpeech
                    }
                    Ok(text) => crate::control::PrintedTranscript::Text(text.clone()),
                    Err(error) => crate::control::PrintedTranscript::Failed(error.clone()),
                });
            }
            ticket.settle();
            WorkerEvent::Completed {
                job_id,
                target,
                result,
                processing,
            }
        }
        OutputJob::Paste { ticket, kind } => {
            let result = match kind {
                PasteKind::LastTranscript => output_history::paste_last(
                    last_transcript.as_ref(),
                    history.and_then(History::recovered_output),
                    paste,
                ),
            };
            ticket.settle();
            WorkerEvent::Pasted { kind, result }
        }
    }
}

mod output_history;
#[cfg(test)]
use output_history::record_history;
mod pending_return;
use pending_return::PendingSend;

#[cfg(test)]
mod tests {
    use super::*;

    use color_eyre::eyre::eyre;

    fn processing_job(target: TranscriptionTarget) -> ProcessorJob {
        ProcessorJob {
            ticket: OutputTicket::for_test(0),
            job_id: DictationJobId(0),
            control: Arc::new(JobControl::default()),
            target,
            text: "raw instruction".into(),
            context: ContextSnapshot::default(),
            return_to: None,
            language: "en".into(),
            timings: JobTimings {
                total_started: Instant::now(),
                queue_ms: 0,
                audio_ms: 1000,
                prepare_ms: 0,
                inference_ms: 0,
                send_gate: None,
            },
            recording: None,
        }
    }

    #[test]
    fn ordinary_processing_snapshots_modes_before_stage_and_keeps_transformations() {
        use crate::dictation::processor::{Profile, Profiles};
        use std::cell::Cell;

        for transformations in [vec![], vec!["fixture-transform".to_string()]] {
            let loaded = Cell::new(false);
            let stage_sent = Cell::new(false);
            let processed = process_job_text(
                &processing_job(TranscriptionTarget::Paste),
                || {
                    assert!(!stage_sent.get());
                    loaded.set(true);
                    Profiles::new(
                        Profile::new("Global", "").transformations(transformations.clone()),
                    )
                },
                || {
                    assert!(loaded.get());
                    stage_sent.set(true);
                },
            );
            assert!(loaded.get());
            assert_eq!(stage_sent.get(), !transformations.is_empty());
            assert_eq!(processed.text, "raw instruction");
            assert_eq!(processed.transformations, transformations);
        }
    }

    #[test]
    fn yolo_sends_yep_only_after_a_successful_paste() {
        use crate::app_settings::LabsSettings;
        use crate::dictation::yolo_mode::{ESCAPE_WINDOW, SendGate};
        use std::sync::atomic::AtomicU64;
        static ESCAPES: AtomicU64 = AtomicU64::new(0);
        let mut labs = LabsSettings {
            yolo_mode: true,
            yolo_mode_apps: vec!["Messages".into()],
            ..Default::default()
        };
        crate::labs::apply(&labs);

        let deliver = |text: Result<&str, &str>, app: &str, paste_succeeds: bool| {
            let mut calls = Vec::new();
            let mut paste = |text: &str, mode| {
                calls.push(match mode {
                    PasteMode::Return => "Return".into(),
                    PasteMode::CopyOnly => format!("copy {text}"),
                    _ => format!("paste {text}"),
                });
                if !paste_succeeds {
                    return Err(eyre!("failed insertion"));
                }
                Ok(text.to_owned())
            };
            let mut pending = PendingSend::default();
            let result = text
                .map(|text| CompletedTranscript {
                    raw: "yep".into(),
                    text: text.into(),
                    nothing: false,
                    application: Some(app.into()),
                    bundle_name: None,
                    return_to: None,
                    timings: JobTimings {
                        audio_ms: 1_000,
                        send_gate: Some(SendGate::on(&ESCAPES, Instant::now() - ESCAPE_WINDOW)),
                        ..processing_job(TranscriptionTarget::Paste).timings
                    },
                    processing: None,
                    recording: None,
                })
                .map_err(str::to_owned);
            finish_output(
                OutputJob::Completed {
                    ticket: OutputTicket::for_test(1),
                    job_id: DictationJobId(1),
                    control: Arc::new(JobControl::default()),
                    target: TranscriptionTarget::Paste,
                    result: Box::new(result),
                },
                &mut paste,
                &mut Some(LastDictation::new("older dictation".to_owned(), false)),
                None,
                &mut pending,
            );
            // Return waits on the worker's loop, never inside the delivery.
            pending.resolve(crate::dictation::context::frontmost_pid(), &mut paste, None);
            calls
        };
        assert_eq!(
            deliver(Ok("yep"), "Messages", true),
            ["paste yep", "Return"]
        );
        assert_eq!(deliver(Ok("yep"), "Messages", false), ["paste yep"]);
        assert_eq!(deliver(Ok("yep"), "Notes", true), ["paste yep"]);
        for no_text in [Ok(""), Ok(" \t\n"), Err("failed transcription")] {
            assert!(deliver(no_text, "Messages", true).is_empty());
        }
        labs.copy_only = true;
        crate::labs::apply(&labs);
        assert_eq!(
            deliver(Ok("yep"), "Messages", true),
            ["paste yep", "Return"],
            "YOLO mode's apps paste and send through Copy dictation only"
        );
        assert_eq!(deliver(Ok("yep"), "Notes", true), ["copy yep"]);
        crate::labs::apply(&LabsSettings::default());
        assert_eq!(deliver(Ok("yep"), "Messages", true), ["paste yep"]);
    }

    #[test]
    fn a_failed_paste_keeps_the_dictation_for_paste_last() {
        let text = "the dictation whose paste failed";
        let mut last_transcript = Some(LastDictation::new("an older dictation".to_string(), false));
        let event = finish_output(
            OutputJob::Completed {
                ticket: OutputTicket::for_test(1),
                job_id: DictationJobId(1),
                control: Arc::new(JobControl::default()),
                target: TranscriptionTarget::Paste,
                result: Box::new(Ok(CompletedTranscript {
                    text: text.into(),
                    nothing: false,
                    raw: text.into(),
                    application: None,
                    bundle_name: None,
                    return_to: None,
                    timings: JobTimings {
                        total_started: Instant::now(),
                        queue_ms: 0,
                        audio_ms: 2_000,
                        prepare_ms: 0,
                        inference_ms: 0,
                        send_gate: None,
                    },
                    processing: None,
                    recording: None,
                })),
            },
            &mut |_, _| Err(eyre!("clipboard changed while Hex was preserving it")),
            &mut last_transcript,
            None,
            &mut PendingSend::default(),
        );

        assert!(matches!(
            event,
            WorkerEvent::Completed { result: Err(_), .. }
        ));
        assert_eq!(
            last_transcript.as_ref().map(LastDictation::text),
            Some(text)
        );
    }

    #[test]
    fn paste_last_reinserts_a_signed_dictation_standalone() {
        for (signed, expected) in [(true, "standalone"), (false, "continue")] {
            let mut last_transcript = Some(LastDictation::new(
                "we ship friday\nSent from Hex".to_string(),
                signed,
            ));
            let mut mode = None;
            let event = finish_output(
                OutputJob::Paste {
                    ticket: OutputTicket::for_test(1),
                    kind: PasteKind::LastTranscript,
                },
                &mut |text, paste_mode| {
                    assert_eq!(text, "we ship friday\nSent from Hex");
                    mode = Some(match paste_mode {
                        PasteMode::Standalone => "standalone",
                        PasteMode::Continue => "continue",
                        PasteMode::CopyOnly | PasteMode::Send | PasteMode::Return => "other",
                    });
                    Ok(text.to_owned())
                },
                &mut last_transcript,
                None,
                &mut PendingSend::default(),
            );

            assert!(matches!(event, WorkerEvent::Pasted { result: Ok(_), .. }));
            assert_eq!(mode, Some(expected));
        }
    }

    #[test]
    fn a_salvaged_dictation_is_copied_and_kept_for_paste_last_and_history() {
        // A normal salvage is processed before it is copied; a raw one is
        // copied as heard and recorded as raw history. Neither is pasted.
        for (target, kind) in [
            (TranscriptionTarget::CopyOnlyPaste, HistoryKind::Dictation),
            (TranscriptionTarget::RawCopyOnlyPaste, HistoryKind::Raw),
        ] {
            let directory = std::env::temp_dir().join(format!(
                "hex-dictation-salvage-{}-{target:?}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&directory);
            std::fs::create_dir_all(&directory).unwrap();
            let history = History::new(crate::history::HistoryStore::open(
                directory.join("history.json"),
                crate::history::HistoryRetention::Week,
                crate::history::now_ms(),
            ));
            let text = "the part of the dictation the microphone heard";
            let mut pasted = None;
            let mut last_transcript = None;
            let event = finish_output(
                OutputJob::Completed {
                    ticket: OutputTicket::for_test(1),
                    job_id: DictationJobId(1),
                    control: Arc::new(JobControl::default()),
                    target,
                    result: Box::new(Ok(CompletedTranscript {
                        text: text.into(),
                        nothing: false,
                        raw: text.into(),
                        application: Some("Call".into()),
                        bundle_name: None,
                        return_to: None,
                        timings: JobTimings {
                            total_started: Instant::now(),
                            queue_ms: 0,
                            audio_ms: 4_000,
                            prepare_ms: 0,
                            inference_ms: 0,
                            send_gate: None,
                        },
                        processing: None,
                        recording: None,
                    })),
                },
                &mut |pasted_text, mode| {
                    pasted = Some((pasted_text.to_string(), mode));
                    Ok(pasted_text.to_owned())
                },
                &mut last_transcript,
                Some(&history),
                &mut PendingSend::default(),
            );

            assert!(matches!(
                event,
                WorkerEvent::Completed {
                    result: Ok(ref completed),
                    ..
                } if completed.as_str() == text
            ));
            let (pasted_text, mode) = pasted.expect("the transcript reaches the clipboard");
            assert_eq!(pasted_text, text);
            assert!(
                matches!(mode, PasteMode::CopyOnly),
                "{target:?}: an interrupted dictation is copied, never pasted"
            );
            assert_eq!(
                last_transcript.as_ref().map(LastDictation::text),
                Some(text)
            );
            let entries = history.recent(1);
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].kind, kind, "{target:?}");
            assert_eq!(entries[0].final_text, text);
            assert_eq!(entries[0].application.as_deref(), Some("Call"));
            let _ = std::fs::remove_dir_all(&directory);
        }
    }

    /// Labs › YOLO mode: Escape after the release keeps the paste and skips
    /// the Return, so History records a dictation rather than a send.
    #[test]
    fn escape_after_release_pastes_a_yolo_dictation_without_return() {
        // Escape, a moved app, and a cancel are `pending_return`'s tests;
        // here History tells a send from a dictation.
        use crate::dictation::yolo_mode::SendGate;
        let directory =
            std::env::temp_dir().join(format!("hex-dictation-yolo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let history = History::new(crate::history::HistoryStore::open(
            directory.join("history.json"),
            crate::history::HistoryRetention::Week,
            crate::history::now_ms(),
        ));
        for sent in [false, true] {
            let mut completed = CompletedTranscript {
                text: "a long message".into(),
                nothing: false,
                raw: "a long message".into(),
                application: None,
                bundle_name: None,
                return_to: None,
                timings: JobTimings {
                    total_started: Instant::now(),
                    queue_ms: 0,
                    audio_ms: 3_000,
                    prepare_ms: 0,
                    inference_ms: 0,
                    send_gate: Some(SendGate::open()),
                },
                processing: None,
                recording: None,
            };
            record_history(&history, TranscriptionTarget::Paste, sent, &mut completed);
        }
        let kinds: Vec<_> = history
            .recent(2)
            .into_iter()
            .map(|entry| entry.kind)
            .collect();
        assert!(kinds.contains(&HistoryKind::Dictation) && kinds.contains(&HistoryKind::Send));
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn parallel_processing_results_are_released_in_submission_order() {
        let mut outputs = OrderedOutputs::default();
        let job = |sequence| OutputJob::Paste {
            ticket: OutputTicket::for_test(sequence),
            kind: PasteKind::LastTranscript,
        };

        assert!(outputs.push(job(1)).is_empty());
        assert_eq!(
            outputs
                .push(job(0))
                .into_iter()
                .map(|job| job.sequence())
                .collect::<Vec<_>>(),
            [0, 1]
        );
        assert_eq!(
            outputs
                .push(job(2))
                .into_iter()
                .map(|job| job.sequence())
                .collect::<Vec<_>>(),
            [2]
        );
    }

    #[test]
    fn ordered_waiting_outputs_remain_bounded_after_channel_drain() {
        let (output_sender, output_receiver) = mpsc::sync_channel(1);
        let (event_sender, events) = mpsc::channel();
        let worker = DictationWorker {
            engine: None,
            inference_jobs: None,
            output_jobs: Some(output_sender),
            events,
            event_sender,
            state: Arc::new(Mutex::new(WorkerState {
                next_sequence: 1,
                jobs: BTreeSet::from([DictationJobId(0)]),
                pending_pastes: 0,
                skipped: BTreeSet::new(),
                return_to: None,
                started_by_shortcut: false,
            })),
            inference_worker: None,
            processor_workers: Vec::new(),
            output_worker: None,
        };
        let mut ordered = OrderedOutputs::default();
        for _ in 1..MAX_PENDING_OUTPUTS {
            worker.paste_last().unwrap();
            assert!(ordered.push(output_receiver.try_recv().unwrap()).is_empty());
        }
        assert_eq!(worker.paste_last(), Err("dictation queue is full"));
        assert_eq!(ordered.waiting.len(), MAX_PENDING_OUTPUTS - 1);
        assert_eq!(
            worker.state.lock().unwrap().next_sequence,
            MAX_PENDING_OUTPUTS as u64
        );

        worker.state.lock().unwrap().jobs.remove(&DictationJobId(0));
        worker.paste_last().unwrap();
        assert_eq!(
            output_receiver.try_recv().unwrap().sequence(),
            MAX_PENDING_OUTPUTS as u64
        );
    }

    #[cfg(hex_capture)]
    #[test]
    fn chunked_word_transcription_keeps_word_times_across_chunks() {
        use crate::transcription::{Transcript, TranscriptSegment};
        let span = |start_ms, end_ms, text: &str| TranscriptSegment {
            start_ms,
            end_ms,
            text: text.into(),
            speaker: None,
        };
        // Loud audio with explicit 200 ms silent pauses centered at 8 s and 16 s
        // so quiet-span cuts land on those pauses instead of arbitrary sample edges.
        let mut samples = vec![0.4; 16_000 * 22];
        samples[16_000 * 8 - 1_600..16_000 * 8 + 1_600].fill(0.0);
        samples[16_000 * 16 - 1_600..16_000 * 16 + 1_600].fill(0.0);
        let mut calls = Vec::new();
        let merged = transcribe_in_chunks(samples, 16_000 * 10, |chunk| {
            calls.push(chunk.len());
            let chunk_index = calls.len();
            Ok(Transcript {
                text: format!(" part {chunk_index} "),
                segments: vec![span(0, 900, " part ")],
                words: vec![
                    span(-5, 400, " part"),
                    span(450, 300, "two"),
                    span(500, 600, "  "),
                ],
                locale: None,
            })
        })
        .unwrap();
        assert_eq!(calls.len(), 3);
        assert!(calls.iter().all(|&len| len <= 16_000 * 10));
        let second_ms = (calls[0] / 16) as i64;
        let third_ms = ((calls[0] + calls[1]) / 16) as i64;
        // Cuts landed inside the silent pauses around 8 s and 16 s.
        assert!(
            (7_900..=8_100).contains(&second_ms),
            "cut 1 at {second_ms} ms"
        );
        assert!(
            (15_900..=16_100).contains(&third_ms),
            "cut 2 at {third_ms} ms"
        );
        assert_eq!(merged.text, "part 1 part 2 part 3");
        let words = merged
            .words
            .iter()
            .map(|word| (word.start_ms, word.end_ms, word.text.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(
            words,
            [
                (0, 400, "part"),
                (450, 450, "two"),
                (second_ms, second_ms + 400, "part"),
                (second_ms + 450, second_ms + 450, "two"),
                (third_ms, third_ms + 400, "part"),
                (third_ms + 450, third_ms + 450, "two"),
            ]
        );
        assert_eq!(merged.segments[2].start_ms, third_ms);
    }

    #[cfg(hex_capture)]
    #[test]
    fn word_transcription_is_a_foreground_request_on_the_shared_engine() {
        use crate::transcription::engine::Command as EngineCommand;
        let (engine, commands) = TranscriptionEngine::for_test();
        let engine = Arc::new(engine);
        let weak = Arc::downgrade(&engine);
        assert!(
            transcribe_with_words(&weak, &Default::default(), Vec::new())
                .unwrap()
                .words
                .is_empty()
        );
        assert!(
            commands.try_recv().is_err(),
            "silence never reaches the model"
        );

        // A busy dictation holds the chunk back until it is idle.
        let busy = DictationInference::begin();
        let request = {
            let weak = weak.clone();
            thread::spawn(move || {
                transcribe_with_words(
                    &weak,
                    &Default::default(),
                    vec![0.1; WORD_CHUNK_SAMPLES + 1_600],
                )
            })
        };
        assert!(
            commands
                .recv_timeout(std::time::Duration::from_millis(200))
                .is_err()
        );
        drop(busy);
        let command = commands
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        // A foreground request: after the dictation already sent, counted as a
        // request so meeting chunks yield to it, and never inside a stream.
        assert!(matches!(
            command,
            EngineCommand::Foreground { ref clip, .. }
                if !clip.is_empty() && clip.len() <= WORD_CHUNK_SAMPLES
        ));
        // The next chunk waits for this one, so a dictation sent meanwhile
        // runs first.
        assert!(
            commands
                .recv_timeout(std::time::Duration::from_millis(100))
                .is_err()
        );
        drop(command);
        assert!(request.join().unwrap().is_err());
        // Only a weak reference is held: once the engine is gone, a capture
        // fails instead of keeping it alive.
        drop(engine);
        assert!(transcribe_with_words(&weak, &Default::default(), vec![0.1; 16]).is_err());
    }
}
