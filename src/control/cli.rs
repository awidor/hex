//! The `hex` control client: parses a command, sends it to the running Hex,
//! and prints the answer for a person or, with `--json`, the versioned reply.
//!
//! Exit codes: 0 when the command ran (or there was nothing to change), 1
//! when Hex refused or failed it, 2 for usage errors (clap), 3 when Hex
//! isn't running, and 4 when `dictation stop --print` or `hex transcribe`
//! heard no speech. Nothing here launches Hex except `start` and `restart`.

use crate::meeting::subtitles::SubtitleFormat;
use std::io::Write;
pub(crate) mod annotate_read;
mod completions;
mod human;
mod key;
mod launch;
mod model;
mod progress;
mod transcribe;

use clap::{Args, Subcommand};

use super::{
    CONTROL_VERSION, CaptureAction, ControlCommand, ControlReply, ControlRequest, ControlResponse,
    Pane,
};
pub use key::KeyCommand;
pub use model::ModelCommand;

pub const EXIT_REFUSED: u8 = 1;
pub const EXIT_NOT_RUNNING: u8 = 3;
pub const EXIT_NO_SPEECH: u8 = 4;

#[derive(Args, Clone, Copy, Debug, Default)]
pub struct Output {
    /// Print the versioned JSON reply (see docs/cli.md).
    #[arg(long)]
    pub json: bool,
}

/// The control commands at the top of `hex`.
#[derive(Subcommand, Debug)]
pub enum ControlCli {
    /// Show what the running Hex is doing.
    ///
    /// Recording, meeting, transcription language, API key, features,
    /// permissions, window, version, pid, and memory footprint.
    Status {
        #[command(flatten)]
        output: Output,
    },
    /// Open Hex if it isn't running, and wait until it answers.
    Start {
        #[command(flatten)]
        output: Output,
    },
    /// Quit Hex.
    ///
    /// Refused while a meeting or dictation is in progress unless --force.
    Quit {
        /// Quit even while recording; the recording is lost.
        #[arg(long)]
        force: bool,
        #[command(flatten)]
        output: Output,
    },
    /// Quit and reopen Hex (or open it if it isn't running).
    Restart {
        /// Restart even while recording; the recording is lost.
        #[arg(long)]
        force: bool,
        #[command(flatten)]
        output: Output,
    },
    /// Start, stop, toggle, or cancel a dictation, as the shortcut would.
    ///
    /// `start` locks the recording: `stop` or the shortcut finishes it,
    /// `cancel` discards it. Repeating a command changes nothing.
    Dictation {
        #[arg(value_enum)]
        action: CaptureAction,
        /// With `start` (macOS) or `stop`: answer with the transcript
        /// instead of pasting it. A printing start waits for its recording to
        /// end. Exits 4, printing nothing, when no speech was heard.
        #[arg(long)]
        print: bool,
        /// With `start` or `toggle`: paste the transcript as heard,
        /// skipping the Output pane's steps, like Dictate without
        /// processing.
        #[arg(long)]
        raw: bool,
        #[command(flatten)]
        output: Output,
    },
    /// Paste the last dictation at the current focus (Option-Shift-V).
    PasteLast {
        #[command(flatten)]
        output: Output,
    },
    /// Run the focused field's text through its Output steps and replace it
    /// (Labs › Transform typed text, Linux).
    ///
    /// Sends Ctrl+A and Ctrl+C, so it is not meant for terminals.
    TypedText {
        #[command(flatten)]
        output: Output,
    },
    /// Transcribe an audio or video file and print the text.
    ///
    /// Reads WAV, M4A/MP4/MOV (AAC, ALAC), CAF, AIFF, MP3, FLAC, Ogg and
    /// WebM (Vorbis, Opus); the audio is sent to MAI-Transcribe on your Azure
    /// resource. Works with Hex stopped. Nothing is pasted, saved to History,
    /// or processed. With --srt or --vtt the file is sent whole with
    /// diarization and its subtitles are printed, each cue naming its
    /// speaker; --embed adds them as a soft subtitle track to a copy of the
    /// video (`<name>.subtitled.<ext>`, needs ffmpeg) and prints its path.
    Transcribe {
        /// The recording to transcribe.
        file: std::path::PathBuf,
        /// The model id, `mai_transcribe` (the only one).
        #[arg(long)]
        model: Option<String>,
        /// An ISO 639-1 code MAI-Transcribe takes, such as `en` or `de`, or
        /// `auto` (default: the saved language).
        #[arg(long)]
        language: Option<String>,
        /// Print SubRip subtitles instead of the text.
        #[arg(long, conflicts_with = "vtt")]
        srt: bool,
        /// Print WebVTT subtitles instead of the text.
        #[arg(long)]
        vtt: bool,
        /// Add the subtitles to a copy of the video beside it instead of
        /// printing them (MP4, MOV, M4V, MKV, or WebM; needs ffmpeg).
        #[arg(long)]
        embed: bool,
        #[command(flatten)]
        output: Output,
    },
    /// Import an audio or video file as a meeting in the running Hex.
    ///
    /// Reads the same files as `hex transcribe`; the audio is diarized by
    /// MAI-Transcribe on your Azure resource like a recording, and the file
    /// is referenced, never copied. Needs Meetings on.
    Import {
        /// The audio or video file to import.
        file: std::path::PathBuf,
        #[command(flatten)]
        output: Output,
    },
    /// Take a screenshot of the display under the pointer and print its
    /// path (Labs › Screenshots, macOS).
    Screenshot {
        /// Open the area and window picker instead, as its shortcut does.
        #[arg(long)]
        pick: bool,
        #[command(flatten)]
        output: Output,
    },
    /// Read and change any persisted setting, shortcuts included.
    Settings {
        #[command(subcommand)]
        command: SettingsCommand,
    },
    /// Show the transcription model (MAI-Transcribe-2.5 on your Azure
    /// resource), choose its language, and check that it can be reached.
    #[command(visible_alias = "models")]
    Model {
        #[command(subcommand)]
        command: ModelCommand,
    },
    /// Set, show, check, or remove the Azure API key transcriptions are sent
    /// with.
    Key {
        #[command(subcommand)]
        command: KeyCommand,
    },
    /// Open the Hex window at a pane, or close it.
    Window {
        #[command(subcommand)]
        command: WindowCommand,
    },
    /// Replay the first-run onboarding.
    Onboarding {
        #[command(subcommand)]
        command: OnboardingCommand,
    },
    /// Check for a Hex update now; Hex shows what it finds.
    CheckForUpdates {
        #[command(flatten)]
        output: Output,
    },
    /// Show Launch at Login, or turn it on or off.
    LaunchAtLogin {
        #[arg(value_enum)]
        state: Option<Toggle>,
        #[command(flatten)]
        output: Output,
    },
    /// List, add, and remove vocabulary terms.
    Vocabulary {
        #[command(subcommand)]
        command: VocabularyCommand,
    },
    /// Read retained dictation history without starting the app, or clear
    /// it in the running Hex (`hex history clear --yes`).
    #[command(args_conflicts_with_subcommands = true)]
    History(crate::control::transcript_cli::HistoryArgs),
    /// Read and search recorded meetings without starting the app; record
    /// and stop them in the running Hex.
    Meetings {
        #[command(subcommand)]
        command: crate::control::transcript_cli::MeetingsCommand,
    },
    /// Serve recorded meetings to agents over MCP (stdio). Read-only.
    Mcp {
        /// Read meetings from this folder instead of Application Support, such
        /// as a mirrored copy on another computer.
        #[arg(long)]
        meetings_dir: Option<std::path::PathBuf>,
    },
    /// Manage the ~/.config/hex personal transformations workspace.
    Commands {
        #[command(subcommand)]
        command: CommandsCommand,
    },
    /// List the Labs features, or turn one on or off.
    Labs {
        #[command(subcommand)]
        command: Option<crate::labs::LabsCommand>,
    },
    /// Replaced by `hex labs`.
    #[command(hide = true)]
    Experiments {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Annotate: record your screen with drawing and narration in the
    /// running Hex, then list and send what you recorded (`hex capture`
    /// still works).
    #[command(name = "annotate", alias = "capture")]
    Annotate {
        #[command(subcommand)]
        command: CaptureCommand,
    },
    /// Print a shell completion script for `hex` (bash, zsh, fish, elvish,
    /// or PowerShell).
    Completions {
        /// The shell to print a completion script for.
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
    /// Print Hex's recent log lines; works without Hex running.
    Logs {
        /// Read process.log (Rust and native diagnostics) instead of the
        /// live.ndjson event log.
        #[arg(long)]
        process: bool,
        /// How many lines from the end.
        #[arg(short = 'n', long, default_value_t = 50)]
        lines: usize,
        /// Keep printing new lines until interrupted.
        #[arg(short, long)]
        follow: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum CommandsCommand {
    /// Create ~/.config/hex with a starter config, or refresh its typings.
    Init,
    /// Load ~/.config/hex's config as Hex would and report what it registers
    /// or why it fails.
    Check,
}

#[derive(Subcommand, Debug)]
pub enum SettingsCommand {
    /// Every setting with its value, kind, and whether it can be set.
    List {
        #[command(flatten)]
        output: Output,
    },
    /// One setting's value, or every setting under a prefix (`meetings`).
    Get {
        key: String,
        #[command(flatten)]
        output: Output,
    },
    /// Change a setting as the window would.
    ///
    /// Booleans take on/off, shortcuts take text such as `option+shift+v`,
    /// `right-command`, `fn`, or `f5`, and optional settings take `none`.
    Set {
        key: String,
        value: String,
        #[command(flatten)]
        output: Output,
    },
    /// Set several settings at once from a JSON object of `key: value`,
    /// all or none; other settings keep their values.
    ///
    /// Values are JSON (`true`, `0.4`, `"option+space"`, `null` for none);
    /// `transcription.language` sets the language MAI-Transcribe is told to
    /// expect (`transcription.model` takes only `mai_transcribe`). With Hex
    /// stopped,
    /// writes settings.json directly.
    Apply {
        /// A JSON file, or `-` for standard input.
        file: std::path::PathBuf,
        #[command(flatten)]
        output: Output,
    },
}

#[derive(Subcommand, Debug)]
pub enum OnboardingCommand {
    /// Open the first-run onboarding in the window now, as on a new install.
    ///
    /// Forgets that onboarding finished. Settings, history, models, and permissions stay,
    /// so their steps pass at once.
    #[command(visible_alias = "restart")]
    Reset {
        #[command(flatten)]
        output: Output,
    },
}

#[derive(Subcommand, Debug)]
pub enum WindowCommand {
    /// Open the window, at a pane if given.
    Show {
        #[arg(value_enum)]
        pane: Option<Pane>,
        #[command(flatten)]
        output: Output,
    },
    /// Close the window. Hex keeps running in the menu bar.
    Hide {
        #[command(flatten)]
        output: Output,
    },
}

#[derive(Subcommand, Debug)]
pub enum VocabularyCommand {
    /// Every term with its "sounds like" spellings.
    List {
        #[command(flatten)]
        output: Output,
    },
    /// Add a term, or more spellings to a term already in the list.
    Add {
        term: String,
        /// Spellings a transcript may show instead, comma-separated
        /// (`--sounds-like "capuchin,cap a chino"`).
        #[arg(long, value_name = "SPELLINGS")]
        sounds_like: Option<String>,
        #[command(flatten)]
        output: Output,
    },
    /// Remove a term and its spellings.
    Remove {
        term: String,
        #[command(flatten)]
        output: Output,
    },
}

#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub enum Toggle {
    On,
    Off,
}

/// Exits with `code` once stdout is flushed.
pub fn finish(code: u8) -> ! {
    let _ = std::io::stdout().flush();
    std::process::exit(code.into())
}

/// Runs `command`. `top_level` builds this OS's whole `hex` command tree, and
/// only `completions` asks for it, so no other command pays for it.
pub fn run(command: ControlCli, top_level: impl FnOnce() -> clap::Command) -> u8 {
    match command {
        ControlCli::Status { output } => send(ControlCommand::Status, output),
        ControlCli::Start { output } => launch::start(output),
        ControlCli::Quit { force, output } => send(ControlCommand::Quit { force }, output),
        ControlCli::Restart { force, output } => {
            if !running() {
                #[cfg(target_os = "linux")]
                if crate::linux::service::instance_answers() {
                    return print(restart_older_hex(), output);
                }
                return launch::start(output);
            }
            // Hex's instance outlives its local API, so take a handle on the
            // process to wait for before Hex gets the quit.
            #[cfg(not(target_os = "macos"))]
            let restarting = crate::local_api::watch_running();
            #[cfg(target_os = "linux")]
            if let Err(error) = crate::linux::service::prepare_restart() {
                return print(ControlReply::error("failed", format!("{error:#}")), output);
            }
            #[cfg(target_os = "macos")]
            return send(ControlCommand::Restart { force }, output);
            #[cfg(not(target_os = "macos"))]
            match call(ControlRequest::new(ControlCommand::Restart { force })) {
                Ok(ControlResponse {
                    reply: ControlReply::Done { .. },
                    ..
                }) => print(launch::reopen_after_restart(restarting), output),
                Ok(response) => print(response.reply, output),
                Err(reply) => print(reply, output),
            }
        }
        ControlCli::Dictation {
            action,
            print,
            raw,
            output,
        } => {
            if let Err(error) = super::check_flags(action, print, raw) {
                eprintln!("hex: {}", error.message);
                return 2;
            }
            send(ControlCommand::Dictation { action, print, raw }, output)
        }
        ControlCli::PasteLast { output } => send(ControlCommand::PasteLast, output),
        ControlCli::TypedText { output } => send(ControlCommand::TypedText, output),
        ControlCli::Transcribe {
            file,
            model,
            language,
            srt,
            vtt,
            embed,
            output,
        } => match SubtitleFormat::from_flags(srt, vtt) {
            Some(format) => {
                transcribe::run_subtitles(&file, model, language, format, embed, output)
            }
            None if embed => {
                transcribe::run_subtitles(&file, model, language, SubtitleFormat::Srt, true, output)
            }
            None => transcribe::run(file, model, language, output),
        },
        ControlCli::Import { file, output } => match std::path::absolute(&file) {
            Ok(path) => send(ControlCommand::MeetingImport { path }, output),
            Err(error) => {
                eprintln!("hex: couldn't resolve {}: {error}", file.display());
                2
            }
        },
        ControlCli::Screenshot { pick, output } => {
            send(ControlCommand::Screenshot { pick }, output)
        }
        ControlCli::Settings { command } => settings(command),
        ControlCli::Model { command } => model::run(command),
        ControlCli::Key { command } => key::run(command),
        ControlCli::Window { command } => match command {
            WindowCommand::Show { pane, output } => {
                send(ControlCommand::WindowShow { pane }, output)
            }
            WindowCommand::Hide { output } => send(ControlCommand::WindowHide, output),
        },
        ControlCli::Onboarding {
            command: OnboardingCommand::Reset { output },
        } => send(ControlCommand::OnboardingReset, output),
        ControlCli::CheckForUpdates { output } => send(ControlCommand::CheckForUpdates, output),
        ControlCli::LaunchAtLogin { state, output } => send(
            ControlCommand::LaunchAtLogin {
                enabled: state.map(|state| matches!(state, Toggle::On)),
            },
            output,
        ),
        ControlCli::Vocabulary { command } => match command {
            VocabularyCommand::List { output } => send(ControlCommand::VocabularyList, output),
            VocabularyCommand::Add {
                term,
                sounds_like,
                output,
            } => send(
                ControlCommand::VocabularyAdd {
                    term,
                    sounds_like: sounds_like.into_iter().collect(),
                },
                output,
            ),
            VocabularyCommand::Remove { term, output } => {
                send(ControlCommand::VocabularyRemove { term }, output)
            }
        },
        ControlCli::Logs {
            process,
            lines,
            follow,
        } => logs(process, lines, follow),
        ControlCli::Completions { shell } => completions::run(shell, top_level()),
        ControlCli::History(crate::control::transcript_cli::HistoryArgs {
            action: Some(crate::control::transcript_cli::HistoryAction::Clear { yes, output }),
            ..
        }) => clear_history(yes, output),
        ControlCli::History(args) => report(crate::control::transcript_cli::history(&args)),
        ControlCli::Meetings { command } => meetings(command),
        ControlCli::Mcp { meetings_dir } => report(mcp(meetings_dir)),
        ControlCli::Commands { command } => report(match command {
            CommandsCommand::Init => crate::personal_commands::initialize_workspace()
                .map(|workspace| println!("{}", workspace.display())),
            CommandsCommand::Check => {
                crate::personal_commands::check_workspace().map(|report| println!("{report}"))
            }
        }),
        ControlCli::Labs { command } => report(crate::labs::run(command.as_ref())),
        ControlCli::Experiments { .. } => report(crate::labs::run_retired_experiments()),
        ControlCli::Annotate { command } => capture(command),
    }
}

/// The exit code of a command that runs here rather than in Hex.
fn report(result: color_eyre::Result<()>) -> u8 {
    match result {
        Ok(()) => 0,
        Err(error) => fail(&format!("{error:#}")),
    }
}

/// `hex meetings`: record, stop, and copy in the running Hex; the rest
/// read the meetings folder here.
fn meetings(command: crate::control::transcript_cli::MeetingsCommand) -> u8 {
    use crate::control::transcript_cli::MeetingsCommand;
    match command {
        MeetingsCommand::Record { title, output } => {
            send(ControlCommand::MeetingRecord { title }, output)
        }
        MeetingsCommand::Stop { output } => send(ControlCommand::MeetingStop, output),
        MeetingsCommand::CopyLast { output } => send(ControlCommand::MeetingCopyLast, output),
        MeetingsCommand::Delete { id, output } => {
            send(ControlCommand::MeetingDelete { id }, output)
        }
        command => report(crate::control::transcript_cli::meetings(&command)),
    }
}

/// `hex mcp`: logs to stderr only (stdout carries MCP messages) and touches
/// no app state.
fn mcp(meetings_dir: Option<std::path::PathBuf>) -> color_eyre::Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("HEX_MCP_LOG")
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .init();
    let root = match meetings_dir {
        Some(directory) => directory,
        None => crate::meeting::root()?,
    };
    crate::meeting::mcp::run(root)
}

/// `hex annotate` (alias `hex capture`).
#[derive(Subcommand, Debug)]
pub enum CaptureCommand {
    /// Start recording a capture.
    Start {
        /// Linux: record this area instead of the screen, as X,Y,WIDTH,HEIGHT in pixels (on
        /// X11; Wayland's portal records the screen).
        #[cfg(target_os = "linux")]
        #[arg(long, value_delimiter = ',', value_name = "X,Y,W,H")]
        area: Option<Vec<f64>>,
        #[command(flatten)]
        output: Output,
    },
    /// End the capture and write it in the background.
    Stop {
        #[command(flatten)]
        output: Output,
    },
    /// End the capture and discard it.
    Cancel {
        #[command(flatten)]
        output: Output,
    },
    /// Stop the capture that records, else start one (for a key that fires
    /// on the press only).
    Toggle {
        #[command(flatten)]
        output: Output,
    },
    /// What records, what is being written, and the last capture.
    Status {
        #[command(flatten)]
        output: Output,
    },
    /// Export the last 15 s from the rolling screen buffer into a capture
    /// bundle (`labs.annotate_replay`, macOS 27+).
    Replay {
        #[command(flatten)]
        output: Output,
    },
    /// The newest captures, newest first.
    List {
        /// How many to show (20 unless given).
        #[arg(long)]
        limit: Option<usize>,
        #[command(flatten)]
        output: Output,
    },
    /// One capture's words, files, and where it went.
    Show {
        /// A bundle name, path, or `latest`.
        capture: String,
        #[command(flatten)]
        output: Output,
    },
    /// Send a capture to an OpenCode session.
    Send {
        /// A bundle name, path, or `latest`.
        capture: String,
        /// A session ID, or for the newest capture a session its route
        /// lists by name. Without it, where its route or last send says.
        #[arg(long)]
        to: Option<String>,
        /// Also save a rule that always sends this capture's site or app
        /// there (the newest routed capture only).
        #[arg(long)]
        always: bool,
        #[command(flatten)]
        output: Output,
    },
    /// Turn the pen on or off while a recording runs (as the capsule's pen),
    /// or start one that draws. Bind it in your desktop's keyboard shortcuts
    /// when it has no shortcuts portal.
    #[cfg(target_os = "linux")]
    Draw {
        #[command(flatten)]
        output: Output,
    },
    /// Take back the newest send while it can be undone (as the capsule's
    /// Undo).
    Undo {
        #[command(flatten)]
        output: Output,
    },
    /// What routing sees for a capture and what it decides (Scrawl's
    /// `route --explain`). Sends nothing.
    Route {
        /// A bundle name, path, or `latest`.
        capture: String,
        /// Accepted for Scrawl's spelling; `route` only ever explains.
        #[arg(long, hide = true)]
        explain: bool,
        /// Ask Jev again now (one call).
        #[arg(long)]
        ask_jev: bool,
        #[command(flatten)]
        output: Output,
    },
    /// Print a capture's summary, its marks, or its manifest, for a coding agent
    /// (Labs › Agent tools for captures).
    Inspect(annotate_read::Inspect),
    /// A dense sheet of frames around a moment or a mark, for a coding agent
    /// (Labs › Agent tools for captures).
    Zoom(annotate_read::Zoom),
    /// Extract frames across a time range, one PNG each, for a coding agent
    /// (Labs › Agent tools for captures).
    Frames(annotate_read::Frames),
    /// Print the skill that teaches a coding agent to read captures
    /// (Labs › Agent tools for captures).
    Skill,
}

/// Runs `hex capture`: on macOS through the running Hex; on Linux the
/// folder reads (`list`, `show`, `route`, `send`) run here, and the
/// recording commands go to the running Hex's listener; on Windows every
/// command goes to the running Hex. The agent reads (`inspect`, `zoom`,
/// `frames`, and `skill`) run here, in the CLI process, on every OS. A build
/// without the capture engine answers `unsupported`.
pub fn capture(command: CaptureCommand) -> u8 {
    use crate::control::{ControlCommand as C, ScrawlCaptureAction as A};
    // The reads run here, on every OS: they only touch bundle files and the
    // video decoder, so Hex needn't be running.
    let (command, output) = match command {
        CaptureCommand::Inspect(args) => return annotate_read::inspect(args),
        CaptureCommand::Zoom(args) => return annotate_read::zoom(args),
        CaptureCommand::Frames(args) => return annotate_read::frames(args),
        CaptureCommand::Skill => return annotate_read::skill(),
        #[cfg(target_os = "linux")]
        CaptureCommand::Start {
            area: Some(area),
            output,
        } => {
            let [x, y, width, height] = area[..] else {
                return print(
                    ControlReply::error("invalid", "--area takes X,Y,WIDTH,HEIGHT"),
                    output,
                );
            };
            return print(
                crate::linux::service::capture_area([x, y, width, height]),
                output,
            );
        }
        CaptureCommand::Start { output, .. } => (C::ScrawlCapture { action: A::Start }, output),
        CaptureCommand::Stop { output } => (C::ScrawlCapture { action: A::Stop }, output),
        CaptureCommand::Cancel { output } => (C::ScrawlCapture { action: A::Cancel }, output),
        CaptureCommand::Toggle { output } => (C::ScrawlCapture { action: A::Toggle }, output),
        CaptureCommand::Status { output } => (C::ScrawlCapture { action: A::Status }, output),
        CaptureCommand::Replay { output } => (C::ScrawlCapture { action: A::Replay }, output),
        CaptureCommand::List { limit, output } => (C::ScrawlCaptureList { limit }, output),
        CaptureCommand::Show { capture, output } => (C::ScrawlCaptureShow { capture }, output),
        CaptureCommand::Send {
            capture,
            to,
            always,
            output,
        } => (
            C::ScrawlCaptureSend {
                capture,
                to,
                always,
            },
            output,
        ),
        CaptureCommand::Route {
            capture,
            explain: _,
            ask_jev,
            output,
        } => (C::ScrawlCaptureRoute { capture, ask_jev }, output),
        CaptureCommand::Undo { output } => (C::ScrawlCaptureUndo, output),
        #[cfg(target_os = "linux")]
        CaptureCommand::Draw { output } => {
            return print(crate::linux::service::capture_draw(), output);
        }
    };
    #[cfg(not(hex_capture))]
    {
        let _ = command;
        print(
            ControlReply::error("unsupported", "Annotate isn't available on this OS yet"),
            output,
        )
    }
    #[cfg(all(hex_capture, any(target_os = "macos", target_os = "windows")))]
    return send(command, output);
    #[cfg(all(hex_capture, target_os = "linux"))]
    {
        let reply = match command {
            C::ScrawlCaptureList { limit } => crate::capture_host::list_captures(limit),
            C::ScrawlCaptureShow { capture } => crate::capture_host::show_capture(&capture),
            // The running Hex's router sends, so its Undo can take it back.
            C::ScrawlCaptureSend {
                capture,
                to,
                always,
            } => Ok(crate::linux::service::capture_send(capture, to, always)),
            C::ScrawlCaptureUndo => Ok(crate::linux::service::capture_undo()),
            C::ScrawlCaptureRoute { capture, ask_jev } => {
                crate::capture_host::explain_capture(&capture, ask_jev)
            }
            C::ScrawlCapture { action } => Ok(crate::linux::service::capture(action)),
            _ => unreachable!("only capture commands"),
        };
        print(reply.unwrap_or_else(ControlReply::from), output)
    }
}

pub fn settings(command: SettingsCommand) -> u8 {
    match command {
        SettingsCommand::List { output } => send(ControlCommand::SettingsGet { key: None }, output),
        SettingsCommand::Get { key, output } => {
            send(ControlCommand::SettingsGet { key: Some(key) }, output)
        }
        SettingsCommand::Set { key, value, output } => {
            send(ControlCommand::SettingsSet { key, value }, output)
        }
        SettingsCommand::Apply { file, output } => apply_settings(&file, output),
    }
}

/// How handing settings to a running Hex went, or why it couldn't wait.
enum Handoff {
    /// The running Hex took the work, or the lock was free and the work was
    /// written here; holds that command's exit code.
    Done(u8),
    /// On Linux, a Hex too old for `hex` commands answers on its socket.
    #[cfg(target_os = "linux")]
    OlderHex,
    /// A Hex held the settings lock and didn't answer before the deadline.
    Deadline,
}

/// `settings apply`'s wait, shared with `model use`: a Hex that holds the
/// service lock may have read settings.json already, so hand the work to the
/// Hex that answers (`send`), or write it here while the lock is held
/// (`write`). Only a lock that never answers gives up.
fn hand_off(send: impl FnOnce() -> u8, write: impl FnOnce() -> u8) -> Handoff {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(35);
    loop {
        if running() {
            return Handoff::Done(send());
        }
        // A Hex that holds the service lock may have read settings.json
        // already; wait for it to answer instead of writing behind it.
        #[cfg(target_os = "linux")]
        let lock = crate::desktop::instance::acquire("service");
        #[cfg(not(target_os = "linux"))]
        let lock: color_eyre::Result<()> = Ok(());
        match lock {
            Ok(_lock) if !running() => return Handoff::Done(write()),
            Ok(_) => {}
            #[cfg(target_os = "linux")]
            Err(_) if crate::linux::service::instance_answers() => return Handoff::OlderHex,
            Err(_) if std::time::Instant::now() >= deadline => return Handoff::Deadline,
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    }
}

/// `hex settings apply`: the running Hex saves and adopts the settings, so
/// it never overwrites them from memory; with no Hex running they are
/// written to settings.json here.
fn apply_settings(file: &std::path::Path, output: Output) -> u8 {
    use std::io::Read;

    let mut text = String::new();
    let read = if file == std::path::Path::new("-") {
        std::io::stdin().read_to_string(&mut text).map(drop)
    } else {
        std::fs::read_to_string(file).map(|read| text = read)
    };
    if let Err(error) = read {
        return fail(&format!("couldn't read {}: {error}", file.display()));
    }
    let values: serde_json::Map<String, serde_json::Value> = match serde_json::from_str(&text) {
        Ok(values) => values,
        Err(error) => return fail(&format!("expected a JSON object of settings: {error}")),
    };
    let handoff = hand_off(
        || {
            send(
                ControlCommand::SettingsApply {
                    values: values.clone(),
                },
                output,
            )
        },
        || print(apply_offline(&values), output),
    );
    finish_handoff(handoff, "hex settings apply", output)
}

/// The exit code of a handed-off `command`: the work's own, or why no Hex
/// took it and it couldn't be written here.
fn finish_handoff(handoff: Handoff, command: &str, output: Output) -> u8 {
    match handoff {
        Handoff::Done(code) => code,
        #[cfg(target_os = "linux")]
        Handoff::OlderHex => print(older_hex(), output),
        Handoff::Deadline => print(
            ControlReply::error(
                "busy",
                format!("Hex is starting but didn't answer; run `{command}` again"),
            ),
            output,
        ),
    }
}

fn apply_offline(values: &serde_json::Map<String, serde_json::Value>) -> ControlReply {
    let result = crate::app_settings::AppSettings::load()
        .map_err(|error| {
            super::ControlError::new("internal", format!("couldn't read settings: {error:#}"))
        })
        .and_then(|before| {
            let change =
                super::settings::apply_all(&before, values, &crate::rune_ui::shortcut_rules())?;
            if !change.changed(&before) {
                return Ok(ControlReply::unchanged(
                    "Every setting already has its value",
                ));
            }
            before.update(&change.settings).map_err(|error| {
                super::ControlError::new("internal", format!("couldn't save: {error:#}"))
            })?;
            Ok(ControlReply::done(change.message))
        });
    result.unwrap_or_else(ControlReply::from)
}

/// `hex history clear`; the confirmation is asked here, before Hex is.
pub fn clear_history(confirm: bool, output: Output) -> u8 {
    if !confirm {
        return print(
            ControlReply::error(
                "confirmation-required",
                "this deletes every retained dictation; pass --yes to clear history",
            ),
            output,
        );
    }
    send(ControlCommand::HistoryClear, output)
}

pub fn send(command: ControlCommand, output: Output) -> u8 {
    match call(ControlRequest::new(command)) {
        Ok(response) => print(response.reply, output),
        Err(reply) => print(reply, output),
    }
}

/// Every OS reaches the running Hex through its local API's owner-only
/// discovery file and bearer-authenticated `POST /control`.
fn running() -> bool {
    crate::local_api::running_pid().is_some()
}

/// `hex settings set key value` in the running Hex, which saves and applies
/// it; `None` when no Hex runs.
pub(crate) fn set_in_running_hex(key: &str, value: &str) -> Option<ControlReply> {
    running().then(|| {
        call(ControlRequest::new(ControlCommand::SettingsSet {
            key: key.into(),
            value: value.into(),
        }))
        .map_or_else(|reply| reply, |response| response.reply)
    })
}

fn call(request: ControlRequest) -> Result<ControlResponse, ControlReply> {
    if !running() {
        return Err(absent());
    }
    crate::local_api::call_control(&request)
        .map_err(|error| ControlReply::error("transport", format!("{error:#}")))
}

pub(crate) fn not_running() -> ControlReply {
    ControlReply::error("not-running", "Hex is not running; run `hex start`")
}

/// Why no Hex answered `/control`: on Linux an older Hex an update left
/// running answers only on its socket (#915).
fn absent() -> ControlReply {
    #[cfg(target_os = "linux")]
    if crate::linux::service::instance_answers() {
        return older_hex();
    }
    not_running()
}

/// An older Hex that predates `hex` commands over the local API.
#[cfg(target_os = "linux")]
fn older_hex() -> ControlReply {
    ControlReply::error(
        "outdated",
        "an older Hex is still running (Hex was updated) and doesn't take `hex` commands; run `hex restart`",
    )
}

/// `hex restart` with an older Hex running: restarts its systemd unit into
/// the installed build, then waits until the new Hex answers.
#[cfg(target_os = "linux")]
fn restart_older_hex() -> ControlReply {
    use std::time::{Duration, Instant};

    if !crate::linux::service::supervised() {
        return ControlReply::error(
            "failed",
            "an older Hex is running outside its systemd unit; quit it from its window or tray, then run `hex start`",
        );
    }
    if let Err(error) = crate::linux::service::restart() {
        return ControlReply::error("failed", format!("{error:#}"));
    }
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(20) {
        if running() {
            return ControlReply::done("Restarted Hex");
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    ControlReply::done("Restarted Hex; it isn't answering yet (it may still be starting)")
}

fn logs(process: bool, lines: usize, follow: bool) -> u8 {
    use std::io::{BufRead, Seek, SeekFrom};

    let path = match crate::app_paths::logs_dir() {
        Ok(directory) => directory.join(if process {
            "process.log"
        } else {
            "live.ndjson"
        }),
        Err(error) => return fail(&format!("{error:#}")),
    };
    let mut file = match std::fs::File::open(&path) {
        Ok(file) => file,
        Err(error) => return fail(&format!("couldn't read {}: {error}", path.display())),
    };
    let length = file.metadata().map(|metadata| metadata.len()).unwrap_or(0);
    // Read at most the last 4 MiB for the tail.
    let start = length.saturating_sub(4 * 1024 * 1024);
    let mut reader = std::io::BufReader::new(&mut file);
    if reader.seek(SeekFrom::Start(start)).is_err() {
        return fail("couldn't read the log");
    }
    let mut tail = std::collections::VecDeque::with_capacity(lines.min(10_000));
    let mut line = String::new();
    let mut first = start > 0;
    while reader.read_line(&mut line).unwrap_or(0) > 0 {
        if !std::mem::take(&mut first) {
            if tail.len() == lines {
                tail.pop_front();
            }
            if lines > 0 {
                tail.push_back(line.clone());
            }
        }
        line.clear();
    }
    let mut stdout = std::io::stdout().lock();
    for line in tail {
        let _ = stdout.write_all(line.as_bytes());
    }
    let _ = stdout.flush();
    if !follow {
        return 0;
    }
    let mut position = reader.stream_position().unwrap_or(length);
    drop(reader);
    loop {
        std::thread::sleep(std::time::Duration::from_millis(250));
        let length = match std::fs::metadata(&path) {
            Ok(metadata) => metadata.len(),
            Err(_) => continue,
        };
        if length < position {
            // Rotated or truncated: start over from the new file.
            match std::fs::File::open(&path) {
                Ok(reopened) => file = reopened,
                Err(_) => continue,
            }
            position = 0;
        }
        if length == position {
            continue;
        }
        if file.seek(SeekFrom::Start(position)).is_err() {
            continue;
        }
        let mut reader = std::io::BufReader::new(&mut file);
        while reader.read_line(&mut line).unwrap_or(0) > 0 {
            if !line.ends_with('\n') {
                break;
            }
            position += line.len() as u64;
            if stdout.write_all(line.as_bytes()).is_err() {
                return 0;
            }
            line.clear();
        }
        line.clear();
        let _ = stdout.flush();
    }
}

fn fail(message: &str) -> u8 {
    eprintln!("hex: {message}");
    EXIT_REFUSED
}

pub(crate) use human::print;
#[cfg(test)]
use human::*;

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::control::{
        ApiKeyReport, ApiKeySource, ApiKeyStatus, ModelInfo, StatusReport, settings::SettingValue,
    };
    use crate::dictation::vocabulary::VocabularyEntry;

    #[test]
    fn exit_codes_are_stable() {
        assert_eq!(exit_code(&ControlReply::done("ok")), 0);
        assert_eq!(exit_code(&ControlReply::unchanged("ok")), 0);
        assert_eq!(exit_code(&ControlReply::error("busy", "x")), EXIT_REFUSED);
        assert_eq!(exit_code(&not_running()), EXIT_NOT_RUNNING);
        assert_eq!(
            exit_code(&ControlReply::error("no-speech", "x")),
            EXIT_NO_SPEECH
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_older_hex_is_not_reported_as_not_running() {
        let reply = older_hex();
        assert_eq!(exit_code(&reply), EXIT_REFUSED);
        assert!(matches!(
            &reply,
            ControlReply::Error { code, message } if code == "outdated" && message.contains("hex restart")
        ));
    }

    #[test]
    fn one_setting_prints_its_bare_value() {
        let setting = |key: &str, value: Value| SettingValue {
            key: key.into(),
            value,
            kind: "text".into(),
            choices: vec![],
            writable: true,
            about: String::new(),
            available: true,
        };
        assert_eq!(
            human_settings(&[setting("dictation_hotkey", "option".into())]),
            "option\n"
        );
        assert_eq!(human_settings(&[setting("a", Value::Null)]), "none\n");
        let listed = human_settings(&[
            setting("sound_effects", true.into()),
            setting("a", 0.5.into()),
        ]);
        assert_eq!(listed, "sound_effects  true\na              0.5\n");
    }

    #[test]
    fn vocabulary_lists_terms_with_their_spellings() {
        assert!(human_vocabulary(&[]).starts_with("The vocabulary is empty"));
        let entries = [
            VocabularyEntry {
                term: "cappuccino".into(),
                sounds_like: vec!["capuchin".into(), "cap a chino".into()],
            },
            VocabularyEntry {
                term: "Rune".into(),
                sounds_like: vec![],
            },
        ];
        assert_eq!(
            human_vocabulary(&entries),
            "cappuccino  (sounds like capuchin, cap a chino)\nRune\n"
        );
    }

    #[test]
    fn status_reads_for_a_person() {
        let mut report = StatusReport {
            app_version: "2.3.1".into(),
            pid: 42,
            memory_footprint_bytes: Some(412_000_000),
            ..Default::default()
        };
        report.meeting.state = "recording".into();
        report.meeting.title = Some("Design sync".into());
        report.meeting.elapsed_seconds = Some(3723);
        report.features.meetings = true;
        report.model.name = "MAI-Transcribe-2.5".into();
        report.model.language = "de".into();
        report.permissions.microphone = "ready".into();
        report.permissions.accessibility = "needs-settings".into();
        let text = human_status(&report);
        assert!(text.starts_with("Hex 2.3.1 (pid 42, 412 MB)\n"));
        assert!(text.contains("Meeting      recording “Design sync” for 1:02:03\n"));
        assert!(
            text.contains("Model        MAI-Transcribe-2.5, language: German (de)\n"),
            "{text}"
        );
        assert!(
            text.contains("API key      not set — run `hex key set`\n"),
            "{text}"
        );
        assert!(
            text.contains(
                "Permissions  microphone ready, accessibility needs-settings, API key not set\n"
            ),
            "{text}"
        );
        assert!(text.ends_with("Labs         none\n"));
        report.labs = vec!["live-text".into(), "meetings".into()];
        assert!(human_status(&report).ends_with("Labs         live-text, meetings\n"));
    }

    fn saved_key() -> ApiKeyReport {
        ApiKeyReport {
            source: ApiKeySource::Saved,
            redacted: "••••abcd".into(),
        }
    }

    fn mai(language: &str, api_key: Option<ApiKeyReport>, api_url: &str) -> ModelInfo {
        ModelInfo {
            id: "mai_transcribe".into(),
            name: "MAI-Transcribe-2.5".into(),
            live: "MAI-Transcribe-2-Streaming".into(),
            selected: true,
            language: language.into(),
            api_key,
            api_url: api_url.into(),
        }
    }

    #[test]
    fn status_shows_the_language_and_the_key_by_its_tail() {
        let mut report = StatusReport::default();
        report.model.name = "MAI-Transcribe-2.5".into();
        report.model.language = "auto".into();
        report.model.api_key = Some(saved_key());
        report.model.error = Some("couldn't save settings".into());
        report.permissions.ready = true;
        let text = human_status(&report);
        assert!(
            text.contains(
                "Model        MAI-Transcribe-2.5, language: auto (MAI-Transcribe detects it); \
                 error: couldn't save settings\n"
            ),
            "{text}"
        );
        assert!(
            text.contains("API key      set (••••abcd, saved)\n"),
            "{text}"
        );
        assert!(text.contains("Permissions  ready\n"), "{text}");
        report.model.api_key = Some(ApiKeyReport {
            source: ApiKeySource::Environment,
            redacted: "••••abcd".into(),
        });
        assert!(
            human_status(&report)
                .contains("API key      set (••••abcd, from AZURE_SPEECH_API_KEY)\n")
        );
    }

    #[test]
    fn the_model_list_and_status_say_where_audio_goes_and_nothing_about_installs() {
        let endpoint = "https://my-hex.cognitiveservices.azure.com";
        let listed = human_models(&[mai("de", Some(saved_key()), endpoint)]);
        assert_eq!(
            listed,
            "* mai_transcribe  MAI-Transcribe-2.5  live: MAI-Transcribe-2-Streaming  \
             language: German (de)  API key: set (••••abcd, saved)\n"
        );
        let status = human_model(&mai("auto", None, endpoint));
        assert_eq!(
            status,
            "Model: MAI-Transcribe-2.5 (mai_transcribe; live: MAI-Transcribe-2-Streaming)\n\
             Language: auto (MAI-Transcribe detects it)\n\
             API key: not set — run `hex key set`\n\
             API: https://my-hex.cognitiveservices.azure.com\n\
             Audio you dictate is sent to Microsoft for transcription.\n"
        );
        let no_endpoint = human_model(&mai("auto", None, ""));
        assert!(
            no_endpoint
                .contains("API: no Azure endpoint — run `hex settings set mai.endpoint <url>`\n"),
            "{no_endpoint}"
        );
        for text in [listed, status, no_endpoint] {
            let text = text.to_lowercase();
            for word in ["install", "download", "local", "offline", "on-device"] {
                assert!(!text.contains(word), "`{word}` in {text}");
            }
        }
    }

    #[test]
    fn key_status_shows_its_source_tail_and_file_and_never_the_key() {
        let set = human_api_key(&ApiKeyStatus {
            api_key: Some(saved_key()),
            key_file: Some("/tmp/hex/azure-speech.key".into()),
        });
        assert_eq!(
            set,
            "Azure API key: set (••••abcd, saved)\nKey file: /tmp/hex/azure-speech.key\n"
        );
        let unset = human_api_key(&ApiKeyStatus::default());
        assert_eq!(unset, "Azure API key: not set — run `hex key set`\n");
        let environment = human_api_key(&ApiKeyStatus {
            api_key: Some(ApiKeyReport {
                source: ApiKeySource::Environment,
                redacted: "••••abcd".into(),
            }),
            key_file: None,
        });
        assert_eq!(
            environment,
            "Azure API key: set (••••abcd, from AZURE_SPEECH_API_KEY)\n"
        );
    }

    #[test]
    fn status_reports_labs_and_reads_older_replies_without_it() {
        let report = StatusReport {
            labs: vec!["live-text".into()],
            ..Default::default()
        };
        let mut json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["labs"], serde_json::json!(["live-text"]));
        json.as_object_mut().unwrap().remove("labs");
        let older: StatusReport = serde_json::from_value(json).unwrap();
        assert!(older.labs.is_empty());
    }
}
