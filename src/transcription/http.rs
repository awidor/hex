//! What the two services' HTTPS requests share: one connection pool per
//! host, warmed as a capture starts; an upload with its one retry; and the
//! audio encodings they send.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::transcription::cancel::CancelToken;
use crate::transcription::error::{Failure, TranscribeError};
use crate::transcription::provider::Provider;

/// How long connecting may take. A dictation waits on this, so it is shorter
/// than a download's.
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
/// A whole request's allowance before the clip's own share: an upload at a
/// slow uplink's pace plus the model's run.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// An answer is JSON text with word times; 16 MiB is hours of speech.
const MAX_RESPONSE_BYTES: u64 = 16 * 1024 * 1024;
/// How long a failed request waits before its one retry.
const RETRY_PAUSE: Duration = Duration::from_millis(400);
/// How long a warmed connection is trusted before it is warmed again.
const WARM_FOR: Duration = Duration::from_secs(20);
/// How long an unused connection stays in the pool: longer than most
/// dictations are held, so the one opened at the press is there at release.
const IDLE_CONNECTION: Duration = Duration::from_secs(60);
/// The most hosts a pool is kept for: both services, and a changed endpoint.
const MAX_AGENTS: usize = 4;

/// The agents requests go through, one per host, so a connection opened
/// ahead of a clip is the connection the clip is uploaded on.
static AGENTS: Mutex<Vec<(String, ureq::Agent)>> = Mutex::new(Vec::new());

pub(crate) fn agent_for(base: &str) -> ureq::Agent {
    let mut agents = AGENTS.lock().unwrap_or_else(|error| error.into_inner());
    if let Some((_, agent)) = agents.iter().find(|(held, _)| held == base) {
        return agent.clone();
    }
    let agent = crate::net::agent(base, |config| {
        config
            .http_status_as_error(false)
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .max_idle_age(IDLE_CONNECTION)
    });
    if agents.len() >= MAX_AGENTS {
        agents.remove(0);
    }
    agents.push((base.to_string(), agent.clone()));
    agent
}

/// When each service's connection was last warmed, so a held shortcut warms
/// it once.
static WARMED: Mutex<[Option<Instant>; 2]> = Mutex::new([None; 2]);

fn slot(provider: Provider) -> usize {
    match provider {
        Provider::ElevenLabs => 0,
        Provider::Azure => 1,
    }
}

/// Whether `provider`'s connection was warmed moments ago: the cheap answer
/// a recording asks for on every pass of its loop.
pub(crate) fn warmed_recently(provider: Provider) -> bool {
    WARMED.lock().unwrap_or_else(|error| error.into_inner())[slot(provider)]
        .is_some_and(|at| at.elapsed() < WARM_FOR)
}

/// Opens the HTTPS connection to `base` in the background, so the upload at
/// release does not wait for DNS and the TLS handshake. It sends no audio
/// and no key.
pub(crate) fn warm(provider: Provider, base: String) {
    {
        let mut warmed = WARMED.lock().unwrap_or_else(|error| error.into_inner());
        let warmed = &mut warmed[slot(provider)];
        if warmed.is_some_and(|at| at.elapsed() < WARM_FOR) {
            return;
        }
        *warmed = Some(Instant::now());
    }
    let agent = agent_for(&base);
    let spawned = std::thread::Builder::new()
        .name("transcription-warm".into())
        .spawn(move || {
            let started = Instant::now();
            let request = ureq::http::Request::builder()
                .method("HEAD")
                .uri(format!("{base}/"))
                .body(());
            let Ok(request) = request else { return };
            let request = agent
                .configure_request(request)
                .timeout_global(Some(CONNECT_TIMEOUT))
                .build();
            match agent.run(request) {
                Ok(_) => tracing::debug!(
                    service = provider.name(),
                    warm_ms = started.elapsed().as_millis() as u64,
                    "transcription connection warmed"
                ),
                Err(error) => tracing::debug!(
                    service = provider.name(),
                    reason = crate::net::reason(&error),
                    "transcription connection could not be warmed"
                ),
            }
        });
    if let Err(error) = spawned {
        tracing::debug!(%error, "could not start the warm-up thread");
    }
}

/// One clip's upload.
pub(crate) struct Upload<'a> {
    pub(crate) provider: Provider,
    pub(crate) url: &'a str,
    /// The header that carries the key, and the key.
    pub(crate) key: (&'static str, &'a str),
    pub(crate) content_type: &'a str,
    pub(crate) body: &'a [u8],
    /// The clip's length, which the request's deadline grows with.
    pub(crate) audio_ms: usize,
    /// How many vocabulary terms the body carries, for the log.
    pub(crate) terms: usize,
}

/// Posts `upload` and returns the body of a `2xx` answer, retrying once when
/// the failure may be passing. `from_response` names any other answer.
/// `cancel` is checked before each attempt; a request already sent runs to
/// its timeout.
pub(crate) fn upload(
    agent: &ureq::Agent,
    upload: &Upload<'_>,
    cancel: Option<&CancelToken>,
    from_response: fn(u16, &str) -> TranscribeError,
) -> Result<String, TranscribeError> {
    let service = upload.provider.name();
    let timeout = REQUEST_TIMEOUT + Duration::from_millis(upload.audio_ms as u64);
    let started = Instant::now();
    let mut attempt = 1;
    loop {
        if cancel.is_some_and(CancelToken::is_cancelled) {
            return Err(upload.provider.error(Failure::Cancelled));
        }
        match send(agent, upload, timeout, from_response) {
            Ok(body) => {
                tracing::info!(
                    service,
                    audio_ms = upload.audio_ms,
                    upload_bytes = upload.body.len(),
                    round_trip_ms = started.elapsed().as_millis() as u64,
                    attempt,
                    keyterms = upload.terms,
                    "transcribed a clip"
                );
                return Ok(body);
            }
            Err(Attempt { error, timed_out }) => {
                // A timeout already spent the clip's whole allowance.
                if attempt == 1 && error.retryable() && !timed_out {
                    tracing::warn!(%error, "transcription request failed; retrying once");
                    attempt += 1;
                    std::thread::sleep(RETRY_PAUSE);
                    continue;
                }
                tracing::warn!(
                    %error,
                    audio_ms = upload.audio_ms,
                    round_trip_ms = started.elapsed().as_millis() as u64,
                    attempt,
                    "transcription request failed"
                );
                return Err(error);
            }
        }
    }
}

struct Attempt {
    error: TranscribeError,
    timed_out: bool,
}

fn send(
    agent: &ureq::Agent,
    upload: &Upload<'_>,
    timeout: Duration,
    from_response: fn(u16, &str) -> TranscribeError,
) -> Result<String, Attempt> {
    let provider = upload.provider;
    let fail = |error| Attempt {
        error,
        timed_out: false,
    };
    let unreachable = |error: ureq::Error| Attempt {
        timed_out: matches!(error, ureq::Error::Timeout(_)),
        error: provider.error(Failure::Unreachable(crate::net::reason(&error))),
    };
    let (header, key) = upload.key;
    let request = ureq::http::Request::builder()
        .method("POST")
        .uri(upload.url)
        .header(header, key)
        .header("content-type", upload.content_type)
        .header("accept", "application/json")
        .body(upload.body)
        .map_err(|_| fail(provider.error(Failure::InvalidKey)))?;
    let request = agent
        .configure_request(request)
        .timeout_global(Some(timeout))
        .build();
    let mut response = agent.run(request).map_err(unreachable)?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .with_config()
        .limit(MAX_RESPONSE_BYTES)
        .read_to_string()
        .map_err(unreachable)?;
    if !(200..300).contains(&status) {
        return Err(fail(from_response(status, &text)));
    }
    Ok(text)
}

/// A multipart boundary no clip contains by chance: 32 random hex digits.
pub(crate) fn boundary() -> String {
    let mut random = [0u8; 16];
    if getrandom::fill(&mut random).is_err() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        random = nanos.to_le_bytes();
    }
    let digits: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("hex-boundary-{digits}")
}

/// 16-bit little-endian PCM of `samples`, clamped.
pub(crate) fn pcm_s16le(samples: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}
