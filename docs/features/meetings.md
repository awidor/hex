# Meetings (beta)

Record a call: Hex captures the other participants (system audio) and you
(microphone) as separate tracks, sends the speech on both tracks to
MAI-Transcribe-2.5 on the user's Azure resource ([Transcribe](#transcribe)),
and saves a Markdown transcript. After Stop, each track goes to Azure once
more, whole, with diarization, so the transcript names each voice: `You`,
then `Speaker 1`, `Speaker 2`, … in the order they first speak, or the name
the user gives one ([Speakers](#speakers)). Without diarization the turns say
`You` and `Them`.
Recording a meeting therefore sends the other participants' audio to that
service too, under its retention policy
([cost and privacy](transcription.md#cost-and-privacy)); the WAVs,
transcripts, and notes are stored on this computer. Recording starts
automatically only for calls from a website or app set to Always record, and
never stops automatically unless Stop when the call ends is on (a
permanent Meetings setting since the 2026-12 merge; see [meetings.auto-stop](#record)).
This map describes macOS, where meetings are most complete; [Linux and Windows](#linux-and-windows)
lists where they differ. Since the 2026-12 merge, meetings also record on
Linux (PipeWire monitor capture) and Windows (WASAPI loopback), as they did before it.

Linked checks are locators unless an executed result is recorded below.
Proof in this fork: MAI's batch requests and diarization were probed against
a real Azure resource (2026-12-03, `scripts/mai-probe.py`), but no meeting
chunk has been sent through a real recording. macOS code is not
compiled, Windows code is type-checked by cross compilation only, and Linux
is compiled and unit-tested with fake transcribers and synthetic audio
([transcription.md](transcription.md#not-verified)). **The 2026-12 upstream
merge is unverified: the full test suite is still being fixed, goldens need
regeneration on Linux, and nothing was runtime-tested after the merge.**
Dated observations below come from upstream Hex and stand only for code this
fork left unchanged (detection, capture, capsules, echo signal analysis,
notes, queries).

## How To Get To It

```ts
Labs > Meetings switch (macOS)                       // meetings.opt-in; off by default
├── Off -> only the Labs switch -> Turn on -> meetings.enabled = true
├── On -> Meetings joins the sidebar; header switch Recordings | Settings;
│   menu-bar items, call detection
│   Settings view: Call recording, After a meeting, Calendar, Detected calls, Advanced ▸
│   ├── System Audio Recording                  // meetings.permission; asked only now
│   │   ├── Untrusted row shown / Allow -> retired Hex IDs cleared (`ScreenCapture` + `AudioCapture`)
│   │   ├── Allow -> macOS prompt the first time (tour's permission_control)
│   │   ├── Decided before -> Privacy pane + drag guide ("System Audio Recording Only")
│   │   ├── Asked -> pulse; TCC preflight re-read on each poll, no reopen needed
│   │   ├── Returned from System Settings still untrusted -> "Still grey? Fix it"
│   │   │   (`AudioCapture` reset on running bundle + retired IDs, re-prompt / guide)
│   │   └── Granted -> the Allow pill morphs into a green Allowed; moves to Advanced
│   ├── After a meeting -> Summaries, Keep meetings, Keep audio
│   │   (a permanent row since the 2026-12 merge; the Expire meeting audio
│   │   lab is gone), Transcript folder
│   │   (~/Documents/Hex Meetings; Reveal / choose; its error shows here)
│   │   └── Summaries pop-up (meetings.summaries; one-time migration
│   │       "meeting-summaries-choice" from the two retired switches)
│   │       ├── Off -> "No titles or summaries"
│   │       ├── On this Mac (default) -> Apple Intelligence only; "Titles and
│   │       │   short summaries, written on this Mac"; never sends anything to
│   │       │   OpenCode, so the old OpenCode fallback is gone
│   │       │   └── Apple Intelligence unavailable -> the option stays chosen
│   │       │       but disabled ("Turn on Apple Intelligence in System
│   │       │       Settings"); the row's line turns amber "Turn on Apple
│   │       │       Intelligence in System Settings to write them on this Mac";
│   │       │       a meeting records notes_error as before
│   │       └── OpenCode -> "Sends the transcript to your OpenCode model";
│   │           Model nests under it: a searchable picker of the running
│   │           OpenCode's models (refreshed each time it opens; no Refresh),
│   │           "Hex picks a fast model" first (clears meetings.opencode_model
│   │           -> the ranked fast models); a pick is used alone, no fallback.
│   │           OpenCode missing or failing -> a notice with Check again /
│   │           Retry, the saved model kept and shown by its ID (#1107, #1301)
│   │       // checks: summaries_are_one_choice_with_opencode_s_model_under_it,
│   │       // on_this_mac_without_apple_intelligence_stays_chosen_with_the_fix
│   │       // (src/rune_ui/tests/panes.rs); scenes meetings-summaries,
│   │       // meetings-summaries-unavailable, meetings-summary-model
│   ├── Advanced -> Show recording indicator (on by default; corner-snapping
│   │   capsule) and the System Audio Recording row once allowed
│   ├── Calendar -> Connect calendar; reminders before meetings // meetings.calendar
│   └── Detected calls -> Ask / Always record / Never offer per provider // meetings.policy
│       ├── Slack huddles, Zoom, Google Meet, Microsoft Teams, FaceTime, WhatsApp,
│       │   Gather, Discord (always listed)
│       ├── also Signal, Telegram, WeChat, LINE, Webex, Element,
│       │   Phone, Google Voice, Messenger, and GroupMe (always listed;
│       │   Labs › More call apps graduated upstream in the 2026-12 merge:
│       │   Hex always offers to record calls in every app it knows)
│       └── then each website or app chosen for from an offer's "…"
└── Off -> Controller idles; no microphone-activity inspection or shortcut;
           the pane leaves the sidebar

Debug builds -> Always in the sidebar (DEVELOPER_FEATURES_ENABLED)
Agents -> hex mcp (read-only MCP server; works whether or not Meetings is on)
Subtitles -> hex meetings show <id> --srt | --vtt, or Save subtitles… in a
             finished meeting's ⋯ menu                // always available
             cues from the final pass's word times (words.ndjson): at most
             2 lines of 42 columns and 7 s, at least 1 s, broken at sentence
             ends, 600 ms pauses, and speaker changes; SRT names the speaker
             when it changes, VTT tags every cue <v Name>; each line is cut on
             its own, so two voices at once get overlapping cues
             └── no word times (not diarized, or older meetings) -> the lines,
                 split the same way by length, their span shared by length
             (meeting/subtitles.rs; checks in meeting/subtitles/tests.rs;
             docs/transcript-cli.md)
Video subtitles -> an imported video's ⋯ menu: Add subtitles to video
             (every OS; needs ffmpeg)                  // meetings.video-subtitles
             ├── ffmpeg muxes the SubRip cues as a soft track into
             │   <stem>.subtitled.<ext> beside the original ((2), (3), … when
             │   taken; never overwrites); every picture, sound, and existing
             │   subtitle stream copied, nothing re-encoded
             ├── MP4/MOV/M4V -> mov_text, MKV -> SubRip, WebM -> WebVTT;
             │   others refused; language from the pass's locale (ISO 639-2)
             ├── off the UI thread ("Adding subtitles…"), killed when Hex quits
             │   or after 30 min; done -> the copy is shown in its folder
             ├── ffmpeg from PATH, else (macOS) /opt/homebrew/bin,
             │   /usr/local/bin, /opt/local/bin; missing -> refused naming it
             └── the original moved or deleted -> refused
             hex transcribe <video> --srt|--vtt [--embed]: the same cues for a
             file with no meeting record (docs/cli.md)
             (meeting/video_subtitles.rs; check
             a_soft_subtitle_track_joins_a_copy_of_each_video runs where ffmpeg
             and ffprobe are installed: ran on macOS 2026-12-03, MP4, MKV, WebM)
Apps -> GET /meetings/events on the local API      // always available
        since the 2026-12 merge (Labs › Meeting finished event graduated)
        one SSE event per meeting once its final transcript is written:
        {"type":"meeting.finished","id":"<id>"}, nothing else; one subscriber
        (docs/streams.md, labs.md)
Recordings list icons                               // always on (#1290; graduated from Labs)
        each row's title gets a small faint icon: Zoom, Google Meet, Teams,
        Slack, or Webex when the meeting's app names it, else a neutral call
        icon (FaceTime, Discord, WhatsApp, manual recordings)
        (platform_icon in rune_ui/meetings.rs; CallProvider::from_meeting_app in
        calendar.rs; check: platform_icons_fall_back_to_a_neutral_one; goldens
        meetings light/dark show Zoom, FaceTime, and the neutral icon)
Import audio or video                               // always available (every OS)
        Meetings header -> Import audio or video… beside Start recording, or
        drop a file on the recordings list, or hex import <file>; see
        Import Audio Or Video below
Live transcript scrolling                           // always on since the
        2026-12 merge (Labs › Follow live transcript graduated upstream)
        while the selected meeting is Starting or Recording (no Stop
        pending), the detail card's scroll sticks to the bottom: new turns
        stay in view; scrolling up stops following, scrolling back to the
        bottom follows again. Finished meetings -> scroll by hand
        (follows_live_transcript in rune_ui/meetings.rs; not observed on a real call)
```

Requires the Azure API key and endpoint
([transcription.md](transcription.md#api-key-and-endpoint)),
Microphone, and System Audio
Recording (the "System Audio Recording Only" list under Privacy & Security ›
Screen & System Audio Recording; `NSAudioCaptureUsageDescription`). Screen
Recording alone still works through the ScreenCaptureKit fallback. The opt-in is `meetings.enabled` in `settings.json`, alongside
`meetings.show_recording_indicator` (default `true`) and
`meetings.recording_indicator_corner` (default `top_right`)
([app_settings.rs](../../src/app_settings.rs) `MeetingSettings`). Recording
refuses to start without either grant and asks macOS for System Audio Recording.
Without an API key it refuses before any folder or audio exists, with
"no Azure API key is set (Settings › General, or `hex key set`)"
(`require_api_key` in [meeting.rs](../../src/meeting.rs)); the same check
stops an import, a pending final pass, and the debug `hex meeting transcribe`.
No test covers the refusal.

## Linux and Windows

The same controller, recorder, transcript pipeline, store, pane, capsules,
and notes run on Linux and Windows (beta, in Labs, off by default). Only these
adapters differ ([meeting/linux.rs](../../src/meeting/linux.rs),
[meeting/windows.rs](../../src/meeting/windows.rs),
[microphone_activity/linux.rs](../../src/microphone_activity/linux.rs),
[microphone_activity/windows.rs](../../src/microphone_activity/windows.rs),
[meeting/runtime.rs](../../src/meeting/runtime.rs)):

```ts
System audio                                      // meetings.system-audio
├── Linux -> one pw-record per output's monitor (stream.capture.sink), mixed,
│   so a call playing on a headset or dock instead of the default output is
│   still heard (since the 2026-12 merge, #1801); a capture that ends while
│   its target is still listed starts again (a Bluetooth card switching
│   A2DP/HFP does not silence the meeting); no pw-record -> recording
│   refuses with "Install PipeWire's pw-record". Labs › Choose meeting
│   audio on -> one capture for the chosen output, or one per running
│   output stream of the chosen app, silence while the source is absent
└── Windows -> WASAPI loopback (cpal) of the outputs the call app plays on,
    mixed into the one system track, so a call playing on a headset that
    isn't the default output is recorded (#1221). A call recording prefers
    the outputs where the app's own microphone holder also plays, then any
    output one of its processes plays on, so a virtual mixer's (SteelSeries
    Sonar, VB-Cable, Voicemeeter) playback of the user's processed
    microphone and replay of the call is not mixed in; for a manual
    recording, every active output is heard. While a detected call app has
    no playback session yet, or its sessions can't be read, every output is
    heard until the 2 s check finds the app's outputs. When none of the
    app's outputs open, Hex hears every output and stops following the app
    for that source. Silence while nothing plays is padded on resume. A
    route check every 2 s reopens on a changed output list while hearing
    every one, or when the app's outputs move (by endpoint id): a changed
    microphone-holder set, or any change between app sets. Outputs chosen
    from the microphone holder stay open for an app set that still covers
    them: that is the same call seen without its holder, so reopening only
    for a second process's extra outputs would reopen back on the next
    check once the holder returns. Once the outputs came from an app set,
    only that same set stays open, because a new endpoint would otherwise
    never be heard. A temporarily absent session or a failed enumeration
    keeps the current outputs too. A source that stopped following the app
    because none of its outputs would open follows it again when a changed
    output list reopens it. An output whose loopback fails is dropped while
    the others keep recording.
    // checks: the selection is pure and tested in
    // meeting/loopback_route.rs: the_microphone_holder_s_output_beats_
    // another_process_of_the_same_app,
    // a_microphone_holder_that_plays_nothing_falls_back_to_the_app_s_outputs,
    // the_mixer_s_microphone_endpoint_is_never_chosen,
    // an_app_with_no_active_render_session_hears_every_output,
    // a_manual_recording_hears_every_output, and its route changes by
    // a_different_microphone_holder_output_reopens,
    // an_app_output_set_that_covers_the_current_one_does_not_reopen,
    // an_app_output_set_that_leaves_out_the_current_one_reopens,
    // an_app_set_that_grows_beyond_an_app_set_reopens,
    // an_app_set_equal_to_the_microphone_holder_s_does_not_reopen,
    // every_output_keeps_what_is_open; the mix still by
    // audio_on_any_output_reaches_the_system_track (meeting/windows.rs);
    // unverified on real hardware
Call detection                                    // meetings.detect
├── Linux -> one pw-dump --monitor: running Stream/Input/Audio nodes that are
│   not monitor captures, by application.process.binary (node or client)
└── Windows -> active IAudioSessionManager2 sessions on every capture device,
    by process image name
    └── executables map to the macOS keys (zoom -> us.zoom.xos, chrome ->
        com.google.Chrome, ms-teams.exe -> com.microsoft.teams2, ...)
Browser calls -> offered as "Call in <browser>": no site is read yet, so a
    call on any website (Teams on the web, a Teams web app/PWA, Meet, ...) is
    a browser call after 20 s, never the Microsoft Teams (or other service's)
    choice; Always record can't be set for it from an offer
    └── browsers: chrome, chromium, brave, firefox, msedge, vivaldi (vivaldi-bin,
        vivaldi-stable, vivaldi-snapshot; a Vivaldi web app runs in Vivaldi's
        process); others are not detected (#1105)
Permissions -> none asked; the System Audio Recording row is macOS-only
Calendar -> none (no Connect calendar row)
Notes and live chapters -> After a meeting › Summaries is a switch (off by
    default; on = OpenCode): "Titles and short summaries. Sends the transcript
    to your OpenCode model"; Model nests under it while on, as on macOS
    (migrated from Summarize with OpenCode)
    // check: summaries_are_a_switch_off_a_mac (src/rune_ui/tests/panes.rs)
    ├── Summarize -> "Writing a title and summary with OpenCode…" (never
    │   Apple Intelligence off a Mac that has it)
    └── No writer (OpenCode not running) -> "Notes could not be written." with
        the reason, recorded as notes_error (#1151: it was dropped silently)
Idle sleep -> systemd-inhibit idle:sleep (Linux),
    SetThreadExecutionState (Windows) while recording
Tray -> Record meeting, Stop & transcribe, Copy last meeting transcript
    while Meetings is on
Quit while recording or transcribing -> audio kept; the transcript finishes at
    the next launch
Offer capsule can't open (Linux; GNOME on Wayland opens no interactive
    overlay there, only the HUD on XWayland, #1271)
    -> 2 s after the offer Rune reports the overlay unavailable -> logged
       "meeting recording offer could not show", and the window opens on
       Meetings saying so with Rune's reason; its Start recording records;
       while Labs › Call recording controls on GNOME is off, the note
       names it
    ├── Labs › Call recording controls on GNOME on (off by default, #1274),
    │   layer-shell missing, this user's Xwayland already running (checked at
    │   each show; never started) -> offer and recording capsules float on
    │   XWayland: override-redirect, clicks on their buttons, never keyboard
    │   focus; if Rune still can't open them, the pane path above
    │   // checks: linux/meeting_capsules.rs gating tests; not run on GNOME
    └── not observed on a real GNOME session; no automated check
Files -> Reveal files opens the recording folder (selected in Explorer,
    opened by xdg-open); Reveal Markdown additionally appears while the
    exported .md exists and selects it (Explorer gets `/select,"<path>"`,
    with the switch outside the quotes so a folder such as `Hex Meetings`
    stays one path) or opens the folder holding it (xdg-open); Delete moves
    to the freedesktop Trash or the Recycle Bin
```

The pane's Start recording, Stop & transcribe, Rename, Delete, Reveal, and
Summarize run in the window's own process there. Until
[#566](https://github.com/anomalyco/hex/issues/566) they went to the OS host,
which ignored meeting requests, so a deleted recording stayed listed and no
error showed. Check: `pane_requests_reach_the_window_s_own_meetings` in
[rune_ui/meetings.rs](../../src/rune_ui/meetings.rs); a Recycle Bin delete on
a real Windows PC has not been observed.

Not on Linux and Windows yet: Copy section from the tray and website names
for browser calls. (The meeting paste shortcut this list used to name was
dropped upstream in #2469 for every platform.) Upstream checked the PipeWire
monitor capture and pw-dump parsing by hand on Arch/niri before the merge;
the capture adapter has since changed upstream (one pw-record per output,
#1801) and that version has no hands-on record. In this fork Linux is compiled and unit-tested and Windows
is type-checked by cross compilation only, never run. Not verified: a recorded
call end to end on either OS, a meeting chunk sent to Azure, Windows
loopback and session detection on hardware.

## Sub-features

### Detect And Offer

```ts
Zoom / Teams / Slack huddle / FaceTime / WhatsApp / Discord / browser call uses the microphone
  (WhatsApp: net.whatsapp.WhatsApp, the older desktop.WhatsApp, WhatsApp.exe or
  WhatsApp.Root.exe on Windows, web.whatsapp.com in a browser; 20 s, as voice
  notes also hold the microphone; Gather: com.gather.GatherV2 and its helpers,
  com.gather.Gather, Gather.exe, app.v2.gather.town and app.gather.town; 20 s,
  as sitting in a space can hold it; Discord: com.hnc.Discord and its helpers,
  its Canary and PTB builds, Discord.exe, the Linux discord binary and Flatpak,
  #1283)
Signal / Telegram / WeChat / LINE / Webex / Element / Phone call, or a browser call on
  voice.google.com, messenger.com, teams.live.com, facetime.apple.com,
  web.groupme.com, or webex.com                 // always on since the 2026-12 merge (More call apps graduated)
  (Signal: org.whispersystems.signal-desktop; Telegram: ru.keepcoder.Telegram,
  com.tdesktop.Telegram, org.telegram.desktop; WeChat: com.tencent.xinWeChat;
  LINE: jp.naver.line.mac; Webex: com.webex.meetingmanager,
  com.cisco.webexmeetingsapp, Cisco-Systems.Spark (CiscoCollabHost.exe on
  Windows); Element: im.riot.app; Phone: com.apple.mobilephone;
  Signal, Telegram, WeChat, LINE, Element, Messenger, and GroupMe wait 20 s,
  as voice notes and clips also hold the microphone; Webex and Phone wait 2 s)
  -> CoreAudio input process -> canonical host app   // parent PID + bundle ID
  -> On the microphone for 2 s by the monotonic clock // meetings.detect
     │   Google Meet and Banshee (banshee.app) in a browser count as known
     │   services; a slow watcher loop never stretches the time
     └── Browser on a page that is not a known call site -> 20 s,
         so voice notes and dictation fields are not offered
  -> Provider = the website when known, else the app; the website's choice
     when it has one, else the app's (a browser's choice covers its other
     sites), else Ask
     ├── Never offer -> nothing shown; an earlier offer stays snoozed
     ├── Always record -> starts recording, no offer   // meetings.auto-record
     │   └── recording capsule says "Started automatically" for 10 s; with the
     │       indicator off, a "Recording automatically" capsule with Stop
     │       and ✕ (✕ only hides it; the recording goes on, in the menu bar)
     └── Ask -> Capsule below the menu bar, focus-free  // meetings.offer
         ├── Title: "Google Meet call detected", "Call on meet.jit.si",
         │   "Call in Brave Browser" (site unknown), or the meeting's name
         ├── Record -> Start recording
         ├── Not now -> Close
         ├── … -> "<provider>" · "Change anytime in Settings" (capsule widens)
         │   ├── Never offer -> saved, close
         │   ├── Always record -> saved, records this call too
         │   │   └── not offered for a browser on an unknown page
         │   └── Cancel
         └── 20 s timeout -> Close                     // never records on timeout
             └── unanswered -> the snooze ends the moment the call app leaves
                 the microphone, so a call joined after its pre-join screen is
                 offered again when it retakes it (#1267; check
                 `a_timed_out_offer_is_offered_again_when_the_call_retakes_the_microphone`;
                 not observed on a real Meet call)
  -> Same call is snoozed by key and app until off the microphone for 60 s,
     offered or recorded; stopping an automatic recording does not restart it
     └── Absence counts from the last time the call app was on the microphone,
         a gap included (sleep, Meetings off, a recording): an app that left
         the microphone during a recording is not snoozed for another minute
     ├── A call whose page names a meeting code (Google Meet's, from the
     │   address or a code-only tab title) is snoozed by that code: another
     │   code in the same browser is a new call and is offered or recorded;
     │   a `/meet/<code>` address (Arc opening a Calendar link) resolves to
     │   its code, and a page without a code still counts as the snoozed
     │   call (#1113)
     └── Stopped by hand -> the snooze ends once the call app has been off
         the microphone for 3 s (seen while transcribing too), so the next
         call in the same app is offered; a dismissed offer keeps the minute
         for a muted call dropping off mid-call. Checks:
         `a_different_meet_call_in_the_same_browser_is_not_snoozed_by_the_first`,
         `meet_prefixed_addresses_are_snoozed_by_their_own_codes`,
         `extracts_a_meet_code_from_a_meet_prefixed_address`,
         `a_stopped_call_s_app_is_snoozed_only_until_it_leaves_for_a_few_seconds`
  -> "Left the call" prompt after the call app is off the microphone for 3 s
  -> Times are wall-clock runs: observations more than 10 s apart (sleep, a
     stalled loop) start a stability run again instead of counting the gap
     └── A call off the microphone for at most 2 s (a missed check) keeps
         its run; a longer release starts it over

Choices persist as `meetings.providers` (`key`, `label`, `policy`:
`ask` / `always_record` / `never_offer`) in `settings.json`. Missing means Ask.
The older `meetings.never_offer` list reads as Never offer entries and is
rewritten as `providers` on the next load.
```

Call detection knows Brave, Chrome, Safari, Firefox, Edge, Arc
(`company.thebrowser.Browser`, foreground name `Arc`; its tab is read like
Brave's), and Vivaldi (`com.vivaldi.Vivaldi`; `vivaldi-bin` and friends on
Linux, `vivaldi.exe` on Windows). Arc was missing until #801, so its Meet
calls were never detected; Vivaldi was missing until #1105, so its calls
(Teams in a Vivaldi web app included) were never offered. Checks:
`a_google_meet_call_in_arc_records_after_about_two_seconds`,
`vivaldi_on_the_microphone_is_a_browser_call`. Not observed on a real
Vivaldi call.

Labs › More call apps (`labs.more_call_apps`, off by default; every OS with
Meetings) widens which calls detection recognizes. While on, Signal, Telegram,
WeChat, LINE, Webex, Element, and the Phone app are call apps: the Electron
apps' helpers fold to their parents, and Windows and Linux executables
(`signal`, `signal-desktop`, `telegram`, `telegram-desktop`, `wechat`,
`weixin`, `line`, `webex`, `ciscocollabhost`, `element`, `element-desktop`)
map to the same keys in [microphone_activity.rs](../../src/microphone_activity.rs).
The Webex app is `com.webex.meetingmanager`, `com.cisco.webexmeetingsapp`, or
Cisco's current `Cisco-Systems.Spark` bundle, and `CiscoCollabHost.exe` is its
Windows host. Signal, Telegram, WeChat, LINE, Element, Messenger, and GroupMe
keep WhatsApp's about-20 s threshold because voice notes and clips hold the
microphone too; Webex and Phone take the normal 2 s. On macOS, where Hex reads
the browser's page, pages on `voice.google.com` (Google Voice), `messenger.com`,
`teams.live.com` (the Teams source), `facetime.apple.com` (FaceTime), and
`web.groupme.com` are named, and any `webex.com` subdomain is Webex, with one
`webex.com` provider choice covering them all. Settings › Meetings › Detected
calls lists the seven apps, Google Voice, Messenger, and GroupMe only while
the lab is on (`app_settings::known_meeting_providers`). A Teams page gets its
own `teams.live.com` choice from an offer's "…", shown as "Teams (web)", and a
FaceTime page its own `facetime.apple.com` choice ("FaceTime (web)"); neither
follows the Teams or FaceTime app's choice. A Webex page's `webex.com` choice
is made the same way and covers every subdomain, so those three have no
always-listed row. Their Ask / Always record / Never offer choices work as the
existing services' do. Off,
offers are unchanged: a Signal or Telegram process is not a meeting app, and
those pages are unknown pages (a plain "Browser call" after 20 s). The
microphone app list in `hex meeting probe` and the logs still resolves and
merges these apps' helpers under the parent app, because canonicalization is
not gated; offers and Settings are. Phone calls are not verified on a real
call: Continuity call audio may be held by `com.apple.avconferenced` instead
of `com.apple.mobilephone`.
Checks: `more_call_apps_are_named_with_their_websites`,
`a_telegram_voice_note_is_not_offered_but_a_sustained_call_is`, and
`a_messenger_voice_clip_is_not_offered_but_a_sustained_call_is` in
[meeting/detection.rs](../../src/meeting/detection.rs);
`more_call_app_bundle_variants_and_executables_canonicalize` in
[microphone_activity.rs](../../src/microphone_activity.rs). Not observed: any
of these apps or websites on a real call, the Phone app's Continuity audio in
particular.

Chromium and Electron apps (Brave, Chrome, Edge, Arc, Slack, Teams) capture microphone
audio in sandboxed `audio.mojom.AudioService` utility processes (`*.helper`) that
do not register with `NSRunningApplication`; Zoom uses `us.zoom.CptHost`, Firefox
uses `org.mozilla.plugincontainer`, Safari uses `com.apple.WebKit.GPU` (`Safari
Graphics and Media`), and FaceTime uses `com.apple.avconferenced`.
[microphone_activity.rs](../../src/microphone_activity.rs) attributes each input
process to its canonical host app via parent PID lineage, CoreAudio's
`kAudioProcessPropertyBundleID`, and `NSRunningApplication`. When Brave uses the
microphone and is not snoozed, `ContextSnapshot::capture_for_meeting` in
[dictation/context.rs](../../src/dictation/context.rs) reads the active tab of Brave's front window,
even if Brave is behind another window. When that AppleScript read fails or
answers nothing (Automation not allowed, a failing script; #827, Arc), the
page comes from the browser process's focused web area through Accessibility
(`AXURL`), still behind another window; the first failure per browser is
logged as `could not read the browser tab`. The script names the tab through
the front window for each property instead of keeping it in a variable,
which Arc failed to resolve on every read (#1113; not yet observed against a
live Arc). Arc (and other Chromium browsers)
behind another app often exposes no web area either, so without a page the
browser's own focused window title is used: a tab titled `Meet - …` /
`Meet – …` counts as a Google Meet call on `meet.google.com` (2 s, Always
record applies); the landing page ("Google Meet") does not. Before this, a
Meet call in a background Arc without Automation was an unnamed browser call
(#827). Check:
`a_google_meet_call_in_arc_without_its_address_is_known_by_its_title`; not yet
observed against a live background Arc. Background tabs are not searched: a
call open in one says nothing about which tab holds the microphone, and a
voice note elsewhere would otherwise get a known service's 2 s threshold or
trigger Always record. (A call in a background tab is therefore judged by the
active tab's page, which is the unknown-page 20 s for a new site.) That query is
an AppleScript round trip, so the watcher starts it on its own
thread (at most one at a time) and reads the newest answer,
at most 5 s after it finished; a slow or timed-out query (the existing 2 s
limit) never holds up the loop. A browser that just started holding the
microphone is queried once a second for 30 s, enough to name the call before
the 20 s unknown-page threshold; after that it is queried every 30 s, and the
page remembered from the last answer names the call in between. Answers and
the remembered page are dropped
while Hex records, Meetings is off, the browser is snoozed for a call without
a meeting code, or no browser holds
the microphone; a query in flight at that moment is not repeated beside itself,
and its answer is discarded. When a browser's page is found for a run already
under way (the first pass had no answer yet), the run keeps counting, now
toward the known service's 2 s. When no answer names a page, the last page a browser showed while
it held the microphone names the call for 60 s (`BrowserPageMemory`), so the
site survives a failed query, Hex being in front, or the 30 s between slow
queries. Safari, Chrome, Firefox and
Edge expose no URL, so their calls are unnamed unless the foreground context
says otherwise. Banshee has no recognised room path, so any `banshee.app` page
counts; it is not in Settings' always-listed providers, but appears under
Detected calls once its choice is set from an offer's "…". Not observed: the
new tab query against a live Brave with a Banshee call (the script compiles, and
the thread and memory are unit-tested with fake queries); the Banshee URL shape
was not available, so the host rule is a guess at "any page".

On 2026-10-21 Brave opened the microphone for 3-6 s at a time on
problems.kitlangton.com (board voice notes) and each burst got a "Browser call
call detected" offer; that is what the 20 s browser threshold prevents.
A second Banshee call on 2026-10-26 got no offer in the 30 s before Kit started
recording by hand: the "about 20 s" threshold was 40 loop observations, and each
loop took about 0.9 s (500 ms sleep plus the browser inspection), so an unknown
browser page needed about 37 s. The thresholds are now clock time, and the
foreground context monitor no longer runs an AppleScript read every poll
(README's website-context section): it reads a scriptable browser's page when
the browser comes to the front and once a dictation capture is real (held past
its hold threshold, or at a finish that lands earlier, or at the control
command's start). The watcher's own queries (once a second for the first 30 s a
browser holds the microphone, then every 30 s) keep naming the call, so after
the first 30 s a tab change can take up to 30 s to be noticed.
Checks: `a_slow_loop_still_offers_an_unknown_browser_call_after_about_20_seconds`,
`a_slow_loop_still_ends_a_snooze_after_a_minute`,
`a_stalled_loop_does_not_count_the_gap_as_time_on_the_microphone`,
`banshee_is_offered_after_about_two_seconds`,
`the_site_is_resolved_while_hex_is_in_front`,
`a_page_seen_minutes_ago_no_longer_names_the_call`,
`a_remembered_page_belongs_to_its_browser_and_its_call`,
`finding_the_page_keeps_the_run_toward_the_known_threshold`,
`a_voice_note_on_another_site_is_not_a_banshee_call`,
`a_gap_with_the_app_absent_counts_as_absence`,
`a_recorded_call_that_left_the_microphone_is_not_snoozed_for_another_minute`,
`a_slow_tab_query_never_holds_up_the_loop`,
`a_reset_drops_the_answer_in_flight_without_starting_a_second_query`,
`an_answer_is_dated_by_when_its_query_finished`,
`tab_queries_back_off_after_the_first_thirty_seconds_and_reset`,
`a_cold_tab_query_then_its_answer_leads_to_a_banshee_offer` and
`a_snoozed_or_non_browser_application_is_not_queried` (meeting/watcher.rs),
`a_browser_voice_note_is_not_offered_but_a_sustained_browser_call_is`,
`offer_titles_name_the_service_site_or_browser_without_repeating_call`,
`choices_apply_to_the_site_when_known_and_the_app_otherwise`,
`always_record_starts_after_the_same_stability_time_as_an_offer`, and
`never_offer_and_snoozed_calls_never_start` in
[meeting/detection.rs](../../src/meeting/detection.rs);
`meeting_providers_ask_by_default_and_legacy_never_offer_entries_stay_never` in
[app_settings.rs](../../src/app_settings.rs); the capsule checks in
[meeting_capsules.rs](../../src/rune_ui/meeting_capsules.rs)
(`always_record_saves_the_choice_and_records_this_call`,
`never_offer_saves_the_choice_and_dismisses`,
`a_browser_on_an_unknown_page_cannot_be_set_to_always_record`,
`an_offer_names_the_call_without_asking_about_consent`,
`an_automatic_recording_says_so_in_the_open_panel_at_first`); and
`meetings_settings_save_and_ask_for_system_audio` (Linux pane tests). The
controller loop that turns `Detection::Record` into a recording has no
automated test; it shares the manual Record path.

Sources: [meeting/detection.rs](../../src/meeting/detection.rs),
[microphone_activity.rs](../../src/microphone_activity.rs),
[dictation/context.rs](../../src/dictation/context.rs), the controller in
[meeting/watcher.rs](../../src/meeting/watcher.rs) (which logs `INFO` when an
offer is triggered), and the offer capsule in
[meeting_capsules.rs](../../src/rune_ui/meeting_capsules.rs).
Checks: `resolves_unregistered_chromium_and_electron_audio_helpers_to_their_host_apps`,
`resolves_helper_bundle_ids_when_parent_lookup_is_unavailable`,
`attributes_safari_webkit_gpu_and_facetime_avconferenced_only_when_active`,
`canonical_bundle_matching_covers_supported_apps_and_variants`,
`classifies_helper_and_host_microphone_applications`,
`cleans_google_meet_titles_and_ignores_raw_meet_codes`,
`switching_tabs_during_a_snoozed_browser_call_does_not_re_offer`,
`parses_tab_url_and_title_output`,
`requires_stability_and_offers_once_per_session`,
`a_brief_microphone_release_does_not_re_offer_the_same_call`, and
`named_meetings_keep_their_title_and_app_calls_use_the_app`.
Observed (2026-10-19): live CoreAudio process inspection on Studio and a headless
Brave WebRTC `getUserMedia({audio: true})` reproduction on Pro confirmed
`com.brave.Browser.helper` and `com.tinyspeck.slackmacgap.helper` had
`NSRunningApplication == nil` before parent/bundle resolution and resolved to
`com.brave.Browser` and `com.tinyspeck.slackmacgap` afterward.

The capsules have no `--snap` scene. `HEX_CAPSULE_SNAPS=<folder> cargo test
--bin hex capsule_snapshots` renders the offer, its choices, the
calendar reminders, and the automatic-recording states in light and dark on a
Mac with a GPU.

### Calendar Reminders

```ts
Meetings > Settings > Calendar                       // meetings.calendar (macOS)
├── Connect calendar -> macOS full-access prompt, on this click only
│   ├── Granted -> meetings.calendar.connected = true; reminders on, 1 min lead
│   │   └── trusts the prompt's answer: macOS keeps reporting "not determined"
│   │       to the asking process until it relaunches
│   └── Denied / Restricted / write-only -> "Calendar access is off"
│       └── Open settings -> Privacy & Security › Calendars
└── Connected
    ├── Remind me before meetings -> on by default
    ├── Remind me -> At start / 1 / 2 / 5 min
    ├── Calendars -> All calendars, or "2 of 3 calendars"; each switched in the menu
    └── Next 3 meetings: title, "Today · 2:30 PM", provider icon when it has a call link

Meeting = not all-day, declined, free, or cancelled, AND has other attendees or a
          Zoom / Google Meet / Teams / Slack huddle / Webex link (URL, location, notes)

Lead time reached (or Mac wakes within 5 min of the start)   // meetings.reminder
  -> Reminder capsule, offer-capsule placement, focus-free
     ├── "Design sync" · "Starts in 1 min · Zoom"
     │   ├── Not now -> close; this call is not offered when detected
     │   ├── Join & record (only with a link) -> open the link, then record
     │   └── Record -> recording titled "Design sync" with its attendees
     └── Service set to Always record: "Starts in 1 min · Hex records automatically"
         ├── Don't record -> close; the detected call neither offers nor auto-records
         └── Join (only with a link) -> open the link; Always record starts on detection
  -> Closes 60 s after the start (at least 30 s after showing); withdrawn if the
     meeting is cancelled, moved, or reminders are turned off. One at a time: an
     overlapping meeting's reminder waits until this one is answered or closes.
     Waits while Hex records; a recording that starts closes it.
Detected call during a calendar meeting on the same service
  -> recording takes the calendar title and attendees
```

Settings persist as `meetings.calendar` (`connected`, `excluded_calendars`,
`remind`, `lead_minutes`) in `settings.json`; missing means not connected, so
files from older builds stay off. Every calendar is included unless excluded.
Hex never asks for calendar access at launch: only Connect calendar calls
`requestFullAccessToEvents` (`NSCalendarsFullAccessUsageDescription`). With
Meetings off there is no Calendar card, no EventKit read, and no reminder.

The controller thread reads EventKit (one bounded query, 48 hours ahead, at most
200 events) when the store's change notification bumps its counter or once a
minute by the wall clock, so a wake rereads; each loop is then a cheap
scheduler pass. Reminders key each occurrence by event ID and start, so a moved
meeting reminds again and each occurrence reminds once. Settings reads its own
snapshot on a reader thread while the window shows, rereading when the
settings, access, or (once connected) the store change, and every 30 s; the
window's thread never calls EventKit. No network, never on the audio or UI
thread. Recording from a reminder (or dismissing it) snoozes detected calls
from the link's service until the meeting ends; without a link it covers only
the next detected call, and only until 5 min after the start (or the end, if
sooner). The manifest's `calendar` field and the
Markdown's Attendees line carry the calendar title and attendees, and the notes
prompt gets them as context.

Checks: `meetings_need_other_people_or_a_call_link`,
`all_day_declined_free_and_cancelled_events_are_skipped`,
`excluded_calendars_are_left_out_and_meetings_sort_by_start`,
`call_links_are_found_in_the_url_location_or_notes`,
`other_links_and_lookalikes_are_not_calls`,
`a_link_after_a_bare_http_in_the_same_word_is_found`,
`the_url_field_wins_over_the_notes`,
`an_overlapping_meeting_waits_for_the_showing_reminder`,
`a_late_reminder_stays_up_at_least_half_a_minute`,
`a_reminder_shows_once_at_the_lead_time`, `at_start_reminds_when_the_meeting_begins`,
`waking_shortly_after_the_start_still_reminds_but_not_much_later`,
`a_showing_reminder_closes_when_its_meeting_is_cancelled_or_long_started`,
`a_moved_meeting_is_reminded_at_its_new_time`, `back_to_back_meetings_each_remind`,
`reminded_occurrences_are_forgotten_after_they_end`,
`turning_reminders_off_withdraws_the_showing_one`, and
`a_detected_call_belongs_to_the_current_meeting_on_its_service` in
[calendar.rs](../../src/calendar.rs);
`a_call_answered_from_its_calendar_reminder_is_not_offered_again` and
`a_reminder_without_a_call_link_covers_only_the_next_call` in
[meeting/detection.rs](../../src/meeting/detection.rs);
`no_reminder_shows_over_a_recording` and
`a_dismissed_reminder_without_a_link_snoozes_only_around_its_start` in
[meeting/watcher.rs](../../src/meeting/watcher.rs);
`calendar_reminders_stay_off_until_connected_and_survive_older_files` in
[app_settings.rs](../../src/app_settings.rs);
`a_calendar_meeting_gives_its_title_and_attendees_as_context` and
`markdown_lists_the_calendar_attendees`; the reminder capsule checks in
[meeting_capsules.rs](../../src/rune_ui/meeting_capsules.rs)
(`a_reminder_with_a_link_joins_and_records_on_one_click`,
`a_reminder_without_a_link_only_records`,
`dismissing_a_reminder_tells_the_controller`,
`an_always_record_reminder_says_so_and_never_offers_record`,
`the_reminder_counts_down_to_the_start`); and the Linux pane tests
`the_calendar_asks_for_access_only_when_connect_is_pressed`,
`a_connected_calendar_saves_reminders_and_lists_meetings`, and
`denied_calendar_access_links_to_privacy_settings`; the answer checks
`a_grant_is_full_access_even_while_the_status_is_stale` and
`a_refusal_is_a_denial_unless_the_request_failed` in
[calendar.rs](../../src/calendar.rs), and
`a_granted_calendar_is_saved_connected_and_stays_connected`,
`a_failed_save_shows_its_error`, `a_denied_calendar_is_not_saved_and_stays_blocked`,
and `a_failed_request_keeps_connect_and_shows_the_error` in
[macos_host.rs](../../src/rune_ui/macos_host.rs). Each step of Connect calendar
logs a `calendar:` line to `process.log`. Scenes:
`meetings-settings` (disconnected), `meetings-calendar`, and
`meetings-calendar-denied`.

Not yet observed: the EventKit bridge against a real calendar, the macOS
permission prompt, and a reminder on screen. The controller loop that turns a
reminder click into a recording has no automated test; it shares the manual
Record path. Sources: [calendar.rs](../../src/calendar.rs),
[calendar.swift](../../src/calendar.swift), `Reminders` in
[meeting/watcher.rs](../../src/meeting/watcher.rs), `CalendarFeed` in
[macos_host.rs](../../src/rune_ui/macos_host.rs), and
[platform_settings.rs](../../src/rune_ui/platform_settings.rs).

### Record

```ts
Record (offer, menu bar "Record Meeting", Meetings pane, or voice command)
  -> Title: named meeting OR "<App> call — 2:30 PM" OR "Meeting — 2:30 PM"
  -> system.wav + microphone.wav, owner-only, Application Support/meetings/<id>
  -> No idle sleep; no dictation mute or media pause // meetings.record
  -> Menu bar: record symbol + elapsed time
     ├── "Recording · <title> · 12:34" -> Meetings pane
     │   └── title follows the provisional title (see Titles And Summary)
     └── Stop & Transcribe
     (Idle menu bar: "Record Meeting"; "Copy Last Meeting Transcript" sits
      under Paste Last Dictation; there is no Meetings… item, Settings… opens
      the same window)
  -> Floating recording indicator (when Show recording indicator is on) // meetings.indicator
     ├── Rune interactive overlay: a non-activating panel that never becomes key
     ├── Only the drawn pill takes the pointer (OverlayInput::Regions, the
     │   pill `.hit()`); the window is as wide as the open pill, and clicks
     │   in its transparent rest reach the app beneath (#1305; not observed
     │   on a real Mac)
     ├── Windows: each capsule's window is only as wide as the drawn pill,
     │   so the area around it stays clickable (not verified on a real
     │   Windows machine)
     ├── In the saved recording_indicator_corner
     ├── Compact: pulsing red dot · title · mm:ss, plus "+N" when turns wait
     ├── Hover -> widens toward the screen with the actions below; pointer
     │   leaving -> eases back to compact (a held press keeps it open)
     ├── Drag -> follows the pointer; release -> snaps to the corner nearest
     │   its centre and saves recording_indicator_corner (window settings too)
     ├── Copy agent prompt -> instructions telling a coding agent which
     │   `hex meetings` commands read this meeting, live or finished
     ├── Copy transcript -> the in-call transcript so far as speaker-turn
     │   Markdown, disabled until there is text
     │   └── Both copy what the capsule has already received
     │       (TranscriptReader), once a second on the ticker thread,
     │       never on the main thread; no audio is transcribed for a copy
     │       (the copy-through-the-click machinery was removed upstream
     │       in the 2026-12 merge, with Copy new)
     ├── Open -> activates Hex, then opens the active meeting in the Meetings pane
     └── Stop -> Stop & Transcribe
  -> Settings window may stay closed

Detected app leaves the microphone for about 3 s     // meetings.call-ended
  -> "Zoom left the call" capsule: Keep recording / Stop & transcribe
  -> No timeout; nothing stops automatically

Panel capsule drag (no longer a lab: Movable meeting capsules graduated
  upstream in the 2026-12 merge; #1093) // meetings.panel-drag
  The panel capsules: offer, reminder, left the call, Meeting transcript
  ready, Recording automatically
  -> Each opens in the saved recording_indicator_corner (read as it shows)
     ├── Drag its body -> follows the pointer; release -> snaps to the corner
     │   nearest its centre (by its own width) and saves it, so the recording
     │   capsule moves there too; a throw glides it toward the corner it
     │   heads for
     ├── Press on a button -> the button, as before
     └── Escape mid-drag -> back where it was, nothing saved
  Checks: a_released_panel_snaps_by_its_own_size,
  each_corner_places_the_panel_at_its_edges (rune_ui/meeting_capsules.rs);
  not observed on a real Mac. Every panel
  capsule takes the pointer only on its body, never the window's margin
  around it (#1305); a click on the body outside its buttons still stops
  there

Stop when the call ends (permanent Meetings setting since the 2026-12
  merge, graduated out of Labs; off by default; #835) // meetings.auto-stop
  Only a recording Hex started on its own (Always record); manual, offered,
  and calendar recordings are never stopped — unless Labs › Stop every call
  recording when the call ends is on (new with the merge), which stops any of
  them 30 s after its call app leaves the microphone the same way (a
  by-hand recording watches the one call app holding the microphone when it
  starts)
  -> The call app counts as present while it holds the microphone OR any of
     its Core Audio processes plays output (WhatsApp keeps the microphone
     while muted; its output stays open until hang-up)
  -> Both off for about 3 s -> capsule says "Hex stops recording in 30 s
     unless you keep recording."
     ├── App back on the microphone or output within 30 s -> nothing stops
     ├── Keep recording -> nothing stops for this absence; leaving again re-arms
     ├── Stop & transcribe -> stops now
     └── 30 s pass -> Stop & Transcribe, as the menu bar's; logged
         "meeting recording stopped automatically after its call ended"
  -> Off -> exactly as above: microphone only, nothing stops
  Since the 2026-12 merge the switch is a sibling row of the Call recording
  radios in Meetings settings (calls.rs), not a Labs card.
```

### Import Audio Or Video

```ts
Meetings > Import audio or video… (every OS; a normal feature)  // meetings.import
├── Or drop a file on the recordings list; or hex import <file> (docs/cli.md)
├── Only while no recording runs or starts
│   ├── While an import runs the button stays visible; another choice is
│   │   refused (Audio could not be imported) until it finishes
│   └── Meetings off -> no pane; the watcher and hex import refuse it too
├── Any file hex transcribe reads: WAV, MP3, AAC, M4A, MP4, MOV, AIFF, CAF,
│   FLAC, OGG, Opus, WebM, or MKV (transcription/pieces: Symphonia, WAV
│   through Hound; decoded piece by piece, no whole file in memory)
│   ├── A codec it can't decode (AC-3, E-AC-3, DTS, …) -> refused, naming the
│   │   codec when Symphonia knows it ("an unrecognized codec" for AC-3)
│   └── No audio track (a silent screen recording) -> refused
├── New owner-only Application Support/meetings/<created_ms>-<pid> folder,
│   active.lock held
│   ├── import.pending written under the lock before decode; removed only
│   │   once final.pending is on disk
│   ├── system.wav = the decoded audio (16 kHz mono float, owner-only);
│   │   microphone.wav = an empty 16 kHz track
│   ├── manifest: Transcribing, title = file name, samples/sample_rate/
│   │   duration/created_at/ended_at, retention_applies, imported: true,
│   │   source_media { path, kind: audio | video, duration_ms }: the
│   │   original is referenced, never copied
│   └── final.pending, then the same final pass a recording uses: diarized
│       (#speakers), transcript.ndjson + transcript.md, words.ndjson, the
│       user Markdown export, the finished event, and Complete
├── Voices: Speaker 1, Speaker 2, … in every printer; there is no You
│   (an import has no microphone); without diarization the turns say Speaker
├── Notes/summary follow exactly as after a recording (the meetings Summaries
│   setting; Apple Intelligence or OpenCode)
├── A request while recording or importing is refused; the failure shows in
│   Meetings as Audio could not be imported
└── Quitting mid-import
    ├── Before final.pending -> a normal quit stops decoding between pieces
    │   and removes the folder; a crash or a quit past the 5 s drain leaves
    │   import.pending and no manifest, and the next launch's sweep removes
    │   that folder once its lock is free
    ├── After final.pending -> next launch finishes it (the pending-finals
    │   thread), exactly like a recording Hex quit during
    └── During the final pass -> Interrupted with final.pending kept, so the
        next launch finishes it
```

Sources: [meeting/import.rs](../../src/meeting/import.rs),
[meeting/watcher/import.rs](../../src/meeting/watcher/import.rs),
`import_plan` in [control/meetings.rs](../../src/control/meetings.rs).
Checks: `audio_and_video_files_decode_to_the_16_khz_track` (MP4/AAC,
MKV/H.264+AAC, WebM/VP8+Opus, WebM/Opus, M4A, MP3 fixtures in
`tests/fixtures/media`, owner-only output) and
`a_codec_hex_can_t_decode_is_refused_by_name` (AC-3, and an MP4 with no
audio). Until 2026-12 this was Labs › Import audio on macOS only, decoded by
AVFoundation; that bridge is gone. Proof limits: the native picker and the
drop are not exercised headlessly, and quitting at each mid-import moment is
reasoned from the shared cleanup scope and `final.pending` rather than
observed. An import is transcribed like a stopped recording: its audio is
sent to Azure for the diarized pass ([Speakers](#speakers)), and it is
refused without an API key.

Observed 2026-12-03 on macOS against the real Azure resource: a 69 s MP4
(H.264 + AAC, three `say` voices) imported through the debug `hex meeting
import` in 5.5 s with three voices told apart and every line right; the
debug `hex meeting subtitle-video` then wrote `Team sync.subtitled.mp4` with
a mov_text track tagged `eng`, and `hex transcribe call.mp4 --vtt` / `--embed`
did the same without a meeting record. The pane's Import, drop, and Add
subtitles to video were not driven in a window, and `hex import` was not run
against a running app.

Capture sources of a recording ([Record](#record)):

```ts
Capture sources (meeting/capture.rs)                // meetings.capture
├── Microphone -> dictation's input (saved device, else System default) via cpal, resampled to 16 kHz
│   ├── Detected call app (macOS 14+) -> the input that app records from, by
│   │   device UID, ahead of the saved device and the default (#1086)
│   │   ├── App switches input mid-call -> followed within 1 s, same track
│   │   ├── App reports no input (muted) -> keeps the one it followed
│   │   └── Not reported, not listed, Hex Microphone, or won't open -> as below
│   │      // a_meeting_follows_the_input_its_call_app_records_from,
│   │      // a_meeting_finds_the_input_its_call_uses_by_uid; unverified on a real call
│   ├── System default changes, the Settings microphone changes, or a missing
│   │   saved device returns, mid-meeting
│   │   -> New input opens before the old drops; same track, no retry gap
│   │      // macOS only (meetings are macOS); a failed open keeps the old input
│   ├── Saved device listed but would not open -> System default stands in
│   │   -> tried again after 1, 2, 4, 8, 16, 30, 30, 30 s, then only on a change
│   └── Stream delivers only exact zeros for 3 s (#1518)
│       -> checked only while the call app records from the same input, by
│          device UID, looked at once a second; a manual recording never
│          reopens or warns, and neither does an app that reports no input
│       -> a gated or noise-suppressed microphone the call app also uses
│          still counts as held, so it can trigger the reopens and warning
│       -> Reopened like a failed source, at most twice in one recording,
│          the budget shared by every reopened stream
│       ├── Still silent -> keep recording; the capsule says
│       │   "Microphone is silent · 12:34" and the menu bar "Microphone is
│       │   silent"; manifest.microphone.warning is written as soon as it is
│       │   raised, so a crash keeps it
│       ├── Nonzero audio returns -> the live warning clears, including in a
│       │   stream reopened after a supervisor restart; the persisted warning
│       │   stays
│       ├── The call app leaves the input -> no further reopens or warnings;
│       │   a live warning stays until nonzero audio returns
│       ├── Another episode after audio returns -> warns again, never reopens
│       └── Finished meeting -> its panel says the microphone was silent for
│           part of the call; the manifest means "silent at some point", not
│           the last moment
│          // checks: a_silence_budget_is_shared_across_reopened_streams,
│          // audible_audio_clears_a_warning_a_reopened_stream_inherited,
│          // a_microphone_the_call_app_does_not_hold_is_never_reopened_or_warned,
│          // a_sticky_warning_survives_its_live_one_clearing,
│          // a_dropped_warning_update_is_not_committed_and_is_retried,
│          // only_an_input_the_call_app_reports_counts_as_held;
│          // not verified on a live device or call app
└── System audio -> Core Audio process tap (global, excluding Hex) on a private
    aggregate device; no display dependency
    └── Tap not authorized + Screen Recording granted -> ScreenCaptureKit fallback

A source fails (display sleep ends SCStream, device unplugged, tap stalls 3 s)
  -> Only that source stops; the other keeps recording
  -> Retried every 0.5-5 s until it reopens or the meeting stops
  -> Resumes into the same track; silence fills the gap (>= 1 s) on the
     shared capture clock, recorded in the manifest as track `gaps`
  -> Rolling transcription restarts that source after the gap; the padded WAV
     keeps the final pass on the same timeline
```

Starting a recording no longer opens the Settings window; failures still do.
A failure shows "Meeting could not be recorded." above the recordings until
its close button dismisses it ([#562](https://github.com/anomalyco/hex/issues/562);
check `a_meeting_recording_error_can_be_dismissed`).
Checks: `call_end_is_reported_once_per_sustained_absence`,
`an_ended_call_stops_after_the_grace_unless_it_comes_back_or_is_kept` in
[meeting/detection.rs](../../src/meeting/detection.rs),
`only_automatic_recordings_stop_when_the_call_ends_and_only_with_the_lab_on` and
`keep_recording_disarms_a_pending_automatic_stop` in
[meeting/watcher.rs](../../src/meeting/watcher.rs),
`an_automatic_stop_says_so_and_keep_recording_cancels_it` in
[meeting_capsules.rs](../../src/rune_ui/meeting_capsules.rs) (auto-stop; not
yet observed on a real Mac: the output read
`microphone_activity::application_running_output` against a live WhatsApp
call, a muted call, and Zoom or Teams helpers),
`meeting_menu_offers_one_action_per_state` in
[macos_rune/status_item.rs](../../src/macos_rune/status_item.rs), and
`mid_meeting_capture_loss_proceeds_to_transcription_when_audio_was_recorded`,
`writer_fills_a_capture_gap_with_silence_and_records_it`,
`a_source_that_resumes_after_an_outage_is_padded_back_onto_the_timeline`, and
`a_meeting_manifest_round_trips_a_microphone_warning_and_old_ones_have_none` in
[meeting/tests.rs](../../src/meeting/tests.rs);
`a_meeting_follows_the_input_its_call_app_records_from`,
`a_microphone_that_would_not_open_is_tried_a_bounded_number_of_times`, and
`only_an_input_the_call_app_reports_counts_as_held` in
[meeting/capture.rs](../../src/meeting/capture.rs); and
`a_silence_budget_is_shared_across_reopened_streams`,
`audible_audio_clears_a_warning_a_reopened_stream_inherited`,
`a_microphone_the_call_app_does_not_hold_is_never_reopened_or_warned`,
`a_sticky_warning_survives_its_live_one_clearing`,
`a_dropped_warning_update_is_not_committed_and_is_retried`,
`a_warning_is_written_to_the_manifest_as_soon_as_it_is_raised`, and
`a_device_switch_restarts_the_zero_count_without_clearing_the_warning` in
[meeting/warning.rs](../../src/meeting/warning.rs). Upstream, the recording
and ready capsule buttons were clicked on a real Mac on 2026-10-22 (capsule
code unchanged here); no automated test covers them. In this fork the
menu-bar Record Meeting and Stop & Transcribe items, the API-key check at
Record, and the transcript a Stop produces are unverified on macOS (not
compiled). The digital
silence watch is not verified on a live device or call app that holds the
microphone with voice processing.

The capsules are Rune overlays in [meeting_capsules.rs](../../src/rune_ui/meeting_capsules.rs):
interactive, non-activating `NSPanel`s at status level on every Space,
fed by the controller events the menu-bar pump receives
([macos_rune.rs](../../src/macos_rune.rs)). The offer (20 s), "left the
call", ready (15 s, Copy / Reveal / ✕, notes refresh) and a recording capsule
(title, elapsed time, Copy agent prompt, Copy transcript, Open, Stop, in
the configured corner, compact until hovered, dragged between corners) are
ported. The copies are checked by
`the_recording_capsule_copies_the_in_call_transcript`, and rendered by
`capsule_snapshots` (`recording-empty`, `-live`, `-transcribing`, `-copied`,
`-open`, `-left`); they have not been clicked on a real Mac. Hover and the corner snap
are checked by `the_recording_capsule_rests_compact_and_opens_under_the_pointer`,
`dragging_the_recording_capsule_moves_it_and_snaps_to_a_corner`, and
`a_released_capsule_snaps_to_the_corner_nearest_its_centre`; neither has been
tried with a real pointer. A "Never offer" or "Always record" choice is saved and
also written into the window's live settings. Upstream, on 2026-10-22, a signed build on a MacBook Pro
showed the recording capsule (Open opened the meeting while it kept
recording; Stop ended it) and the ready capsule (Copy copied the
Markdown); the transcript behind them did not come from a cloud service. Before that day's fix the recording capsule never appeared: it
closed and reopened in one overlay batch, and the hide ran last. The offer,
"left the call", "…" choices, and automatic-recording capsules remain unseen
on screen. The ready and automatic-recording capsules' ✕ (#996) is checked by
`dismissing_an_automatic_recording_never_stops_it` (the ready capsule's ✕
has no test of its own in the merged tree), and drawn by
`panel_goldens` (`meeting-capsule-ready-*`, `-auto-started-*`); it has not
been clicked on a real Mac.

### New With The 2026-12 Merge

Upstream added these meeting features in the merge; all are unit-tested at
most, none observed in this fork:

```ts
Labs › Delete transcript lines (transcript-edits, EVERY)   // meetings.transcript-edits
  -> Select lines in a saved meeting transcript and delete them; summaries,
     copies, and the Markdown file use what is left (meeting/edit.rs)
Labs › Mute the microphone while recording (meeting-microphone-mute, macOS)
  -> The call's audio keeps recording and transcribing; the microphone's
     packets stay in place as silence until unmute (menu bar Mute meeting)
Labs › Indicator on any display (meeting-indicator-display, macOS+Windows)
  -> Drag the recording indicator onto another display and it stays there,
     in the corner nearest where it was let go
Labs › Choose meeting audio (meeting-audio-source, EVERY)
  -> Record one app or one output device instead of all computer audio
     (labs.meeting_audio_source_choice); a chosen source that is not playing
     records silence until it returns
Labs › Hide meeting timer in menu bar (hide-meeting-menu-bar-timer, macOS)
  -> Only the recording icon, no elapsed time beside it; the menu still
     shows the elapsed time
Labs › Upcoming meetings in menu bar (calendar-menu, macOS; needs a
     connected calendar) -> the menu lists the next calendar meetings;
     choosing one with a call link opens it (the click starts no recording);
     Labs › Select all calendars picks which calendars count
Labs › Meeting radar (meeting-radar, macOS, developer builds) // meetings.radar
  -> Mute the call's playback to your ears from the recording indicator
     while Hex keeps recording and transcribing, and show a quiet alert card
     when remote speakers mention watched names or topics
     (labs.meeting_radar_terms)
Copy agent prompt (recording and ready capsules, no lab) // meetings.copy-live
  -> Copies instructions telling a coding agent which `hex meetings`
     commands read this meeting, so the agent pulls the transcript itself
```

### Transcribe

Every chunk below that reaches speech level is uploaded to Azure
(MAI-Transcribe-2.5, [what is sent](transcription.md#what-is-sent-where)), from the
system track (the other participants) and the microphone track alike. Nothing
is transcribed on this computer, and a meeting cannot be transcribed without
a network connection and an API key.

```ts
While recording                                      // meetings.rolling
  -> Each track -> one-second blocks -> bounded queue (about 10 minutes)
  -> 16 kHz streaming resampler -> chunker + echo envelope
     ├── First pause after 6 s (pause segmenter; never under 3 s) -> boundary
     ├── No pause by 10 s -> hard cut; next chunk repeats its last 2 s
     │   (so a chunk is at most 12 s of audio, and those 2 s are sent twice)
     └── Silent chunk (no 20 ms frame ≥ -60 dB) -> skipped, no request
  -> Each chunk is one batch request (mai_transcribe, word times), sent on the
     dictation engine's thread, only while dictation is idle; meetings never
     open a live session
     ├── No 20 ms frame above -55 dBFS (MINIMUM_SPEECH_DB, DC removed)
     │   -> not sent: empty transcript; coverage still advances
     ├── A dictation request or live session came first -> retried once idle
     ├── Language -> the one dictation uses when the chunk is sent
     │   (transcription.md#language)
     ├── Leave out filler words -> applied, as to every batch request
     │   (transcription.md#transcript-settings)
     └── Phrase list -> the shared vocabulary, only with Labs › Vocabulary
         biasing on (transcription.md#vocabulary-as-a-phrase-list)
  -> Timed words joined word by word at a shared word near each overlap's middle
     -> sentences (punctuation or a 600 ms pause)
  -> transcript.rolling.ndjson: per-track coverage line, then entries
     ├── Only settled sentences: wholly before the next seam, so a later chunk
     │   never rewrites or retracts a published line
     ├── You entries publish only once the system track is transcribed past them,
     │   or once system capture is over 5 s behind the microphone (stalled)
     ├── Capture gap -> the track restarts after the gap; nothing is dropped
     ├── Backlog over 120 s of audio -> oldest chunks skipped, track marked
     │   incomplete; rebuilt from its WAV after Stop
     └── A chunk's request fails (after its one retry when the failure may
         pass; transcription.md#retry-and-failures) -> that track's in-call
         transcript stops and its queued chunks are dropped
         -> transcript.rolling.error.txt -> "Live transcript unavailable."
            with the reason; Stop sends the track again from its WAV
  -> Every in-call view reads it: Meetings pane, `hex meetings show`, MCP,
     provisional titles (TranscriptReader)

Copy transcript / Copy agent prompt while recording     // meetings.copy-live
  -> Copies what the rolling snapshot already holds: no audio is transcribed
     for a copy, nothing is sent, nothing waits on the engine. (Upstream
     removed the copy-through-the-click machinery in the 2026-12 merge: a
     copy no longer transcribes audio that is not yet in a chunk, so the
     in-call copy can trail speech by one chunk like every other view.)
  -> After Stop, or in another process: the in-call or final transcript

Stop & Transcribe
  -> Flush tails -> finish pending chunks
  -> The rolling transcript stays shown (You / Them) while the final pass runs
  -> The diarized pass (#speakers): each track's whole WAV -> Azure with
     diarization and word times, on its own HTTPS agent, never the engine
     ├── Answered -> voices numbered, echo suppression, words.ndjson
     ├── Fails (no key or endpoint, network, quota, a refused request) ->
     │   the chunked pass below, You / Them; diarization: failed { error }
     └── Hex quits -> final.pending; the windows already answered are kept
  -> Chunked pass (only after a failed diarized pass): any track that fell
     behind or failed -> stream its WAV in 1 s blocks, sending every chunk of
     that track again
     └── A chunk's request fails -> the final pass stops -> meeting Failed
         with the error; the WAVs and the rolling draft stay in its folder;
         nothing sends it again (debug builds: `hex meeting transcribe <id>`)
  -> Join on one timeline -> Echo suppression -> Final publication

Hex quits while recording                           // meetings.quit
  -> Capture stops; WAVs and manifest finalized; no chunk request starts
  -> Interrupted with its rolling draft + final.pending beside the manifest
Hex quits during Stop & Transcribe's final pass (#1284)
  -> Same: Interrupted + final.pending, never Failed with "Hex is quitting"
  -> Next launch, Meetings on, no recording, once the dictation engine is up
     (or 30 s without one) -> full-WAV final pass -> Complete + Markdown + notes
     (the diarized windows saved before the quit are read back, not sent)
     ├── Quit again or no API key -> stays pending for a later launch
     └── Other failure -> stays Interrupted with the error and its draft;
         final.pending is removed
```

Quitting gives its workers 5 s before `_exit`, and the final pass of a long
meeting can take longer.
Sources: `record`, `finish_pending`, and `require_api_key` in
[meeting.rs](../../src/meeting.rs), `finish_transcription` in
[meeting/finish.rs](../../src/meeting/finish.rs), `PendingFinals` in
[meeting/watcher.rs](../../src/meeting/watcher.rs). Check:
`quitting_mid_meeting_loads_no_model_and_finishes_in_time` (while quitting,
no transcriber is made and no error file is written). No repeatable
driver quits a real recording and relaunches. The API-key refusals, the
Failed outcome of a final pass, and a pending pass left for a later launch
have no test.

Design choice: chunks are background jobs on the dictation transcription engine
(`TranscriptionEngine::background`), the one thread that sends every request
([transcription/engine.rs](../../src/transcription/engine.rs)), so a meeting
chunk never starts ahead of a dictation. Before each chunk the
meeting waits (up to 20 s per chunk, `DICTATION_WAIT`) while
`transcription::engine::dictation_busy()` reports
a capture (macOS: from the shortcut press until its clip is submitted) or a
dictation stream or finish on the engine; the engine thread checks again
before running the job. A
job never interrupts a live session: one that arrives during a session, or after
a newer dictation request was sent, is turned away and retried 250 ms later,
once dictation is idle. A chunk request already sent is not aborted: a
dictation finished meanwhile waits on the engine thread until that request
answers or fails, and one attempt may take up to 30 s plus the chunk's length
before it times out ([retry](transcription.md#retry-and-failures)). How long
dictation waits behind meeting chunks in practice is unmeasured. The job runs
at utility QoS on the engine thread (macOS), which returns to user-interactive
afterwards. A process without the engine (the debug CLI) makes its own
transcriber and sends its chunks itself.

Seams: the two chunks are spliced at a word both heard within 300 ms of the
middle of the overlap (the same word's timing can shift between chunks);
without one, words starting before the middle belong to the earlier chunk.
Repeated words (two to twelve) at the join are removed, and Stop publishes the
words still waiting on a seam. Joining
words rather than sentences keeps a sentence that runs across a hard cut whole.
MAI's word times at these seams are unobserved: the seam checks use
synthetic words.

Speechless chunks: speech models invent text for silence and noise, and
Azure bills every second it is sent. Two level checks keep such chunks
on this computer; there is no voice-activity model. A chunk with no 20 ms
frame at -60 dB or above (`SILENT_DB`) is skipped by the rolling worker and
the copy path, and a chunk whose every full 20 ms frame stays at or below
-55 dBFS with its DC offset removed (`MINIMUM_SPEECH_DB`,
`below_speech_level` in
[transcription/pause_segmenter.rs](../../src/transcription/pause_segmenter.rs))
becomes an empty transcript without a request in rolling transcription, the
Stop & Transcribe WAV pass, and `meeting echo`; coverage still advances. Any
louder chunk is sent whole, its pauses, room noise, and keyboard noise
included, and billed like speech. Invented text inside a chunk that is sent
is not addressed. Slow chunks (over 5 s from request to answer) are logged as
`rolling meeting chunk was slow`.

Cost: unmeasured. A recording sends up to two tracks, each hard-cut overlap
twice, and a track rebuilt after Stop a second time, each billed by Azure
([cost and privacy](transcription.md#cost-and-privacy)). In-call text trails
speech by one chunk (3 to 12 s), its request's round trip, and its settling;
none of this has run against the real service.

### Speakers

After Stop the meeting's audio is sent a second time: each track's whole WAV
goes to MAI-Transcribe-2.5 with diarization and word times, so a meeting
costs about twice its chunked transcription
([cost and privacy](transcription.md#cost-and-privacy)). These requests go out
on an HTTPS agent of their own, never through the dictation engine: one can
upload and answer for minutes. Each window waits while dictation is busy and
runs at background priority; a dictation meanwhile is sent on its own
connection.

```ts
Final pass, per track with speech                    // meetings.diarize
├── Up to 110 min -> one request; longer -> 110-min windows overlapping 2 min
│   ├── a window without speech (-55 dBFS) is not sent
│   ├── each answer saved owner-only as diarize-<track>-<n>.json; a pass cut
│   │   short reads them back instead of sending again; removed once published
│   └── speakers matched across an overlap by shared speech (at least 2 s and
│       half of what the later voice said there); a voice silent through an
│       overlap is a new speaker after it (MAI numbers voices per request)
├── Calendar meeting -> its attendee count bounds the computer's voices
│   (maxSpeakers 2–35) and their names join the phrase list
├── Lines: one per sentence, never across two voices
├── Echo suppression as for any transcript; a voice left with no lines (the
│   call heard through the microphone) is dropped
├── Microphone: its voice with the most speech is You; any other is numbered
├── Voices numbered across both tracks by when each first speaks -> manifest
│   speakers [{ id, source, name?, is_you, suggested? }], diarization: done
└── words.ndjson (owner-only): the final transcript's words, for subtitles
Pane while it runs -> "Identifying speakers" status, the rolling transcript
Imported audio -> one track: Speaker 1, Speaker 2, … with no You
```

```ts
Detail card -> Speakers (diarized meetings)           // meetings.speakers
├── each voice: its label and talk time (summed line spans), ⋯ menu
│   ├── Rename… -> a name field; the calendar's attendees not yet used as
│   │   names offered beneath; empty clears the name
│   └── This is me -> that voice is You, no other
├── a name the notes writer suggests -> "Karen?" beside the voice; applied
│   only on click (meeting/name_suggestions.rs)
├── names and You are stored in the manifest; transcript.md and the
│   Markdown copy are rewritten (the copy only while it still matches
│   export_sha256, so an edited copy stays)
└── Diarization failed and the audio is still kept -> "Speakers could not be
    told apart." with the error, and Identify speakers: diarizes the kept WAVs
    again, rebuilding the transcript (lines deleted since come back); a second
    failure keeps the transcript and records the error
```

Every printer asks the meeting's labels (`Labels` in
[meeting/entry.rs](../../src/meeting/entry.rs)): the pane, the Markdown copy,
`transcript.md`, subtitles, `hex meetings show|search`, MCP, and the notes and
chapter prompts. The notes pass sees the numbered or named voices, and after
it the writer is asked, in a second call, which numbered voices the transcript
names ("Speaker 3: Karen"); only a name given to one voice is kept, as a
suggestion. Turns merge only within one voice.

Sources: [meeting/transcript/diarized.rs](../../src/meeting/transcript/diarized.rs),
[transcription/mai/long_audio.rs](../../src/transcription/mai/long_audio.rs),
[meeting/speakers.rs](../../src/meeting/speakers.rs),
[rune_ui/meetings/speakers.rs](../../src/rune_ui/meetings/speakers.rs). Checks:
`the_microphone_s_most_talkative_voice_is_you_and_voices_count_from_first_words`,
`a_voice_the_microphone_only_heard_from_the_call_is_dropped`,
`a_pass_cut_short_resumes_without_sending_answered_tracks_again`,
`without_azure_the_final_pass_falls_back_to_the_chunked_transcript`
(diarized/tests.rs), `windows_overlap_and_each_voice_keeps_its_number_across_them`,
`a_voice_silent_through_an_overlap_is_new_rather_than_someone_else`,
`a_pass_cut_short_resumes_from_the_windows_it_saved` (long_audio/tests.rs),
`naming_a_voice_and_moving_you_rewrite_what_prints_them` (speakers.rs), and
the name-suggestion parser tests; scenes `meetings-speakers`,
`meetings-speakers-naming`, `meetings-speakers-failed`.

Observed 2026-12-03 on macOS against the real Azure resource: a 69 s
synthetic call (three `say` voices on the system track, a fourth on the
microphone) diarized in 4.2 s for both tracks through `hex meeting transcribe`;
every line went to the right voice, the microphone voice became You, and the
notes pass (Apple Intelligence) suggested the one voice addressed by name.
No real call has been recorded and diarized, windows past 110 minutes have
only run against fakes, and Identify speakers has not run against Azure.

### Echo Suppression

```ts
Call on speakers -> the microphone hears the remote side tens of ms later
Each microphone segment                              // meetings.echo
├── Signal (meeting/echo): 20 ms energy of both tracks on one timeline
│   ├── Lag (-300..+600 ms) and coupling from envelope correlation over ±60 s,
│   │   cached per 10 s block once its audio is complete
│   │   └── Correlation < 0.2 (headphones) -> every sound is local
│   ├── Bleed gain = 35th percentile of mic − delayed system, before or after
│   └── Frame is local when mic > predicted bleed (decaying reverb) + 9 dB
│       ├── ≥ 50% local -> Local -> kept, even with matching words (double-talk)
│       ├── ≤ 20% local and no 0.5 s of local sound within 1 s -> Bleed -> dropped
│       └── otherwise   -> decided by words
└── Words: ≥ 60% match Them speech within ±1.5 s (60% edit similarity) -> echo

Rolling and final: segments are sentences, grouped into utterances
└── An echo utterance keeps its sentences of 3+ words that the signal shows local
Applied in: rolling snapshot (so every in-call view) and the final transcript
```

Dropped counts are saved as `echo_suppressed_utterances` in the manifest.

The word test and the sentence grouping read the words and word times
MAI returns for each chunk; the signal test reads only the two tracks'
audio. The thresholds were tuned upstream on transcripts that did not come
from Azure and have not been measured with MAI's ([Gaps](#gaps)).

Acoustic echo cancellation (Voice Processing IO) was evaluated, not adopted:
it replaces ScreenCaptureKit's raw microphone with an AVAudioEngine/VPIO input,
ducks other audio, moves Bluetooth headsets to the call profile, adds gain and
noise processing to the transcribed track, runs beside the call app's own voice
processor, and loses ScreenCaptureKit's shared clock. See ROADMAP.md.

Sources: [meeting/transcript.rs](../../src/meeting/transcript.rs),
[meeting/echo.rs](../../src/meeting/echo.rs),
`StreamingResampler` in [dictation.rs](../../src/dictation.rs). Echo checks:
`speaker_bleed_is_classified_as_bleed`, `talking_over_the_remote_side_is_local`,
`speech_during_remote_silence_is_local`, `headphones_make_every_microphone_sound_local`,
`late_muffled_bleed_is_bleed_and_speech_over_it_is_local`,
`a_short_phrase_inside_a_long_bleed_segment_is_not_bleed`,
`the_signal_overrides_word_matching_both_ways`,
`synthetic_speaker_bleed_is_dropped_and_double_talk_kept`,
`a_local_sentence_inside_an_echo_utterance_is_kept`,
`microphone_entries_wait_until_the_system_track_covers_them`, and
`timed_words_become_sentences_at_punctuation_and_pauses` (synthetic signals).
Other checks:
`continuous_speech_is_hard_cut_with_overlap_and_covers_every_sample`,
`chunks_end_at_the_first_pause_after_the_target_length`,
`short_recordings_become_one_chunk_and_silence_tails_are_dropped`,
`overlapping_chunks_join_at_the_middle_of_the_overlap`, `seam_drops_repeated_words`,
`speechless_chunks_skip_the_model_and_still_advance_coverage`,
`a_speechless_chunk_skips_the_shared_model`,
`a_speechless_chunk_after_an_overlap_keeps_earlier_entries`,
`a_sentence_across_a_hard_cut_keeps_every_word`,
`rolling_publishes_only_entries_a_later_seam_cannot_replace`,
`a_capture_gap_restarts_the_track_after_it_instead_of_dropping_it`,
`a_backlog_skips_the_oldest_audio_and_marks_the_track_for_rebuilding`,
(the copy-through-the-click checks upstream removed with the machinery),
`silent_chunks_are_not_transcribed`,
`speaker_echo_of_remote_speech_is_dropped`, `word_level_echo_is_dropped_as_one_utterance`,
`distinct_or_distant_local_speech_is_kept`,
`discontinuous_packets_are_placed_on_the_timeline`, and
`streaming_resampler_matches_whole_buffer_conversion`. They use synthetic audio
and transcripts from fake transcribers, never a request to Azure or real
speaker echo.

### Save And Reuse

```ts
Final publication                                   // meetings.output
├── Internal: transcript.ndjson + transcript.md (atomic, owner-only)
└── Markdown copy -> <folder>/<YYYY-MM-DD HHMM> <title>.md
    ├── Title, date, duration, app, You / Them turns
    ├── Never overwrites; adds " (2)"
    ├── Descriptive meeting file names on (Meetings settings, off by default; a permanent row since the 2026-12 merge) ->
    │   applying notes, refining chapters, or a rename renames it in place to
    │   the new title, keeping the date and time prefix; a taken name adds
    │   " (2)" without overwriting (manifest export_path follows; Reveal,
    │   Trash, and retention read it)
    ├── Separate notes file on (Meetings settings, off by default; a permanent row since the 2026-12 merge) -> exports
    │   <stem>.transcript.md, then writes <stem>.notes.md beside it when the
    │   notes are applied; the chosen stem is free of both files, a taken
    │   pair adds " (2)" to both, and notes_export_path/notes_export_sha256
    │   follow
    └── Failure -> Meeting still Complete; "Markdown not saved: …"

Transcript ready capsule (15 s) -> Copy (Markdown or speaker turns fallback) / Reveal / ✕ closes
    // Reveal on Windows selects the exported Markdown in Explorer; only the
    // explorer_select argument unit test checks it, not observed on a real
    // Windows machine
Meetings pane -> Copy icon on a completed row's hover, the card's Copy
    transcript icon, Reveal files (opens the recording folder), and Reveal
    Markdown (selects the exported .md) while the export exists
Menu bar (idle) -> Copy Last Meeting Transcript
(The meeting paste shortcut is gone: upstream dropped Option-Control-V in
#2469, and the paste-cursor machinery in `meeting/delta.rs` went with the
copy-through-the-click removal in the 2026-12 merge; `delta.rs` now only
renders the Markdown document for a manifest.)
```

### Meetings Pane

```ts
Header: Start recording (the pane's one Primary button) / red dot, elapsed
        time, and Stop & transcribe (Secondary), grouped at the right
List (on the title's edge, no divider; grouped Today / Yesterday / date)
├── Search meetings (title, app, notes, final transcript) above the rows
└── Row: title (generated when present), time on the right; meta line
    "Recording · Zoom" / "Failed · 2 min" / "Zoom · 38 min" (red while
    recording or failed); no hover fill; a completed row shows a Copy
    icon in the time's place on hover (pointer only; "Copied" as a check)
Detail (a raised card beside the list)
├── Title, status chip (not when Ready), date · time · duration · app
├── Ghost icons top right: Copy transcript, Rename (finished only), "…" menu
│   └── Copy summary (stays open to show "Copied"), Reveal Markdown (Finder
│       selects the exported .md, when there is one), Reveal files (opens
│       the recording folder), Summarize / Regenerate summary ("Summarizing…"
│       disabled while running), separator, Delete… (finished meetings only
│       for the last three)
├── Errors at the top of the scroll area
├── Summary: one paragraph, at most two sentences
├── Chapters (when present): start, name, line, and a Copy section icon
└── Transcript: stacked turns, no bubbles; "You" in text colour, "Them"
    faint, each with its clock; merged turns; 30 s+ pause lines;
    "Listening…" while recording
Empty: "No meetings yet." with a one-line hint; "No meetings match." while
searching

Rename -> inline field; Enter or Save          // meetings.rename
  -> manifest title; Markdown heading only while it reads the old title
  -> file name unchanged by default; with Descriptive meeting file
     names on (a permanent Meetings settings row since the 2026-12 merge)
     it follows a changed title only when the heading did too,
     keeping the date and time prefix
  -> empty title refused
Delete… (overflow menu) -> "Trash recording & Markdown" (or "Trash recording")
  / Cancel, under the title in place of the icons until answered
  -> exported Markdown, then its tracked notes file, then
     Application Support/meetings/<id>, to the Trash
  -> refused while recording, transcribing, or writing notes   // meetings.delete
```

Choice: Delete trashes the Markdown copy too, since it holds the transcript;
a separate notes file Hex tracks goes with it, and all stay recoverable from
the Trash. Sources:
[rune_ui/meetings.rs](../../src/rune_ui/meetings.rs), the requests in
[rune_ui/macos_host.rs](../../src/rune_ui/macos_host.rs), and `RevealTarget` /
`trash` / `rename` in [meeting.rs](../../src/meeting.rs). Checks:
`deleting_trashes_the_markdown_then_the_recording_and_refuses_while_recording`,
`deleting_trashes_a_tracked_notes_file_after_the_transcript`,
`renaming_updates_the_manifest_and_an_unedited_markdown_heading`,
`a_rename_follows_the_title_when_descriptive_file_names_are_on`,
`a_rename_without_descriptive_names_still_retitles_the_notes_file`,
`notes_rename_the_export_only_with_descriptive_file_names`,
`retitling_replaces_only_a_matching_first_heading`,
`the_exported_markdown_is_the_reveal_target_only_while_it_exists`,
`explorer_selects_the_meeting_file_with_the_switch_outside_the_quotes`, and the
Rune pane tests `meetings_select_search_and_copy_a_transcript`,
`meetings_rename_from_the_title_field`,
`deleting_a_meeting_takes_the_menu_then_a_confirmation`,
`the_overflow_menu_copies_the_summary_and_asks_for_new_notes`, and
`reveal_markdown_asks_for_the_exported_file_and_reveal_files_for_the_recording`.

Scenes: `meetings`, `meetings-recording`, `meetings-actions`,
`meetings-delete`, `meetings-rename`, `meetings-failed`, `meetings-empty`.

Checks: `markdown_lists_metadata_and_labeled_turns` and
`export_never_overwrites_and_uses_safe_names`; the rename helper in
[meeting/export_name.rs](../../src/meeting/export_name.rs) is covered by
`the_file_name_follows_the_title_and_keeps_the_date_and_time`,
`a_taken_name_gets_the_next_number_without_overwriting`,
`a_missing_or_unchanged_name_renames_nothing`, and
`the_lab_gate_off_leaves_the_file_alone`.

### Retention

Meeting data is a liability, so new meetings are kept 24 hours by default.

```ts
Meetings › Settings -> Keep meetings: 24 hours / 7 days / 30 days / Forever
│   `meetings.retention` day|week|month|forever, or none (unchosen)
├── Unchosen (default) -> meetings recorded since the default began
│   (manifest `retention_applies`) are kept 24 hours; older ones stay
│   until the user chooses (the `meeting-retention-default` migration
│   unsets the `forever` that #604 saved as its default)
└── Chosen -> applies to every finished meeting, older ones included
Each finished card -> "Deleted after 24 hours" (or 7 days, 30 days)
Meeting controller, Meetings on or off           // meetings.retention
├── At launch, hourly, and soon after the setting changes
├── Age from ended_at_ms, else created_at_ms; older than its retention
│   -> the recording folder (audio, transcripts, notes and summary, live
│      drafts) to the Trash, never removed outright
│   -> the exported Markdown and a tracked notes file STAY: since the
│      2026-12 merge they are the person's copies and expiry never moves
│      them (only Delete does, explicitly); `export_sha256` tracking
│      remains for rename/notes rewriting, not for expiry
├── Skips recording, transcribing, writing-notes, and final.pending
│   meetings; a later pass retries them
└── Nothing expires while Hex is not running
Queries (`hex meetings`, `hex mcp`, the pane) -> leave out expired meetings
    at once, before a pass moves them; a process that never loaded settings
    reads `meetings.retention` from settings.json without writing it
```

Keep audio (`meetings.audio_retention`; every OS with Meetings) — a
permanent Meetings settings row since the 2026-12 merge, when Labs › Expire
meeting audio separately graduated out of the labs registry — adds a
separate window for the WAVs:

```ts
Meetings › Settings -> Keep audio, right under Keep meetings
│   Same as meetings / 24 hours / 7 days / 30 days / Forever
│   `meetings.audio_retention` day|week|month|forever, or omitted
│   ├── Same as meetings (default) -> audio follows `meetings.retention`
│   └── Chosen -> only that window applies to the WAVs; at or beyond Keep
│       meetings it has no effect, since the whole meeting expires first
Meeting controller, an audio retention chosen       // meetings.audio-retention
├── Runs after the whole-meeting pass, at launch, hourly, and soon after
│   either retention changes
├── Only a Complete meeting (final transcript published) with no
│   final.pending, no recorder lock, and no notes being written
│   -> system.wav and microphone.wav move to the Trash (never `rm`);
│      the transcript, rolling drafts, notes, summary, and exported
│      Markdown stay; the manifest records `audio_removed_at_ms`
├── Interrupted, failed, starting, recording, transcribing, and pending
│   meetings keep their audio; a later pass retries them
├── Forever or omitted -> nothing moves
└── Nothing expires while Hex is not running
Audio gone -> the meeting still lists, opens, searches, exports, and copies
    its text; transcribing it again (debug `hex meeting transcribe` or
    `hex meeting echo`) fails saying its audio was deleted, without
    changing the meeting's status
```

Sources: `retention_for`, `expired`, `expire`, `trash_expired`,
`audio_expired`, `expire_audio`, and `trash_audio_tracks` in
[meeting/retention.rs](../../src/meeting/retention.rs), `MeetingExpiry` in
[meeting/watcher.rs](../../src/meeting/watcher.rs), `Library::scan` in
[meeting/query.rs](../../src/meeting/query.rs), `meeting_audio_retention` in
[app_settings/meetings.rs](../../src/app_settings/meetings.rs), the rows in
[rune_ui/platform_settings.rs](../../src/rune_ui/platform_settings.rs).
Checks: `retention_expires_meetings_by_when_they_ended_and_skips_active_ones`,
`until_one_is_chosen_only_meetings_recorded_since_the_default_expire`,
`expiry_moves_only_the_recording_folder_never_the_exported_copies`,
`hex_rewriting_its_markdown_keeps_it_hexs_and_a_user_edit_does_not`,
`separate_audio_expiry_covers_only_finished_meetings_older_than_it`,
`audio_expiry_moves_only_the_wavs_and_records_it`, and
`audio_expiry_leaves_unfinished_pending_locked_or_annotated_meetings`;
(the row and its window are permanent settings surface now; the lab-gate checks are gone), and
`an_unreadable_setting_keeps_its_default_and_the_rest_loads` in
[app_settings.rs](../../src/app_settings.rs). No live run of an expiry pass
against a real Trash has been observed.

### Titles And Summary (Apple Intelligence)

Notes are written from transcript text that Azure produced
([Transcribe](#transcribe)); "on this Mac" below describes only who writes the
title and summary.

```ts
While recording, setting on, model available           // meetings.title.provisional
  -> meeting-title thread, utility QoS; checks the transcript every 10 s
     (rolling chunks, echo-filtered)
  -> ≥ 90 s of speech (or ≥ 600 words; ≥ 60 words either way)
     -> waits (≤30 s) while dictation is busy
     -> ONE title-only call over the transcript so far (≤5,000 chars, 30 s timeout)
  -> Recorder stores provisional_title in the manifest
     -> menu bar "Recording · <title>", Meetings pane list and detail
  -> Refreshed once when speech reaches 10 minutes; a failure retries a minute
     later; at most 3 calls per meeting; Stop discards a call in flight
  -> The exported Markdown file name and heading use it when it arrived first;
     a later final notes title renames the file only with Descriptive
     meeting file names on

Final publication complete                               // meetings.notes
  -> meeting-notes thread, utility QoS; waits (≤30 s) while dictation is busy
  -> ONE call over a bounded excerpt, no map-reduce
     ├── "Names and terms that may appear: …" (≤30 vocabulary terms, read at
     │   each generation, Regenerate included) ahead of the calendar context;
     │   its length comes out of the budget. (Always on since the 2026-12
     │   merge: Labs › Vocabulary in meeting notes graduated upstream; #1154)
     ├── Lines "[mm:ss] You|Them: text" (long turns split at 600 chars)
     ├── Whole transcript when it fits; otherwise opening 30 %, up to six
     │   evenly spaced middle passages, ending 20 %, "[…]" between them
     ├── Budget = min(12,000 chars, (context − 1,000 tokens) × 3 chars)
     └── Context exceeded -> retried once with half the excerpt
  -> 90 s total deadline; the call ≤60 s
  -> Manifest: notes { title ≤8 words, summary ≤2 sentences / 400 chars,
     excerpt_chars, transcript_chars, written_by }
     └── written_by: {"writer": "apple_intelligence"} or {"writer": "opencode",
         "model": "provider/model"} (no model when OpenCode's default answered);
         absent on notes written before #1125
  -> Markdown copy, same file name by default, atomic replace
     ├── Descriptive meeting file names on (Meetings settings, off by default; a permanent row since the 2026-12 merge) -> after
     │   the block is written, the file is renamed to the final title,
     │   keeping its date and time prefix; a taken name adds " (2)"
     ├── Heading -> final title, only while it still reads Hex's last title
     ├── <!-- hex:notes --> ## Summary (one paragraph) above ## Transcript
     │   └── Footer names the writer: "Written on this Mac by Apple
     │       Intelligence", "Written by <provider/model> through OpenCode", or,
     │       for older notes without written_by, no writer at all (#1125;
     │       check: the_notes_footer_names_the_writer_that_wrote_them)
     ├── Separate notes file on (Meetings settings, off by default; a permanent row since the 2026-12 merge) -> <base>.notes.md
     │   beside the transcript: title, date, duration, app, a relative
     │   percent-encoded transcript link (its text Markdown-escaped), summary,
     │   chapters, and its own footer saying the transcript has the details;
     │   rewritten only while its SHA-256 is still Hex's copy, never recreated
     │   once deleted
     ├── Text outside the block is preserved; changed mid-write -> not written
     └── Missing file -> manifest only
  -> Failure / timeout -> notes_error; Markdown untouched; recording stays Complete
  -> OpenCode without a chosen model: the ranked models are cached per service;
     any one failing drops the cache (the next call reads OpenCode's catalog
     again), and all failing asks OpenCode's own default model, so a list read
     while OpenCode was still loading no longer fails every call until a
     restart (#1123; check: stale_ranked_models_fall_back_to_the_default_model)

Unavailable (not eligible / Apple Intelligence off / model not ready / macOS < 26)
  -> Settings row says why; nothing runs
Meetings pane -> title in list and detail; Summary paragraph above the transcript;
  "Summarize" / "Regenerate summary" / "Summarizing…" in the overflow menu
Transcript ready capsule -> "Ready · <title>" once a provisional or final title
  exists; subtitle "Summarizing with Apple Intelligence…", then the summary
```

Title rule: the shown title is the user's title unless it is still the default
`<App> call — 2:30 PM` / `Meeting — 2:30 PM`; then the final notes title, else
the provisional title, else the default. Named or renamed meetings keep their
name. By default the exported file keeps its name when the title changes, so
links, open editors, and Reveal keep working. With Descriptive meeting
file names on (Meetings settings, off by default), applying notes, refining chapters that change
the title, or renaming the meeting renames the file in place to
`<YYYY-MM-DD HHMM> <new title>.md`, keeping the original date and time prefix;
its own file is never a collision, a taken name gets `" (2)"`, no copy is made,
and Reveal, Trash, and retention follow the manifest's new `export_path`. A
failed rename leaves the old path and never fails the notes or the rename. If
Hex stops between the file rename and the manifest write, the manifest keeps
the old path: Reveal falls back to the recording folder and the Markdown stays
in the folder untouched. With Separate notes file on, the export is
`<stem>.transcript.md` and its notes are `<stem>.notes.md`; export chooses a
stem free of both, a descriptive rename moves the pair together (keeping a
`.transcript` suffix) and rolls the transcript back if its notes file cannot
move, and an unedited tracked notes file is re-rendered so its heading and
transcript link follow notes, a rename, or chapter retitles
([meeting/notes_file.rs](../../src/meeting/notes_file.rs)). The transcript
keeps its own `<!-- hex:notes -->` summary block and footer throughout. A notes
file the user deletes stops being tracked and is never written back, even by a
later regeneration.

Action items and decisions are gone: other agents read the transcript for
details (MCP). Older manifests still decode: a list summary is joined into one
paragraph, and action items, decisions, and chunk counts are ignored (and
dropped when that manifest is next written). Their Markdown copies keep their
old notes block until regenerated.

Sources: [meeting/notes.rs](../../src/meeting/notes.rs),
[apple_intelligence.rs](../../src/apple_intelligence.rs), and the
FoundationModels bridge [apple_intelligence.swift](../../src/apple_intelligence.swift)
(`GeneratedNotes` title + summary, `GeneratedTitle` title only), weak-linked from
[build.rs](../../build.rs); the recorder loop in `record` in
[meeting.rs](../../src/meeting.rs). Checks in `meeting::notes::tests` (fake
model): `a_short_transcript_is_sent_whole_in_one_call`,
`long_meetings_are_excerpted_from_the_opening_middle_and_ending`,
`context_overflow_halves_the_excerpt_once_and_failures_stop`,
`vocabulary_terms_lead_the_notes_prompt_and_share_its_budget`,
`titles_are_requested_after_the_opening_then_once_at_ten_minutes`,
`provisional_titles_use_the_title_prompt_over_the_transcript_so_far`,
`generated_and_provisional_titles_replace_only_default_titles`,
`older_notes_with_points_action_items_and_decisions_still_read`,
`notes_are_inserted_above_the_transcript_and_regenerate_idempotently`, and
`user_edits_outside_the_notes_block_are_preserved`; menu text in
`meeting_menu_offers_one_action_per_state`. The recorder thread, manifest write,
and menu/pane refresh during a real recording are unexercised.

Real model (debug CLI): `hex meeting summarize <file.md> [--excerpt-chars N]`
times the provisional title at the point a recording would ask for it, then the
final title and summary, without saving; `hex meeting summarize <id>` writes
them like Regenerate.

Observed (2026-10-15, Mac Studio M2 Max, macOS 27.0.1, context 8,192 tokens,
debug build) on a synthetic 50-minute, 7,700-word transcript (206 turns,
46,000 chars):

```ts
Provisional title at 01:41 (261 words, 101 s of speech)  0.7 s (1.0 s first call)
Final title + summary, one call, 11,151-char excerpt     3.4–3.5 s (3 runs)
  └── budget 9,000 -> 2.6–3.4 s; 18,000 -> 5.7 s
Before: map-reduce over 8 chunks, 9 calls, 51-minute call  96 s
```

### Live Chapters (Labs)

A [Labs](labs.md) toggle, off by default: Live chapters
(`labs.live_chapters`, read when a recording starts). Off, nothing below starts, and meetings behave as without it.

```ts
Recording starts, toggle on                           // meetings.chapters.live
  -> meeting-chapters thread, utility QoS; checks the rolling transcript every 5 s
     (nothing read while Apple Intelligence is unavailable or titles are off)
  -> ≥ 3 min of new meeting time and ≥ 40 new words -> waits (≤30 s) for dictation
  -> ONE call over only the new lines (≤3,600 chars, newest kept, "[…]" before)
     ├── Prompt: vocabulary terms (≤30, always included since the 2026-12 merge) -> new lines ->
     │   "Current chapter: X"
     └── Answer: a 2–5 word name, one line, and "same topic or not"
  -> Rust decides, not the model's flag alone
     ├── First name -> chapter 1 at 00:00
     ├── Name sharing > half its words with this chapter's last 3 names, or any
     │   word when the model says "same" -> stays (clears a pending departure)
     ├── Otherwise a departure; it opens a chapter, dated at its window's first
     │   line, only when the next pass departs too and the current chapter has
     │   lasted ≥ 90 s. A second departure naming yet another topic waits for
     │   its own confirmation
     └── Refused passage -> counted as read; failure -> retry after 1, 2 … 5 min
  -> Recorder stores chapters in the manifest -> title, menu bar, pane
Stop
  -> A departure still waiting for its second pass opens (≥ 90 s rule applies)
  -> A pass finishing after Stop is discarded
After final publication, inside the notes thread       // meetings.chapters.refine
  -> One call per boundary, all within 30 s: lines (not merged turns) within
     3 min of the live boundary, "Chapter before/after: name (line)"
  -> Model lists the L numbers about the chapter after; Rust moves the boundary
     to the split that disagrees with the fewest labels, only if the labels
     cover at least half the lines after the live boundary and the new start
     stays after the previous chapter's
  -> chapters_refined = true; a failed call keeps its boundary
  -> Each call first waits (≤30 s) for dictation; a stop or quit ends the pass
     with nothing saved, so the next notes run redoes it
Copy section (pane, per chapter; menu bar "Copy Section" while recording;
`hex meetings show --chapter N`)
  -> "## <name>\n\n<line>\n\n" + the transcript lines that start inside the
     chapter, joined into turns only within it (one shared function)
```

Titles: with Live chapters on, the manifest records `title_source` (`default`,
`call`, `calendar`, `user`); off, it is written only to a manifest that already
has it or has chapters. Unless it is `user`, the shown title is the base title
plus up to three of the longest chapters in meeting order, once there are two:
"Team sync: image storage, motion lint, chat app name" (≤100 chars; a name that
would pass that is left out). While recording, the last chapter runs until now.
A title the user typed, including a rename while recording or transcribing, is
never extended. Manifests without the field read as `user` when their title is
not the default. A boundary pass that changes the title also renames the
exported Markdown with Descriptive meeting file names on, under the
same date and time prefix and collision rules as notes.

Read surfaces: `hex meetings chapters <id> [--json]`, `hex meetings show <id>
--chapter N`, a `## Chapters` list in `show`, `chapters` in `show --json`
(JSON stays version 1), and MCP `get_chapters`.

Sources: [meeting/chapters.rs](../../src/meeting/chapters.rs) (worker, decisions,
boundary pass, title), `GeneratedChapter` / `GeneratedChapterLines` in
[apple_intelligence.swift](../../src/apple_intelligence.swift), the record loop
and `TitleSource` in [meeting.rs](../../src/meeting.rs). Checks in
`meeting::chapters::tests` (fake model): pass plan and back-off, first chapter,
two-passes-away, minimum length, name overlap and the model's flag, refusals,
prompt order, pass window, confirming on another topic, Stop opening a waiting
departure, the boundary pass (one call per boundary, unsupported answers kept,
partial failures, a stopped pass saving nothing), title building and the
recording title, section Markdown, and the worker;
`meeting::tests::chapters_extend_every_title_but_one_the_user_typed`;
`copy_section_matches_the_menu_bar_and_the_cli` (macOS host: pane, menu bar,
and CLI give the same section when one speaker's turn crosses a boundary);
`copy_section_copies_one_chapter` (Linux-only Rune tests). The menu bar
submenu, the recorder writing chapters during a real recording, and the
`meetings-chapters` scene on a Mac screen are unexercised.

Real model (debug CLI): `hex meeting chapters <file.md>` runs the live passes
as a recording would, then the boundary pass, without saving.

Observed (2026-10-23, Mac mini, debug build) on a synthetic 15-minute, three
topic transcript (true changes at 05:32 and 11:02), 5 runs: passes 1.0–2.4 s;
boundary pass 1.8–3.4 s (2–3 calls, ~1,500 prompt chars each). All runs found
all three topics; 2 of 5 added a spurious "cdn cache headers" chapter at 03:42.
The second change landed at 11:02 in 3 runs and one line late (11:24) in 2; the
first at 05:32 in 2 runs and stayed at the live 06:38 in 3. The model's
same-topic flag was close to random ("same" for unrelated names, "new" for the
current one), which is why Rust's name overlap decides.

### Agent Access (MCP)

The release CLI also supports `hex meetings list`, `show <id|latest>` (with
`--from`/`--to` offsets or `--chapter N`), `chapters <id>`, and `search <query>`
through this query layer. See the [transcript CLI map](transcript-cli.md)
and [versioned JSON contract](../transcript-cli.md).

```ts
hex mcp [--meetings-dir <path>]                     // meetings.mcp; release builds
├── MCP over stdio; independent of the Meetings opt-in (read-only)
├── Dispatches before process logging, the instance lock, GUI, and permissions
│   └── Safe beside the running app; logs only to stderr (HEX_MCP_LOG)
├── Default folder: Application Support/hex/meetings (hex on older builds)
│   └── --meetings-dir -> any mirrored copy (rsync of that folder)
├── A copy named hex-meetings-mcp -> always `hex mcp` with the same flags
│   (no subcommand never falls back to listening)
└── Tools (all readOnlyHint)
    ├── list_meetings(since?, until?, query?, limit?, include_in_progress?)
    │   └── id · title (generated when present) · ISO start · mm:ss · status ·
    │       transcript kind · participants "You, Them (<app>)" · notes yes/no
    ├── search_transcripts(query, since?, until?, meeting_id?, limit?, fuzzy?)
    │   └── per-meeting counts + ranked passages: id, title, speaker,
    │       mm:ss @ ISO time, snippet with **matches**, before/after lines
    ├── get_transcript(meeting_id, start?, end?, speaker?, max_chars?, cursor?)
    │   ├── merged turns "[mm:ss · HH:MM:SS] Speaker 2: …" + next_cursor
    │   │   (You / Them before or without diarization); speaker = you, them,
    │   │   all, a name, or speaker-N; a voice the meeting lacks is refused
    │   │   naming the ones it has (meeting/query/speaker.rs)
    │   └── start/end, or the same as from/to (own schema fields; not both):
    │       entries overlapping the range; a start not before the end (an
    │       omitted start is 0) or past the meeting's end is an error
    ├── get_meeting_notes(meeting_id)
    │   └── stored title + two-sentence summary + "read the transcript for
    │       details, decisions, and action items", or an explicit
    │       "No Apple Intelligence notes are stored" + get_transcript hint
    └── get_chapters(meeting_id)                      // Labs
        └── "N. mm:ss–mm:ss · name" + line each, whether boundaries were
            corrected, a get_transcript start/end hint; or "No chapters are
            stored" ("No chapters yet" while recording); never generates any
Resources: hex-meeting://<id> -> Markdown (metadata, notes, transcript)
```

Read-only: the server opens files for reading only, never writes,
repairs, or recovers anything in the meetings folder (unlike `meeting::list`,
which persists recovered statuses), creates no index or cache on disk,
transcribes nothing, and makes no network request. It never reads the exported Markdown in
`~/Documents`, so SSH sessions need no Documents access. The server hands
transcripts only to its MCP client's transport (stdio, or SSH); the audio
behind them went to Azure when the meeting was transcribed.

Concurrency: a recorder holds `active.lock`; the server probes it with a
read-only, non-blocking shared `flock` and releases it immediately. Held ->
`recording (in progress)` with the rolling transcript (echo-filtered), labeled
provisional. Not held ->
the app's recovery rules apply without writing: published `transcript.ndjson`
is final, an unfinished draft is `interrupted`. Stale lock files from finished
recordings read as not held. A mirrored copy (`--meetings-dir`) carries no
lock, so a meeting still recording on its source computer appears
`interrupted` with its rolling transcript so far. Unreadable
manifests are listed as skipped folders; unreadable NDJSON lines are skipped and
counted; an unterminated last line is treated as a write in progress.

Search: in-memory, rebuilt per meeting when its files' sizes or times change.
Passages are same-speaker runs of up to 60 words (3 s turn gap) plus one per
stored notes block. Text is NFKD-folded (case and diacritics), tokenized, and
lightly stemmed (`scheduled`/`scheduling` -> `schedul`). BM25 (k1 1.2, b 0.75)
over expanded terms: exact 1.0, prefix 0.5, edit distance 1 (2 from 8 letters)
0.35, Soundex 0.2 for 3-5 letter words (`Dacks` -> `Dax`); partial-term
coverage weighted the same way, and adjacent-term bonuses. Passages matching
every term exactly rank above all others. Edit and Soundex fallbacks apply only
to a term with fewer than three exact passages, and skip words in more than
0.5% of the passages searched (at least five) unless the term has no exact hit
and the word is exactly one edit away. This keeps `made`, `blog`, `Bob`, and
`believe` out of a `media`/`blob` search once those words appear exactly in
three passages, while a typo of a rare word still finds it. A term's match in a
passage is its exact stem when present, then the best score, kind, and
alphabetically first stem, so ties are deterministic. `"Quoted words"` are
required exact (stemmed) phrases; `fuzzy: false` keeps only exact stems.
`hex history --search` shares this ranker, counting an entry's raw and final
text as one document.

Semantic search is not shipped. Full-text with stemming and fuzzy matching
answered the real queries below.

Sources: [meeting/query.rs](../../src/meeting/query.rs) (`meeting::query`,
queries and rendering) and [meeting/mcp.rs](../../src/meeting/mcp.rs) (`rmcp`
3.5 adapter); `run_mcp` in [main.rs](../../src/main.rs). Checks (synthetic
fixtures in `tests/fixtures/meetings` and `tests/fixtures/meetings-ranking`):
`meeting::query::tests::*` (listing and skipped folders, filters, misspelling
tolerance and ranking, stemming, accents, required phrases, context, drafts,
cursor paging, notes, held lock, `queries_never_write_to_the_meetings_folder`,
time and strict offset parsing, offset ranges on final, rolling, and
in-progress transcripts (including the "so far" error),
`exact_stems_outrank_loose_matches_to_common_words`,
`passages_matching_every_term_exactly_rank_first`,
`an_all_exact_passage_outranks_a_higher_scoring_partial_one`,
`a_term_found_in_fewer_passages_still_reaches_its_neighbours`,
`a_misspelled_rare_word_still_finds_its_passage`, and
`spelling_fallbacks_need_rare_terms_and_uncommon_candidates`) and
`tests/meetings_mcp.rs` (initialize with protocol 2025-06-18, tools/list with
schemas (including `from`/`to`) and read-only annotations, tools/call including
`from`/`to` ranges beside null `start`/`end` and their errors, resources/read,
stdout carries only JSON-RPC, no Application Support state created).

Observed (2026-10-23, Mac Studio, debug build, live meetings folder, read-only):
`hex meetings search "images database blob storage media"` dropped from 315 to
140 matching passages, with no fuzzy-only hit in the top 25 (before: four,
through `blog`, `blow`, `believe`, `made`, and `motto`); the top hit remains the
in-progress meeting's 115:02 passage, and 6 of the top 10 fall in its
113:03–120:43 storage discussion. `show <id> --from 113:03 --to 120:43` returned
that section's 168 rolling entries as Markdown and JSON.

Observed (2026-10-15, Mac Studio, release build, read-only copy of the Pro's 8
meetings without WAVs): first launch of a freshly signed binary 440 ms to
`initialize` (Gatekeeper), then 8 ms; `list_meetings` 4-7 ms cold; searches
0.5-1.2 ms; a 51-minute `get_transcript` 0.5 ms; `resources/read` 0.6 ms.

Granola import: see [granola-import.md](../plans/granola-import.md).

## Gaps

- **The 2026-12 upstream merge is unverified:** the full test suite is still
  being fixed, goldens need regeneration on Linux, and nothing in this file
  was runtime-tested after the merge. The graduated labs above (More call
  apps, Follow live transcript, movable capsules, subtitle export, meeting
  finished event, notes vocabulary, Keep audio, Stop when the call ends,
  descriptive file names, separate notes file) and the merged-in features
  (transcript edits, microphone mute, indicator display, meeting audio
  source, radar, calendar menu, copy agent prompt, per-output Linux capture)
  are verified only by unit tests so far.
- No meeting chunk was ever sent to Azure. Chunk transcription against
  the real service, its round trip, what a meeting costs, MAI's word times
  at chunk seams and in echo suppression, and how long a dictation waits
  behind a chunk request are all unmeasured. macOS: not compiled; Windows:
  type-checked by cross compilation only; Linux: compiled and unit-tested
  with fake transcribers.
- A chunk request that fails during Stop & Transcribe's final pass fails the
  whole pass: the meeting ends Failed with its WAVs and rolling draft, and
  release builds have no action that sends it again.
- No executed end-to-end recording with a real call, Screen Recording grant, or
  speakers echo; see the test script in the handoff.
- The process tap, its System Audio Recording prompt, and display-sleep
  recovery have not run in a recorded meeting. TCC status comes from the
  private `TCCAccessPreflight`; a denied tap would otherwise record silence.
- Microphone and system audio now run on separate device clocks aligned by
  arrival time; drift below the 1 s gap threshold is uncorrected and echo
  thresholds were tuned on ScreenCaptureKit's shared clock.
- Calendar titles and reminders (EventKit, merged in 2026-12) have not run
  against a real calendar in this fork; the controller loop that turns a
  reminder click into a recording has no automated test.
- In-call text trails speech by one chunk, its request's round trip, and its
  settling (unmeasured); nothing shows a partial sentence before then. A track that
  falls more than 120 s behind skips audio until Stop rebuilds it.
- The recording capsule's Copy transcript / Copy agent prompt are
  unverified on a real Mac screen; the transcript behind them can trail
  speech by up to a chunk.
- (Removed upstream: copy-through-the-click. The in-call copy now trails
  speech like every other view, so its latency question is gone with it.)
- The Meetings pane is verified by Rune goldens rendered offscreen (on Linux
  and on hailmary's Metal), not on a Mac screen; the capsules have no golden.
- Echo thresholds were tuned upstream on two speaker-mode calls (2026-10-15
  and 2026-10-16), with six hand-labeled utterances the user spoke, on
  transcripts that did not come from Azure; they are unmeasured with
  MAI's words, and other rooms, external speakers, and Bluetooth are
  unmeasured. Real
  NSFileManager trashing and the native rename field are unexercised in the app.
- The short-chunk rolling transcript has not run in a real call yet.
- Titles and summaries have not run after a real recording in the app; the CLI
  path exercised Apple Intelligence, and the provisional-title thread, its manifest
  write, and the menu/pane refresh are unexercised in a live recording.
- Live chapters (Labs) have not run in a real recording: the worker,
  manifest writes, title updates, menu bar Copy Section, and the boundary pass
  after publication ran only in unit tests and the debug CLI over one synthetic
  transcript. The thresholds (3 min passes, 90 s minimum, name overlap) are
  tuned on that transcript; the model's same-topic flag is unreliable, and a
  short detour can still become its own chapter. The boundary pass runs only
  when meeting notes run, after publication.
