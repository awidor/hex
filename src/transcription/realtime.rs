//! A realtime transcription session over one WebSocket, the engine's live
//! stream for both services' live models ([`super::scribe::live`],
//! [`super::mai::live`]): audio goes up as it is recorded, partial text comes
//! back for live text, and a commit at release returns the final text.
//!
//! One thread owns the WebSocket. The engine thread only queues audio and
//! reads the latest text, so connecting, a slow network, or a dead one never
//! holds a capture: a failed session reports itself on the next feed or at
//! the finish, and the engine transcribes the whole clip instead.
//!
//! The session commits by itself at a pause once a segment is long
//! ([`CommitPolicy`]), so a long dictation's text keeps arriving and no
//! segment grows to where ElevenLabs commits on its own (about 35 s, mid-word,
//! after which the words that followed were lost against the real service).
//! A session the service committed without being asked, where the protocol
//! says that loses words, or one that gets no text for words it had shown,
//! reports itself unusable so the whole clip decides.
//!
//! Sessions connect directly; the computer's HTTP proxy (`net::proxy`) is not
//! used for WebSockets.

use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs as _};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tungstenite::client::IntoClientRequest as _;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use crate::transcription::cancel::CancelToken;
use crate::transcription::cjk_spacing::cjk_join_space;
use crate::transcription::engine::{Partial, StreamFeed};
use crate::transcription::provider::Provider;

/// How long resolving, connecting, and both handshakes may take together.
pub(super) const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
/// How long one read waits before queued audio is sent: the most a chunk
/// lingers on this computer.
const READ_POLL: Duration = Duration::from_millis(15);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// The most audio in one message (half a second), under both APIs' limits.
pub(super) const MAX_CHUNK_SAMPLES: usize = 8_000;
/// How long a finish waits for the committed text. The engine cancels the
/// stream sooner (its own finish deadline); this bounds every other caller.
const COMMIT_TIMEOUT: Duration = Duration::from_secs(10);
/// How often a waiting finish looks at its cancel token.
const CANCEL_POLL: Duration = Duration::from_millis(20);

/// Uncommitted audio after which the session commits at the next pause.
const COMMIT_AFTER_SAMPLES: usize = 15 * 16_000;
/// The pause that commit waits for.
pub(super) const COMMIT_PAUSE_SAMPLES: usize = 4_800;
/// Uncommitted audio after which a shorter pause is enough.
const COMMIT_SOON_SAMPLES: usize = 22 * 16_000;
const COMMIT_SOON_PAUSE_SAMPLES: usize = 1_920;
/// Uncommitted audio after which the session commits without a pause, well
/// before ElevenLabs' own commit at about 35 s.
const COMMIT_NOW_SAMPLES: usize = 28 * 16_000;

/// Why a finish did not use a session's text: the session only ever showed
/// provisional words, and the whole clip decides the transcript.
pub const PROVISIONAL: &str = "live text is provisional; the whole clip decides";

pub(super) type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

/// What one service's realtime API says. The session thread owns it.
pub(super) trait Protocol: Send + 'static {
    /// Whose service this is, as failures and logs name it.
    const PROVIDER: Provider;
    /// The session thread's name.
    const THREAD: &'static str;
    /// The least uncommitted audio the service takes a commit of. A finish
    /// with less sends no commit: the commits already answered are the text.
    const MIN_COMMIT_SAMPLES: usize;

    /// The session's address.
    fn url(&self) -> Result<url::Url, String>;
    /// The header that carries the key, and the key.
    fn key(&self) -> (&'static str, &str);
    /// Why the service refused the WebSocket upgrade with HTTP `status`.
    fn refused(&self, status: u16) -> String;
    /// The service's own handshake, once connected and before any audio.
    fn start(&self, _socket: &mut Socket) -> Result<(), String> {
        Ok(())
    }
    /// One message of audio.
    fn audio(&self, samples: &[f32]) -> String;
    /// The commit of the audio sent since the last one.
    fn commit(&self) -> String;
    /// Applies one server message. A message that ends the session is an
    /// error.
    fn receive(&self, message: &serde_json::Value, state: &mut State) -> Result<(), String>;
}

enum Outgoing {
    Audio(Vec<f32>),
    Commit,
}

/// What a session has heard back, as the protocol reports it.
#[derive(Default)]
pub(super) struct State {
    /// Every committed segment so far.
    committed: String,
    /// Text the service finalized inside the uncommitted segment, as sent.
    finalized: String,
    /// The uncommitted segment's provisional text after `finalized`.
    tentative: String,
    /// Commits this session sent, and how many of them were answered.
    commits_sent: u64,
    commits_answered: u64,
    /// The finish's commit was sent.
    final_sent: bool,
    /// The service committed without being asked, where that loses words.
    auto_committed: bool,
    /// The finish's commit came back empty although words had been shown.
    dropped_tail: bool,
    failed: Option<String>,
}

impl State {
    /// Every commit sent has its answer, the finish's included.
    fn finished(&self) -> bool {
        self.final_sent && self.commits_answered >= self.commits_sent
    }

    /// The uncommitted segment's provisional text, replacing the last.
    pub(super) fn show(&mut self, text: &str) {
        text.clone_into(&mut self.tentative);
    }

    /// Text the service finalized inside the uncommitted segment, kept
    /// exactly as sent; the provisional text it settles goes.
    pub(super) fn finalize(&mut self, text: &str) {
        self.finalized.push_str(text);
        self.tentative.clear();
    }

    /// One answer to a commit: `text` is the committed segment, `None` when
    /// the service answered that there was nothing to commit. An answer no
    /// commit asked for means the service committed on its own, which loses
    /// words.
    pub(super) fn answer(&mut self, text: Option<&str>) {
        self.settle(text, true);
    }

    /// A segment the service completed, asked for or not; one it completed
    /// on its own loses nothing.
    pub(super) fn completed(&mut self, text: &str) {
        self.settle(Some(text), false);
    }

    fn settle(&mut self, text: Option<&str>, unasked_loses_words: bool) {
        let asked = self.commits_answered < self.commits_sent;
        if asked {
            self.commits_answered += 1;
        } else if text.is_some() && unasked_loses_words {
            self.auto_committed = true;
        }
        let finalized = std::mem::take(&mut self.finalized);
        // The answer is the segment's final text; what was finalized before
        // it stands in when the answer has none.
        let segment = match text {
            Some(text) if !text.trim().is_empty() => text,
            _ => &finalized,
        };
        if asked && self.finished() && segment.trim().is_empty() && !self.tentative.is_empty() {
            self.dropped_tail = true;
        }
        if !segment.trim().is_empty() {
            append(&mut self.committed, segment);
        }
        self.tentative.clear();
    }
}

/// Appends `piece` to `text`, with a space between them unless either side
/// has one or both are written without spaces (Chinese, Japanese).
fn append(text: &mut String, piece: &str) {
    let piece = if text.is_empty() {
        piece.trim_start()
    } else {
        piece
    };
    text.push_str(gap(text, piece));
    text.push_str(piece);
}

fn gap(before: &str, after: &str) -> &'static str {
    match (before.chars().next_back(), after.chars().next()) {
        (Some(last), Some(first))
            if !last.is_whitespace()
                && !first.is_whitespace()
                && cjk_join_space(last, first, true) != Some(false) =>
        {
            " "
        }
        _ => "",
    }
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn fail(&self, reason: impl Into<String>) {
        let mut state = self.lock();
        if state.failed.is_none() {
            state.failed = Some(reason.into());
        }
        drop(state);
        self.changed.notify_all();
    }
}

/// One open realtime session.
pub struct Session {
    outgoing: Sender<Outgoing>,
    shared: Arc<Shared>,
    cancel: CancelToken,
    /// Whether the session's text is only shown, never the transcript.
    provisional: bool,
    provider: Provider,
}

impl Session {
    /// Starts connecting in the background and returns at once. Audio fed
    /// meanwhile is sent once the session is up.
    pub(super) fn open<P: Protocol>(
        protocol: P,
        provisional: bool,
        cancel: &CancelToken,
    ) -> Result<Self, String> {
        let (outgoing, incoming) = mpsc::channel();
        let shared = Arc::new(Shared::default());
        let thread_shared = shared.clone();
        let thread_cancel = cancel.clone();
        std::thread::Builder::new()
            .name(P::THREAD.into())
            .spawn(move || run(&protocol, &incoming, &thread_shared, &thread_cancel))
            .map_err(|error| format!("could not start the live session: {error}"))?;
        Ok(Self {
            outgoing,
            shared,
            cancel: cancel.clone(),
            provisional,
            provider: P::PROVIDER,
        })
    }

    /// Why the session's thread is gone: the failure it recorded, which
    /// names the cause, or that it simply ended.
    fn ended(&self) -> String {
        self.shared
            .lock()
            .failed
            .clone()
            .unwrap_or_else(|| "the live session ended".into())
    }
}

impl StreamFeed for Session {
    fn feed(&mut self, samples: &[f32]) -> Result<(), String> {
        if let Some(reason) = &self.shared.lock().failed {
            return Err(reason.clone());
        }
        self.outgoing
            .send(Outgoing::Audio(samples.to_vec()))
            .map_err(|_| self.ended())
    }

    fn finalize(&mut self) -> Result<String, String> {
        if self.provisional {
            return Err(PROVISIONAL.into());
        }
        if let Some(reason) = &self.shared.lock().failed {
            return Err(reason.clone());
        }
        self.outgoing
            .send(Outgoing::Commit)
            .map_err(|_| self.ended())?;
        let deadline = Instant::now() + COMMIT_TIMEOUT;
        let mut state = self.shared.lock();
        loop {
            // An answer that arrived stands, even when the connection closed
            // right after it.
            if state.finished() {
                if state.auto_committed {
                    return Err(format!(
                        "{} committed the live session on its own",
                        self.provider.name()
                    ));
                }
                if state.dropped_tail {
                    return Err("the live session returned no text for its last words".into());
                }
                return Ok(state.committed.trim().to_string());
            }
            if let Some(reason) = &state.failed {
                return Err(reason.clone());
            }
            if self.cancel.is_cancelled() {
                return Err("the live session was cancelled".into());
            }
            if Instant::now() >= deadline {
                return Err("the live session did not answer the commit".into());
            }
            state = self
                .shared
                .changed
                .wait_timeout(state, CANCEL_POLL)
                .unwrap_or_else(|error| error.into_inner())
                .0;
        }
    }

    fn partial(&self) -> Partial {
        let state = self.shared.lock();
        let mut stable = state.committed.clone();
        if !state.finalized.is_empty() {
            append(&mut stable, &state.finalized);
            return Partial {
                stable,
                tentative: state.tentative.clone(),
            };
        }
        let tentative = if stable.is_empty() {
            state.tentative.trim_start()
        } else {
            &state.tentative
        };
        Partial {
            tentative: format!("{}{tentative}", gap(&stable, tentative)),
            stable,
        }
    }
}

fn run<P: Protocol>(
    protocol: &P,
    incoming: &Receiver<Outgoing>,
    shared: &Shared,
    cancel: &CancelToken,
) {
    let service = P::PROVIDER.name();
    let started = Instant::now();
    let mut socket = match connect(protocol).and_then(|mut socket| {
        protocol.start(&mut socket)?;
        Ok(socket)
    }) {
        Ok(socket) => socket,
        Err(reason) => {
            tracing::warn!(service, %reason, "live session could not connect");
            shared.fail(reason);
            return;
        }
    };
    tracing::debug!(
        service,
        connect_ms = started.elapsed().as_millis() as u64,
        "live session connected"
    );
    let mut sent_samples = 0usize;
    let outcome = pump(
        protocol,
        &mut socket,
        incoming,
        shared,
        cancel,
        &mut sent_samples,
    );
    let _ = socket.close(None);
    let _ = socket.flush();
    match outcome {
        Ok(()) => tracing::info!(
            service,
            audio_ms = sent_samples / 16,
            session_ms = started.elapsed().as_millis() as u64,
            "live session ended"
        ),
        Err(reason) => {
            tracing::warn!(service, %reason, audio_ms = sent_samples / 16, "live session failed");
            shared.fail(reason);
        }
    }
}

/// When the session commits by itself: at a pause once the segment is long,
/// at a shorter pause once it is longer, and without one before ElevenLabs
/// would commit on its own.
#[derive(Default)]
pub(super) struct CommitPolicy {
    speech: crate::transcription::pause_segmenter::SpeechFrames,
    /// Samples not yet a whole 20 ms frame.
    frame: Vec<f32>,
    /// Audio sent since the last commit.
    uncommitted: usize,
    /// Quiet audio at the end of what was sent.
    quiet: usize,
}

impl CommitPolicy {
    /// Takes `samples` in, returning the length of the prefix after which
    /// to commit, when a commit is due inside them.
    pub(super) fn commit_within(&mut self, samples: &[f32]) -> Option<usize> {
        use crate::transcription::pause_segmenter::FRAME_SAMPLES;
        let mut taken = 0;
        while taken < samples.len() {
            let take = (FRAME_SAMPLES - self.frame.len()).min(samples.len() - taken);
            self.frame.extend_from_slice(&samples[taken..taken + take]);
            taken += take;
            self.uncommitted += take;
            if self.frame.len() < FRAME_SAMPLES {
                break;
            }
            if self.speech.classify(&self.frame).quiet {
                self.quiet += FRAME_SAMPLES;
            } else {
                self.quiet = 0;
            }
            self.frame.clear();
            let due = self.uncommitted >= COMMIT_NOW_SAMPLES
                || (self.uncommitted >= COMMIT_SOON_SAMPLES
                    && self.quiet >= COMMIT_SOON_PAUSE_SAMPLES)
                || (self.uncommitted >= COMMIT_AFTER_SAMPLES && self.quiet >= COMMIT_PAUSE_SAMPLES);
            if due {
                self.committed();
                return Some(taken);
            }
        }
        None
    }

    fn committed(&mut self) {
        self.uncommitted = 0;
        self.quiet = 0;
    }
}

/// Sends queued audio and reads the server's text until the session's owner
/// drops it, cancels it, or it fails.
fn pump<P: Protocol>(
    protocol: &P,
    socket: &mut Socket,
    incoming: &Receiver<Outgoing>,
    shared: &Shared,
    cancel: &CancelToken,
    sent_samples: &mut usize,
) -> Result<(), String> {
    let mut policy = CommitPolicy::default();
    loop {
        loop {
            match incoming.try_recv() {
                Ok(Outgoing::Audio(samples)) => {
                    let mut rest = samples.as_slice();
                    while !rest.is_empty() {
                        let cut = policy.commit_within(rest);
                        let (now, later) = rest.split_at(cut.unwrap_or(rest.len()));
                        for chunk in now.chunks(MAX_CHUNK_SAMPLES) {
                            send(socket, &protocol.audio(chunk))?;
                            *sent_samples += chunk.len();
                        }
                        if cut.is_some() {
                            commit(protocol, socket, shared, false)?;
                        }
                        rest = later;
                    }
                }
                Ok(Outgoing::Commit) => {
                    if policy.uncommitted >= P::MIN_COMMIT_SAMPLES {
                        commit(protocol, socket, shared, true)?;
                    } else {
                        shared.lock().final_sent = true;
                        shared.changed.notify_all();
                    }
                    policy.committed();
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        if cancel.is_cancelled() {
            return Ok(());
        }
        if let Some(message) = read(socket, P::PROVIDER)? {
            protocol.receive(&message, &mut shared.lock())?;
            shared.changed.notify_all();
        }
    }
}

/// Sends a commit and counts it, so its answer is told from an automatic
/// commit; `last` marks the finish's.
fn commit<P: Protocol>(
    protocol: &P,
    socket: &mut Socket,
    shared: &Shared,
    last: bool,
) -> Result<(), String> {
    // Counted before it is sent: its answer cannot arrive first.
    {
        let mut state = shared.lock();
        state.commits_sent += 1;
        state.final_sent |= last;
    }
    send(socket, &protocol.commit())
}

pub(super) fn send(socket: &mut Socket, message: &str) -> Result<(), String> {
    socket
        .send(Message::text(message))
        .map_err(|error| format!("the live session's connection failed ({error})"))
}

/// One poll of the socket: the next JSON message, `None` when nothing (or
/// nothing readable) came within the read poll. A closed connection is an
/// error.
fn read(socket: &mut Socket, provider: Provider) -> Result<Option<serde_json::Value>, String> {
    let closed = || format!("{} closed the live session", provider.name());
    match socket.read() {
        Ok(Message::Text(text)) => Ok(serde_json::from_str(text.as_str()).ok()),
        Ok(Message::Close(_)) => Err(closed()),
        Ok(_) => Ok(None),
        Err(tungstenite::Error::Io(error))
            if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
        {
            Ok(None)
        }
        Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
            Err(closed())
        }
        Err(error) => Err(format!("the live session's connection failed ({error})")),
    }
}

/// The next JSON message before `deadline`, for a protocol's handshake.
pub(super) fn next_message(
    socket: &mut Socket,
    provider: Provider,
    deadline: Instant,
) -> Result<serde_json::Value, String> {
    loop {
        if let Some(message) = read(socket, provider)? {
            return Ok(message);
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "{} did not start the live session in time",
                provider.name()
            ));
        }
    }
}

/// Connects and upgrades, all within [`CONNECT_TIMEOUT`], and leaves the
/// socket polling for reads.
fn connect<P: Protocol>(protocol: &P) -> Result<Socket, String> {
    let service = P::PROVIDER.name();
    let url = protocol.url()?;
    let host = url
        .host_str()
        .ok_or_else(|| format!("the {service} address has no host"))?;
    let port = url
        .port_or_known_default()
        .ok_or_else(|| format!("the {service} address has no port"))?;
    let unreachable = |reason: String| format!("couldn't reach {service}: {reason}");
    let deadline = Instant::now() + CONNECT_TIMEOUT;
    let addresses = (host, port)
        .to_socket_addrs()
        .map_err(|_| unreachable("the name couldn't be looked up (DNS)".into()))?;
    let mut stream = None;
    let mut last = "no address".to_string();
    for address in addresses {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            last = "the connection timed out".into();
            break;
        }
        match TcpStream::connect_timeout(&address, left) {
            Ok(connected) => {
                stream = Some(connected);
                break;
            }
            Err(error) => last = format!("the connection failed ({error})"),
        }
    }
    let stream = stream.ok_or_else(|| unreachable(last))?;
    let left = deadline
        .saturating_duration_since(Instant::now())
        .max(Duration::from_millis(250));
    let timeouts = |read: Duration| -> std::io::Result<()> {
        stream.set_read_timeout(Some(read))?;
        stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
        stream.set_nodelay(true)
    };
    timeouts(left).map_err(|error| unreachable(error.to_string()))?;
    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|_| format!("the {service} address is not a WebSocket URL"))?;
    let (header, key) = protocol.key();
    let key = tungstenite::http::HeaderValue::from_str(key)
        .map_err(|_| "the API key is not valid in a header".to_string())?;
    request.headers_mut().insert(header, key);
    let poll = stream
        .try_clone()
        .map_err(|error| unreachable(error.to_string()))?;
    let (socket, _response) =
        tungstenite::client_tls(request, stream).map_err(|error| match error {
            tungstenite::HandshakeError::Failure(tungstenite::Error::Http(response)) => {
                protocol.refused(response.status().as_u16())
            }
            tungstenite::HandshakeError::Failure(error) => unreachable(error.to_string()),
            tungstenite::HandshakeError::Interrupted(_) => {
                unreachable("the connection timed out".into())
            }
        })?;
    // The clone shares the socket, so this sets the session's read poll.
    poll.set_read_timeout(Some(READ_POLL))
        .map_err(|error| unreachable(error.to_string()))?;
    Ok(socket)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tone, as speech.
    fn speech(samples: usize) -> Vec<f32> {
        (0..samples)
            .map(|index| (index as f32 * 0.05).sin() * 0.3)
            .collect()
    }

    #[test]
    fn continuous_speech_is_committed_before_elevenlabs_would() {
        let mut policy = CommitPolicy::default();
        // Speech without a pause: one 20 ms frame in ten dips, as syllables
        // do, which keeps the noise floor low and is far too short to
        // commit at.
        let mut clip = vec![0.0; 8_000];
        for frame in 0..(40 * 50) {
            if frame % 10 == 9 {
                clip.extend(vec![0.0; 320]);
            } else {
                clip.extend(speech(320));
            }
        }
        let cut = policy.commit_within(&clip).expect("a commit is due");
        assert_eq!(cut, COMMIT_NOW_SAMPLES);
        assert!(cut < 35 * 16_000, "before the automatic commit");
        // The count starts again after it.
        assert_eq!(policy.commit_within(&clip[cut..]), None);
    }

    #[test]
    fn segments_join_with_a_space_except_where_text_has_none() {
        let mut text = String::new();
        append(&mut text, " First part.");
        append(&mut text, "Second part.");
        assert_eq!(text, "First part. Second part.");
        append(&mut text, " Third.");
        assert_eq!(text, "First part. Second part. Third.");

        let mut chinese = String::new();
        append(&mut chinese, "你好。");
        append(&mut chinese, "再见");
        assert_eq!(chinese, "你好。再见");
    }

    /// Finalized text is kept exactly as the service sent it until its
    /// segment completes; the completion's text then stands, and finalized
    /// text stands in for a completion without any.
    #[test]
    fn finalized_text_is_kept_as_sent_and_completion_settles_it() {
        let mut state = State::default();
        state.finalize("Hello");
        state.finalize(" wor");
        assert_eq!(state.finalized, "Hello wor");
        state.show("ld");
        state.completed("Hello world.");
        assert_eq!(state.committed, "Hello world.");
        assert!(state.finalized.is_empty() && state.tentative.is_empty());
        state.finalize("Then this.");
        state.completed("");
        assert_eq!(state.committed, "Hello world. Then this.");
        assert!(!state.auto_committed, "a completion loses nothing");

        let mut scribe = State::default();
        scribe.answer(Some("unasked"));
        assert!(scribe.auto_committed);
    }
}
