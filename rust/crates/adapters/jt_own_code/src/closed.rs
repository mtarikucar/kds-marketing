//! The server's side of the closed box: starts the process, hands it one job, answers what its
//! code asks and ends it when its time is up. Nothing it says is believed: what it asks for is
//! checked by whoever answers, and what it sends is bounded.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, channel, sync_channel};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::bad::{Bad, Kind, Res};
use jt_own_box::job::{ASKING, ASKS, Job, MAX_DATA, MAX_LINE, Say};

/// How the process is started: this very program, told to be the box.
#[derive(Clone, Debug)]
pub struct Closed {
    pub program: PathBuf,
    pub args: Vec<String>,
}

/// Answers a question of the running code: the module that asks, the tool, its arguments.
pub type Answer<'a> = &'a mut dyn FnMut(&str, &str, Value) -> Result<Value, String>;

pub(crate) const STOPPED: &str =
    "The code stopped unexpectedly (it may have passed the memory limit)";

pub(crate) const LATE: &str = "The code did not finish in time and was stopped";

/// What a job came to: its answer, and the records when they are to be kept and changed.
pub type Out = Res<(Value, Option<Vec<u8>>)>;

/// No Jeeta behind the box.
pub fn nobody(_: &str, _: &str, _: Value) -> Result<Value, String> {
    Err("Jeeta cannot be read here".into())
}

pub(crate) enum Heard {
    Say(Say),
    /// The end and the records that came with it.
    Done(Result<Value, String>, Option<Vec<u8>>),
    /// It ended without an answer, or said something else than it should.
    Broken,
}

impl Closed {
    /// This program as the box (`jeeta own-box`), also after a new release took its file's place.
    pub fn this_program() -> std::io::Result<Closed> {
        let program = if cfg!(target_os = "linux") {
            PathBuf::from("/proc/self/exe")
        } else {
            std::env::current_exe()?
        };
        Ok(Closed {
            program,
            args: vec!["own-box".into()],
        })
    }

    /// Runs `job` over its `data`.
    pub fn run(&self, job: &Job, data: &[u8], answer: Answer<'_>) -> Out {
        let first = line(job)?;
        let cannot = |e: std::io::Error| Bad::new(Kind::Broken, format!("the box: {e}"));
        let mut child = Command::new(&self.program)
            .args(&self.args)
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(cannot)?;
        let (Some(mut to), Some(from)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            return Err(Bad::new(Kind::Broken, "the box has no pipes"));
        };
        // A box that does not read or write must not hold the server: both ends are other
        // threads, and killing the process frees them.
        let (send, outgoing) = channel::<Vec<u8>>();
        let (hear, heard) = sync_channel::<Heard>(1);
        std::thread::scope(|s| {
            s.spawn(move || {
                let _ = to.write_all(&first).and_then(|()| to.write_all(data));
                while let Ok(more) = outgoing.recv() {
                    if to.write_all(&more).is_err() {
                        break;
                    }
                }
            });
            s.spawn(move || listen(BufReader::new(from), &hear));

            let mut until = Instant::now() + job.work.most();
            let mut asked = Asked::new();
            let out = loop {
                let left = until.saturating_duration_since(Instant::now());
                match heard.recv_timeout(left) {
                    Ok(Heard::Say(Say::Ask { module, tool, args })) => {
                        let since = Instant::now();
                        let told = asked.line(answer, &module, &tool, args);
                        until += since.elapsed();
                        if told.is_ok_and(|l| send.send(l).is_ok()) {
                            continue;
                        }
                        break Err("The code stopped unexpectedly".into());
                    }
                    Ok(Heard::Done(out, data)) => {
                        break out.map(|o| (o, data)).map_err(Bad::from);
                    }
                    Ok(Heard::Say(Say::Done { .. }) | Heard::Broken)
                    | Err(RecvTimeoutError::Disconnected) => {
                        break Err(STOPPED.into());
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        break Err(LATE.into());
                    }
                }
            };
            drop((send, heard));
            let _ = child.kill();
            let _ = child.wait();
            out
        })
    }
}

/// What one run asks Jeeta: so many times, for so long and so much, wherever its box is.
pub(crate) struct Asked {
    times: usize,
    /// How long Jeeta took to answer; the code's own time does not count.
    pub took: Duration,
}

impl Asked {
    pub fn new() -> Asked {
        Asked {
            times: 0,
            took: Duration::ZERO,
        }
    }
    /// The answer to one question, as the box reads it.
    pub fn line(
        &mut self,
        answer: Answer<'_>,
        module: &str,
        tool: &str,
        args: Value,
    ) -> Result<Vec<u8>, String> {
        self.times += 1;
        let out = if self.times > ASKS || self.took > ASKING {
            Err("This run read Jeeta for too long".into())
        } else {
            let since = Instant::now();
            let out = answer(module, tool, args);
            self.took += since.elapsed();
            out
        };
        let told = line(&out)?;
        if told.len() > MAX_LINE {
            return line(&Err::<Value, _>(format!(
                "{tool}: the answer is too large, ask for less"
            )));
        }
        Ok(told)
    }
}

pub(crate) fn line(what: &impl serde::Serialize) -> Result<Vec<u8>, String> {
    let mut line = serde_json::to_vec(what).map_err(|e| e.to_string())?;
    line.push(b'\n');
    Ok(line)
}

/// Hands on what the box says, up to its end.
fn listen(mut from: impl BufRead, hear: &std::sync::mpsc::SyncSender<Heard>) {
    loop {
        let said = next(&mut from);
        let last = !matches!(said, Heard::Say(_));
        if hear.send(said).is_err() || last {
            return;
        }
    }
}

/// The next thing the box says.
pub(crate) fn next(from: &mut impl BufRead) -> Heard {
    let mut text = Vec::new();
    // JSON inside JSON is longer than what it says, so twice the room.
    let read = from
        .by_ref()
        .take(2 * MAX_LINE as u64)
        .read_until(b'\n', &mut text);
    if read.is_err() {
        return Heard::Broken;
    }
    match serde_json::from_slice(&text) {
        Ok(Say::Done { out, data: None }) => Heard::Done(out, None),
        Ok(Say::Done { out, data: Some(n) }) if n <= MAX_DATA => {
            let mut data = vec![0; n];
            from.read_exact(&mut data)
                .map_or(Heard::Broken, |()| Heard::Done(out, Some(data)))
        }
        Ok(Say::Done { .. }) | Err(_) => Heard::Broken,
        Ok(ask) => Heard::Say(ask),
    }
}
