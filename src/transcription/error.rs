//! Why a transcription request failed, in words a person can act on.
//!
//! Nothing here ever carries the API key, the audio, or the transcript.

use std::fmt;

use crate::transcription::provider::Provider;

/// A failed request to one of the transcription services.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TranscribeError {
    pub provider: Provider,
    pub failure: Failure,
}

/// What went wrong.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Failure {
    /// No API key is saved and none is in the environment.
    MissingKey,
    /// Azure only: no endpoint is saved or in the environment.
    MissingEndpoint,
    /// Azure only: the endpoint is not one Hex can send to.
    BadEndpoint(String),
    /// The service does not know the key.
    InvalidKey,
    /// The key is real but may not do this: a restricted ElevenLabs key
    /// (the text names the permission), or an Azure resource that refuses it.
    MissingPermission(String),
    /// The account has no transcription quota left.
    QuotaExceeded,
    /// Too many requests at once (HTTP 429).
    RateLimited,
    /// The service could not be reached: no network, DNS, TLS, or a timeout.
    Unreachable(String),
    /// Azure only: nothing at the endpoint takes the request (HTTP 404).
    NotFound(String),
    /// The service refused the request itself (another 4xx).
    Rejected { status: u16, detail: String },
    /// The service failed (5xx).
    Server { status: u16 },
    /// The answer was not the transcript the API documents.
    Malformed(String),
    /// The job's waiter gave up before the request was sent.
    Cancelled,
}

impl TranscribeError {
    /// Whether sending the same request again may succeed. A refused key,
    /// spent quota, or a bad request never does.
    pub(crate) fn retryable(&self) -> bool {
        matches!(
            self.failure,
            Failure::Unreachable(_) | Failure::Server { .. } | Failure::RateLimited
        )
    }

    /// Whether the audio is worth keeping to transcribe later: every failure
    /// except one the same clip would hit again.
    pub fn worth_retrying_later(&self) -> bool {
        !matches!(self.failure, Failure::Rejected { .. } | Failure::Cancelled)
    }
}

impl fmt::Display for TranscribeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let service = self.provider.name();
        match &self.failure {
            Failure::MissingKey => write!(
                formatter,
                "no {service} API key is set (Settings › General, or `hex key set{}`)",
                self.provider.key_flag()
            ),
            Failure::MissingEndpoint => formatter.write_str(
                "no Azure endpoint is set (Settings › General, or `hex settings set mai.endpoint <url>`)",
            ),
            Failure::BadEndpoint(why) => {
                write!(formatter, "the Azure endpoint can't be used: {why}")
            }
            Failure::InvalidKey => match self.provider {
                Provider::ElevenLabs => {
                    formatter.write_str("ElevenLabs refused the API key; check it in Settings")
                }
                Provider::Azure => formatter.write_str(
                    "Azure refused the API key; check the key and the endpoint in Settings",
                ),
            },
            Failure::MissingPermission(detail) => match self.provider {
                Provider::ElevenLabs if detail.is_empty() => formatter.write_str(
                    "the ElevenLabs API key lacks the Speech to Text permission; create a key that has it",
                ),
                Provider::ElevenLabs => write!(
                    formatter,
                    "the ElevenLabs API key lacks a permission ({detail}); create a key with Speech to Text access"
                ),
                Provider::Azure if detail.is_empty() => {
                    formatter.write_str("the Azure resource refused this key access")
                }
                Provider::Azure => {
                    write!(formatter, "the Azure resource refused access: {detail}")
                }
            },
            Failure::QuotaExceeded => {
                write!(formatter, "the {service} account has no transcription quota left")
            }
            Failure::RateLimited => write!(
                formatter,
                "{service} is rate-limiting this account; try again shortly"
            ),
            Failure::Unreachable(reason) => {
                write!(formatter, "couldn't reach {service}: {reason}")
            }
            Failure::NotFound(detail) => {
                write!(
                    formatter,
                    "{service} found nothing to transcribe with at this endpoint (HTTP 404); \
                     check the endpoint and its region"
                )?;
                if detail.is_empty() {
                    Ok(())
                } else {
                    write!(formatter, " ({detail})")
                }
            }
            Failure::Rejected { status, detail } if detail.is_empty() => {
                write!(formatter, "{service} refused the request (HTTP {status})")
            }
            Failure::Rejected { status, detail } => write!(
                formatter,
                "{service} refused the request (HTTP {status}): {detail}"
            ),
            Failure::Server { status } => write!(formatter, "{service} failed (HTTP {status})"),
            Failure::Malformed(reason) => {
                write!(formatter, "{service} sent an answer Hex can't read: {reason}")
            }
            Failure::Cancelled => formatter.write_str("transcription was abandoned"),
        }
    }
}

impl std::error::Error for TranscribeError {}

/// A server's message, short enough for a notice and a log line.
pub(crate) fn clip_message(message: &str) -> String {
    const MAX_CHARS: usize = 200;
    if message.chars().count() <= MAX_CHARS {
        return message.to_string();
    }
    let mut clipped: String = message.chars().take(MAX_CHARS).collect();
    clipped.push('…');
    clipped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_failures() -> Vec<Failure> {
        vec![
            Failure::MissingKey,
            Failure::MissingEndpoint,
            Failure::BadEndpoint("why".into()),
            Failure::InvalidKey,
            Failure::MissingPermission(String::new()),
            Failure::MissingPermission("detail".into()),
            Failure::QuotaExceeded,
            Failure::RateLimited,
            Failure::Unreachable("no network".into()),
            Failure::NotFound(String::new()),
            Failure::Rejected {
                status: 400,
                detail: "bad".into(),
            },
            Failure::Server { status: 500 },
            Failure::Malformed("line 1".into()),
        ]
    }

    #[test]
    fn an_azure_failure_never_names_elevenlabs() {
        for failure in all_failures() {
            let message = Provider::Azure.error(failure.clone()).to_string();
            assert!(!message.contains("ElevenLabs"), "{failure:?}: {message}");
        }
    }

    #[test]
    fn only_a_rejected_or_abandoned_request_drops_its_audio() {
        for failure in all_failures() {
            let rejected = matches!(failure, Failure::Rejected { .. });
            assert_eq!(
                Provider::Azure
                    .error(failure.clone())
                    .worth_retrying_later(),
                !rejected,
                "{failure:?}"
            );
        }
        assert!(
            !Provider::ElevenLabs
                .error(Failure::Cancelled)
                .worth_retrying_later()
        );
    }

    #[test]
    fn only_a_passing_failure_is_retried_at_once() {
        for failure in all_failures() {
            let passing = matches!(
                failure,
                Failure::Unreachable(_) | Failure::Server { .. } | Failure::RateLimited
            );
            assert_eq!(
                Provider::ElevenLabs.error(failure.clone()).retryable(),
                passing,
                "{failure:?}"
            );
        }
    }
}
