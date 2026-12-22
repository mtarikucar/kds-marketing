//! `run`: the workspace's line (design addendum §2, §4). It registers every heartbeat, keeps one
//! command long-poll outstanding and hands each command to its call's task (a dial starts one),
//! forwards Asterisk's events to the calls, and posts what the calls report, in order and as soon
//! as it happens, each event once by its `(bridge_call_id, bridge_seq)`. When the core stays
//! unreachable for five seconds the live calls are told (they play the fault sentence and hang up).
//!
//! No call ends unheard (review of D, M1): what Asterisk still carries from an earlier run is hung
//! up and reported failed at the start; a command for a call this line does not carry is reported
//! (a hangup of it has nothing left to do); on stop each call is told the line stops (a live one
//! plays its closing), and the run waits for every call's task, then for the reports to be posted.
//! Nothing waits on a call (L6): each call's task is capped ([`crate::call::run_call_capped`]), a
//! command or the core's loss is handed to it without waiting (a call that takes no more commands
//! is reported failed), and a call the core asked to hang up leaves the line free for the next dial
//! while it closes. A dial is acted on at most once across restarts too (M2): its command id is
//! appended to the dial log (`VOICE_DIAL_LOG`), read back at the start; the core also hands a dial
//! out once.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;
use jt_calls::wire::{
    BridgeCommand, CommandsQuery, EventIn, EventsInput, RegisterInput, SpeechToText, TextToSpeech,
};
use jt_calls::{BridgeEvent, CallCommandId, CallPlan, Command, DialScript};
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;
use tokio_tungstenite::tungstenite::Message;
use tracing::{info, warn};

use crate::ari::{self, Ari, AriEvent};
use crate::call::{
    CLOSE_GRACE, CallDeps, CallSetup, LineWaits, Report, Ringing, ToCall, run_call_capped,
    run_ringing, task_cap,
};
use crate::config::Config;
use crate::jeeta::{ClientError, JeetaClient};
use crate::netgsm;
use crate::trace::TraceFile;

/// A call on the line: its task's inbox, and whether the core asked it to hang up (it then closes
/// on its own, and the line takes the next dial meanwhile).
struct CallEntry {
    tx: mpsc::Sender<ToCall>,
    closing: bool,
}

/// The calls on the line, by the bridge's id of the call (also its Asterisk channel id).
type Registry = Arc<Mutex<HashMap<String, CallEntry>>>;

/// How long the core may refuse every report before the live calls are told it is lost.
const CORE_LOST_AFTER: Duration = Duration::from_secs(5);
/// The command long-poll's wait: the core's longest.
const POLL_WAIT_S: u32 = 25;
/// How many command ids are remembered, so that a command handed out again (its
/// acknowledgement lost) runs once; the dial log keeps as many dials.
const SEEN_COMMANDS: usize = 1_000;
/// How long a stop waits for the calls: a closing played within [`CLOSE_GRACE`], the hangup's
/// confirmation, and a margin for ARI's retries.
const STOP_WAIT: Duration = Duration::from_secs(CLOSE_GRACE.as_secs() + 15);
/// How long a stop then waits for the last reports to be posted.
const POST_WAIT: Duration = Duration::from_secs(5);

/// What the bridge reports of itself.
pub fn register_input(config: &Config) -> RegisterInput {
    RegisterInput {
        extension: config.extension.clone(),
        codecs: vec!["PCMA".into(), "PCMU".into()],
        max_calls: 1,
        stt: SpeechToText {
            engine: "seda".into(),
            model: "seda-v0.1".into(),
        },
        tts: TextToSpeech {
            engine: "ema".into(),
            voice: "ema-lightning-1.1.2".into(),
        },
        // The languages these two engines speak and hear: the core refuses a call in any other.
        languages: vec!["tr".into()],
        // What this line can do when the core asks: hold with the bridge's music, record, pause
        // and resume the call in Asterisk, bring a rep onto the call, let a supervisor hear it, and
        // press keys.
        features: vec![
            "hold".into(),
            "record".into(),
            "consult".into(),
            "monitor".into(),
            "keys".into(),
        ],
        version: env!("CARGO_PKG_VERSION").into(),
    }
}

/// The command ids already taken, the oldest forgotten first. The dials' ids are also appended to
/// the dial log and read back at the start, so a dial handed out again after a restart (by a core
/// that re-hands dials) rings nobody twice.
struct Seen {
    order: VecDeque<CallCommandId>,
    set: HashSet<CallCommandId>,
    log: PathBuf,
}

impl Seen {
    /// The ids in the dial log at `log`, its last [`SEEN_COMMANDS`] (a line that is no id is
    /// passed over). A log that cannot be read is empty; a longer one is rewritten with those.
    fn open(log: PathBuf) -> Seen {
        let ids: Vec<CallCommandId> = std::fs::File::open(&log)
            .map(|f| {
                std::io::BufReader::new(f)
                    .lines()
                    .map_while(Result::ok)
                    .filter_map(|l| l.trim().parse().ok().map(CallCommandId))
                    .collect()
            })
            .unwrap_or_default();
        let keep = &ids[ids.len().saturating_sub(SEEN_COMMANDS)..];
        if ids.len() > SEEN_COMMANDS && rewrite(&log, keep).is_err() {
            warn!("the dial log could not be shortened");
        }
        let mut seen = Seen {
            order: VecDeque::new(),
            set: HashSet::new(),
            log,
        };
        for id in keep {
            seen.insert(*id);
        }
        seen
    }

    /// `true` the first time `id` is seen; a dial's id is also appended to the dial log (a write
    /// that fails is logged: the core hands a dial out once all the same).
    fn first(&mut self, id: CallCommandId, dial: bool) -> bool {
        if !self.insert(id) {
            return false;
        }
        if dial && append(&self.log, id).is_err() {
            warn!(command = %id, "the dial log could not be written");
        }
        true
    }

    /// `true` the first time `id` is seen.
    fn insert(&mut self, id: CallCommandId) -> bool {
        if !self.set.insert(id) {
            return false;
        }
        self.order.push_back(id);
        if self.order.len() > SEEN_COMMANDS
            && let Some(old) = self.order.pop_front()
        {
            self.set.remove(&old);
        }
        true
    }
}

/// Appends `id` to the dial log (an id a line: no number, no word).
fn append(log: &Path, id: CallCommandId) -> std::io::Result<()> {
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)?;
    f.write_all(format!("{}\n", id.0).as_bytes())
}

/// Replaces the dial log with `ids`, through a temporary file renamed over it.
fn rewrite(log: &Path, ids: &[CallCommandId]) -> std::io::Result<()> {
    let temporary = log.with_extension("tmp");
    let body: String = ids.iter().map(|id| format!("{}\n", id.0)).collect();
    std::fs::write(&temporary, body)?;
    std::fs::rename(&temporary, log)
}

/// Why the line could not start (review of D, L9: the process then exits 1, so the unit's
/// `Restart=on-failure` starts it again).
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("the core's HTTP client could not be built")]
    Core,
    #[error("the ARI client could not be built")]
    Ari,
}

/// Runs the line until `stop` turns true; an error when it cannot start.
pub async fn run(config: Config, mut stop: watch::Receiver<bool>) -> Result<(), RunError> {
    let jeeta = match JeetaClient::new(&config.jeeta_base_url, &config.bridge_key) {
        Ok(j) => Arc::new(j),
        Err(e) => {
            warn!(error = %e, "the core's client could not be built");
            return Err(RunError::Core);
        }
    };
    let ari = match Ari::new(&config.ari_url, &config.ari_user, &config.ari_password) {
        Ok(a) => Arc::new(match &config.ari_ws_url {
            Some(ws) => a.with_ws_base(ws),
            None => a,
        }),
        Err(e) => {
            warn!(error = %e, "the ARI client could not be built");
            return Err(RunError::Ari);
        }
    };
    let calls: Registry = Arc::default();
    // Unbounded (B5 re-review, B6 as built): a call hands its reports on without waiting, so a
    // slow core never holds a call's loop up, and none is dropped (a lost utterance would lose its
    // turn's reply, and `bridge_seq` would leave the core no gap to see). One call's events bound
    // it.
    let (reports_tx, reports_rx) = mpsc::unbounded_channel::<Report>();
    let poster = tokio::spawn(post_reports(jeeta.clone(), reports_rx, calls.clone()));
    sweep(&ari, &reports_tx).await;
    let (recordings_tx, recordings_rx) = mpsc::unbounded_channel::<String>();
    let recordings = tokio::spawn(hand_over(
        ari.clone(),
        jeeta.clone(),
        recordings_rx,
        HAND_OVER_WAITS,
    ));
    let deps = Arc::new(CallDeps {
        ari: ari.clone(),
        listen: config.listen.clone(),
        speak: config.speak.clone(),
        cache_dir: config.cache_dir.clone(),
        timing: config.timing,
        traces: Some(TraceFile::new(config.trace_file.clone())),
        waits: LineWaits::default(),
        recordings: Some(recordings_tx),
    });
    let beat = tokio::spawn(heartbeat(jeeta.clone(), register_input(&config)));
    let (arrivals_tx, mut arrivals) = mpsc::unbounded_channel::<Ringing>();
    let events = tokio::spawn(forward_ari(
        ari.clone(),
        calls.clone(),
        arrivals_tx,
        config.extension.clone(),
    ));
    let mut seen = Seen::open(config.dial_log.clone());
    let mut tasks = JoinSet::new();
    info!("the line is up");
    let query = CommandsQuery {
        wait_s: Some(POLL_WAIT_S),
        extension: Some(config.extension.clone()),
    };
    // One poll at a time, kept across a call that comes in: a poll dropped half-way would leave
    // the commands it was handed unacknowledged for ten seconds.
    let poll = jeeta.commands(&query);
    tokio::pin!(poll);
    loop {
        // The calls' tasks that ended are reaped as the line goes.
        while tasks.try_join_next().is_some() {}
        tokio::select! {
            _ = stop.changed() => break,
            Some(ringing) = arrivals.recv() => {
                take_call(ringing, &deps, &calls, &reports_tx, &mut tasks);
            }
            out = &mut poll => {
                match out {
                    Ok(out) => {
                        for c in out.commands {
                            dispatch(c, &deps, &calls, &reports_tx, &mut seen, &mut tasks);
                        }
                    }
                    Err(e) => {
                        warn!(error = %e, "the command poll failed");
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                }
                poll.set(jeeta.commands(&query));
            },
        }
    }
    info!("stopping");
    // Every call is told, then waited for, while Asterisk's events still reach it and its reports
    // are still posted; a hangup in flight is never cut.
    let live: Vec<mpsc::Sender<ToCall>> = calls
        .lock()
        .map(|m| m.values().map(|e| e.tx.clone()).collect())
        .unwrap_or_default();
    for tx in live {
        let _ = tx.try_send(ToCall::Stop);
    }
    let joined = tokio::time::timeout(STOP_WAIT, async {
        while tasks.join_next().await.is_some() {}
    })
    .await;
    if joined.is_err() {
        let count = tasks.len();
        warn!(count, "calls still running when the stop's wait ended");
    }
    beat.abort();
    events.abort();
    drop(reports_tx);
    let _ = tokio::time::timeout(POST_WAIT, poster).await;
    // The calls are done: once the last holder of their channel goes, the recordings still to
    // hand over get the same wait, and what is left stays with Asterisk.
    drop(deps);
    let _ = tokio::time::timeout(POST_WAIT, recordings).await;
    Ok(())
}

/// The waits between the tries of one recording's hand-over.
pub const HAND_OVER_WAITS: &[Duration] = &[
    Duration::from_secs(2),
    Duration::from_secs(15),
    Duration::from_secs(60),
    Duration::from_secs(300),
];

/// Hands the core the recording of every call `calls` names, one after another: its file is read
/// from Asterisk, posted, and deleted there once the core has it (or says it takes none: the call
/// is unknown, not recorded, or already has its recording). A try that fails for now (Asterisk or
/// the core does not answer, the file is not written yet) is made again after each of `waits`;
/// after the last, and when the core refuses the file itself, the file stays with Asterisk.
pub async fn hand_over(
    ari: Arc<Ari>,
    jeeta: Arc<JeetaClient>,
    mut calls: mpsc::UnboundedReceiver<String>,
    waits: &'static [Duration],
) {
    while let Some(call) = calls.recv().await {
        let name = format!("jeeta-{call}");
        let mut tries = waits.iter();
        loop {
            let Some(wait) = tries.next() else {
                warn!(call = %call, "the recording stays with Asterisk");
                break;
            };
            tokio::time::sleep(*wait).await;
            let Ok(wav) = ari.stored_recording(&name).await else {
                continue;
            };
            match jeeta.recording(&call, wav).await {
                Ok(()) => {
                    info!(call = %call, "the recording was handed over");
                    let _ = ari.delete_recording(&name).await;
                    break;
                }
                // The core takes none for this call: nothing is owed, and the file goes.
                Err(ClientError::Status(404 | 409)) => {
                    let _ = ari.delete_recording(&name).await;
                    break;
                }
                Err(e) if e.retryable() => {}
                Err(e) => {
                    warn!(call = %call, error = %e, "the core refused the recording");
                    break;
                }
            }
        }
    }
}

/// Hangs up what Asterisk still carries from an earlier run (a crash, a restart): each call's own
/// channel is reported failed, once (its media, its rep's line, a supervisor's phone and their ear
/// are the same call's).
async fn sweep(ari: &Ari, reports: &mpsc::UnboundedSender<Report>) {
    let Ok(left) = ari.channel_ids().await else {
        return;
    };
    let count = left.len();
    for channel in left {
        let _ = ari.hangup(&channel).await;
        if !["-m", "-r", "-s", "-o"]
            .iter()
            .any(|s| channel.ends_with(s))
        {
            let failure_line = "transient: bridge: the line restarted during the call".to_owned();
            let _ = reports.send(Report::now(&channel, BridgeEvent::Error { failure_line }));
        }
    }
    if count > 0 {
        warn!(count, "hung up the channels left from before");
    }
}

/// Registers the line every heartbeat the core asks for, and every 2 s while it refuses.
async fn heartbeat(jeeta: Arc<JeetaClient>, body: RegisterInput) {
    let mut registered = false;
    loop {
        let pause = match jeeta.register(&body).await {
            Ok(out) => {
                if !registered {
                    info!(status = ?out.status, "registered with the core");
                }
                registered = true;
                Duration::from_secs(u64::from(out.heartbeat_s.max(1)))
            }
            Err(e) => {
                warn!(error = %e, "registration failed");
                registered = false;
                Duration::from_secs(2)
            }
        };
        tokio::time::sleep(pause).await;
    }
}

/// Hands command `c` to its call (a dial starts one), once, and acknowledges it however it went.
/// A command of a call this line does not carry is reported, so a session the core still thinks
/// live ends (a hangup of one has nothing left to do), and acknowledged all the same: an
/// unacknowledged command would be handed out again every ten seconds for a week. Never waits on
/// a call (L6): one whose inbox is full takes no more commands, and is reported failed.
fn dispatch(
    c: BridgeCommand,
    deps: &Arc<CallDeps>,
    calls: &Registry,
    reports: &mpsc::UnboundedSender<Report>,
    seen: &mut Seen,
    tasks: &mut JoinSet<()>,
) {
    let call = c
        .bridge_call_id
        .clone()
        .unwrap_or_else(|| c.call_id.to_string());
    let command = c.command();
    let dial = matches!(command, Ok(Command::Dial { .. }));
    if seen.first(c.id, dial) {
        match command {
            Ok(Command::Dial {
                to_e164,
                plan,
                script,
            }) => start_call(&call, &to_e164, plan, script, deps, calls, reports, tasks),
            Ok(command) => {
                let hangup = matches!(command, Command::Hangup);
                // A hangup frees the line for the next dial while the call closes.
                let tx = calls.lock().ok().and_then(|mut m| {
                    let entry = m.get_mut(&call)?;
                    entry.closing |= hangup;
                    Some(entry.tx.clone())
                });
                let carried = match tx {
                    Some(tx) => match tx.try_send(ToCall::Command(command)) {
                        Ok(()) => Carried::Yes,
                        Err(TrySendError::Full(_)) => Carried::Full,
                        Err(TrySendError::Closed(_)) => Carried::No,
                    },
                    None => Carried::No,
                };
                let failure = match carried {
                    Carried::Yes => None,
                    Carried::Full => {
                        warn!(call, "a call takes no more commands");
                        Some("transient: bridge: the call stopped taking commands")
                    }
                    Carried::No if hangup => None,
                    Carried::No => {
                        warn!(call, "a command for a call this line does not carry");
                        Some("transient: bridge: the call is not on this line")
                    }
                };
                if let Some(line) = failure {
                    let failure_line = line.to_owned();
                    let _ = reports.send(Report::now(&call, BridgeEvent::Error { failure_line }));
                }
            }
            Err(_) => warn!(command = %c.id, kind = %c.kind, "a command this build cannot read"),
        }
    }
    let _ = reports.send(Report::now(&call, BridgeEvent::CommandDone { id: c.id }));
}

/// Whether a call took the command handed to it.
enum Carried {
    Yes,
    /// Its inbox is full: it takes no more commands.
    Full,
    /// The line does not carry the call (it ended, or never was).
    No,
}

/// Starts the task of a dialled call (in `tasks`, which a stop waits for), or reports why the
/// line refuses it.
#[expect(
    clippy::too_many_arguments,
    reason = "the line's state, handed down from run"
)]
fn start_call(
    call: &str,
    to_e164: &str,
    plan: CallPlan,
    script: DialScript,
    deps: &Arc<CallDeps>,
    calls: &Registry,
    reports: &mpsc::UnboundedSender<Report>,
    tasks: &mut JoinSet<()>,
) {
    let refuse = |failure_line: &str| {
        Report::now(
            call,
            BridgeEvent::Error {
                failure_line: failure_line.to_owned(),
            },
        )
    };
    let Some(dial) = netgsm::dial_string(to_e164) else {
        // Geographic, mobile, 0800 and 0850 numbers only (B4 review I6).
        warn!(call, "a number the line may not call was refused");
        let _ = reports.send(refuse(
            "permanent: bridge: this line calls Turkish geographic, mobile, 0800 and 0850 numbers only",
        ));
        return;
    };
    // One call at a time; a call closing on the core's hangup leaves the line free.
    if calls
        .lock()
        .map(|m| m.values().any(|e| !e.closing))
        .unwrap_or(true)
    {
        let _ = reports.send(refuse("transient: bridge: the line is busy"));
        return;
    }
    let (tx, rx) = mpsc::channel(64);
    if let Ok(mut m) = calls.lock() {
        m.insert(call.to_owned(), CallEntry { tx, closing: false });
    }
    let setup = CallSetup::of(call, dial, false, &plan, script);
    let (deps, calls, reports, call) = (
        deps.clone(),
        calls.clone(),
        reports.clone(),
        call.to_owned(),
    );
    let cap = task_cap(deps.waits, setup.max_duration);
    tasks.spawn(async move {
        run_call_capped(deps, setup, rx, reports, cap).await;
        if let Ok(mut m) = calls.lock() {
            m.remove(&call);
        }
    });
}

/// Starts the task of a call that came in (in `tasks`), or refuses it as busy: one call at a
/// time, as a dial.
fn take_call(
    ringing: Ringing,
    deps: &Arc<CallDeps>,
    calls: &Registry,
    reports: &mpsc::UnboundedSender<Report>,
    tasks: &mut JoinSet<()>,
) {
    let call = ringing.channel.clone();
    if calls
        .lock()
        .map(|m| m.values().any(|e| !e.closing))
        .unwrap_or(true)
    {
        info!(call, "a call came in while the line is busy; refused");
        let ari = deps.ari.clone();
        tasks.spawn(async move {
            let _ = ari.refuse(&call).await;
        });
        return;
    }
    let (tx, rx) = mpsc::channel(64);
    if let Ok(mut m) = calls.lock() {
        m.insert(call.clone(), CallEntry { tx, closing: false });
    }
    let (deps, calls, reports) = (deps.clone(), calls.clone(), reports.clone());
    tasks.spawn(async move {
        run_ringing(deps, ringing, rx, reports).await;
        if let Ok(mut m) = calls.lock() {
            m.remove(&call);
        }
    });
}

/// The first `bridge_seq` of a call: 1 for a call dialled by this process; for any other (a
/// command of a call from before a restart) a number no earlier process used.
fn first_seq(dialled_here: bool) -> u32 {
    if dialled_here {
        return 1;
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    1_000_000 + u32::try_from(secs % 1_000_000).unwrap_or(0) * 1_000
}

/// Since when every report to the core has failed, counted from the start of the first attempt
/// that failed (against a wedged core each attempt costs its whole timeout, review of D, M3), and
/// whether the live calls were told it is lost.
#[derive(Debug, Default)]
struct Outage {
    since: Option<Instant>,
    told: bool,
}

impl Outage {
    /// The attempt begun at `tried` failed at `now`: whether the live calls are to be told now
    /// (once an outage lasted [`CORE_LOST_AFTER`], once per outage).
    fn failed(&mut self, tried: Instant, now: Instant) -> bool {
        let since = *self.since.get_or_insert(tried);
        if self.told || now.duration_since(since) < CORE_LOST_AFTER {
            return false;
        }
        self.told = true;
        true
    }

    /// A report went through: the outage is over.
    fn over(&mut self) {
        *self = Outage::default();
    }
}

/// Posts the calls' reports one by one, in order, each numbered within its call and stamped when it
/// happened; retries while the
/// core is away, and tells the live calls once it stayed away [`CORE_LOST_AFTER`].
async fn post_reports(
    jeeta: Arc<JeetaClient>,
    mut rx: mpsc::UnboundedReceiver<Report>,
    calls: Registry,
) {
    let mut seqs: HashMap<String, u32> = HashMap::new();
    let mut outage = Outage::default();
    while let Some(report) = rx.recv().await {
        let dialled = calls
            .lock()
            .map(|m| m.contains_key(&report.bridge_call_id))
            .unwrap_or(false);
        let seq = seqs
            .entry(report.bridge_call_id.clone())
            .or_insert_with(|| first_seq(dialled).saturating_sub(1));
        *seq += 1;
        let body = EventsInput {
            events: vec![EventIn {
                bridge_call_id: report.bridge_call_id.clone(),
                bridge_seq: *seq,
                at: report.at,
                event: report.event,
            }],
        };
        let taken = report.taken;
        loop {
            let tried = Instant::now();
            match jeeta.events(&body).await {
                Ok(_) => {
                    // A core that comes back and goes again sends `CoreLost` again; the talker
                    // takes the first only (B4 review I2), so the fault sentence never restarts.
                    outage.over();
                    if let Some(t) = taken {
                        let _ = t.send(());
                    }
                    break;
                }
                Err(e) if !e.retryable() => {
                    warn!(error = %e, "the core refused an event; it is dropped");
                    break;
                }
                Err(e) => {
                    if outage.failed(tried, Instant::now()) {
                        warn!(error = %e, "the core is unreachable");
                        let live: Vec<mpsc::Sender<ToCall>> = calls
                            .lock()
                            .map(|m| m.values().map(|e| e.tx.clone()).collect())
                            .unwrap_or_default();
                        for tx in live {
                            // Never waits (L6): a call too busy to take it is capped all the same.
                            let _ = tx.try_send(ToCall::CoreLost);
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            }
        }
    }
}

/// Forwards Asterisk's events to the calls they concern, reconnecting every 2 s; a call that
/// comes in is handed to the line (`arrivals`), which takes it or refuses it.
async fn forward_ari(
    ari: Arc<Ari>,
    calls: Registry,
    arrivals: mpsc::UnboundedSender<Ringing>,
    extension: String,
) {
    loop {
        match ari.events().await {
            Ok(mut events) => {
                info!("connected to Asterisk's events");
                while let Some(Ok(message)) = events.next().await {
                    let Message::Text(t) = message else { continue };
                    let event = ari::parse_event(&t);
                    let channel = match event {
                        AriEvent::Arrived { channel, from, to } => {
                            let ringing = Ringing {
                                channel: channel.clone(),
                                from,
                                to,
                                extension: extension.clone(),
                            };
                            if arrivals.send(ringing).is_err() {
                                let _ = ari.refuse(&channel).await;
                            }
                            continue;
                        }
                        AriEvent::Ringing { ref channel }
                        | AriEvent::Answered { ref channel }
                        | AriEvent::Dtmf { ref channel, .. }
                        | AriEvent::Gone { ref channel, .. } => channel.clone(),
                        AriEvent::Other => continue,
                    };
                    // A rep brought onto a call (`<call>-r`) and a supervisor listening in on it
                    // (`<call>-s`) are that call's.
                    let owner = channel
                        .strip_suffix("-r")
                        .or_else(|| channel.strip_suffix("-s"))
                        .unwrap_or(&channel);
                    let tx = calls
                        .lock()
                        .ok()
                        .and_then(|m| m.get(owner).map(|e| e.tx.clone()));
                    if let Some(tx) = tx {
                        let _ = tx.send(ToCall::Ari(event)).await;
                    }
                }
                warn!("Asterisk's events closed");
            }
            Err(e) => warn!(error = %e, "Asterisk's events are unreachable"),
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wedged_core_is_lost_five_seconds_after_the_first_attempt_began() {
        // Each attempt against a wedged core costs its whole timeout (about 3 s): counted from the
        // first failure, the calls would hear of it a timeout late (M3).
        let t0 = Instant::now();
        let s = Duration::from_secs;
        let mut outage = Outage::default();
        assert!(!outage.failed(t0, t0 + s(3)));
        assert!(outage.failed(
            t0 + Duration::from_millis(3_200),
            t0 + Duration::from_millis(6_200)
        ));
        // Once per outage.
        assert!(!outage.failed(t0 + s(7), t0 + s(10)));
        outage.over();
        assert!(!outage.failed(t0 + s(20), t0 + s(23)));
        assert!(outage.failed(t0 + s(23), t0 + s(26)));
    }
}
