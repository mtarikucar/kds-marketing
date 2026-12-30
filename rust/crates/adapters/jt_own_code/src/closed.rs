//! The server's side of the closed box: starts the process, hands it one job, answers what its
//! code asks and ends it when its time is up. Nothing it says is believed: what it asks for is
//! checked by whoever answers, and what it sends is bounded.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, channel, sync_channel};
use std::time::Instant;

use serde_json::Value;

use crate::bad::{Bad, Kind, Res};
use crate::job::{ASKING, ASKS, JOB, Job, MAX_DATA, MAX_LINE, Say, TIME, Work};

/// How the process is started: this very program, told to be the box.
#[derive(Clone, Debug)]
pub struct Closed {
    pub program: PathBuf,
    pub args: Vec<String>,
}

/// Answers a question of the running code: the module that asks, the tool, its arguments.
pub type Answer<'a> = &'a mut dyn FnMut(&str, &str, Value) -> Result<Value, String>;

/// No Jeeta behind the box.
pub fn nobody(_: &str, _: &str, _: Value) -> Result<Value, String> {
    Err("Jeeta cannot be read here".into())
}

enum Heard {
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

    /// Runs `job` over `data`: its answer, and the records when they are to be kept and changed.
    pub fn run(
        &self,
        mut job: Job,
        data: &[u8],
        answer: Answer<'_>,
    ) -> Res<(Value, Option<Vec<u8>>)> {
        job.data = data.len();
        let first = line(&job)?;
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

            // Loading and closing in take a moment beside the code's own time.
            let mut until = Instant::now()
                + match job.work {
                    Work::Op { .. } | Work::Check => TIME * 2,
                    Work::Tests { .. } | Work::Prepare { .. } => JOB,
                };
            let (mut asks, begun) = (0, Instant::now());
            let out = loop {
                let left = until.saturating_duration_since(Instant::now());
                match heard.recv_timeout(left) {
                    Ok(Heard::Say(Say::Ask { module, tool, args })) => {
                        asks += 1;
                        let asked = Instant::now();
                        let out = if asks > ASKS || begun.elapsed() > ASKING {
                            Err("This run read Jeeta for too long".into())
                        } else {
                            answer(&module, &tool, args)
                        };
                        let told = line(&out).and_then(|l| {
                            if l.len() > MAX_LINE {
                                line(&Err::<Value, _>(format!(
                                    "{tool}: the answer is too large, ask for less"
                                )))
                            } else {
                                Ok(l)
                            }
                        });
                        until += asked.elapsed();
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
                        break Err(
                            "The code stopped unexpectedly (it may have passed the memory limit)"
                                .into(),
                        );
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        break Err("The code did not finish in time and was stopped".into());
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

fn line(what: &impl serde::Serialize) -> Result<Vec<u8>, String> {
    let mut line = serde_json::to_vec(what).map_err(|e| e.to_string())?;
    line.push(b'\n');
    Ok(line)
}

fn listen(mut from: impl BufRead, hear: &std::sync::mpsc::SyncSender<Heard>) {
    loop {
        let mut text = Vec::new();
        // JSON inside JSON is longer than what it says, so twice the room.
        let read = (&mut from)
            .take(2 * MAX_LINE as u64)
            .read_until(b'\n', &mut text);
        let said = match read {
            Ok(_) => serde_json::from_slice(&text).map_or(Heard::Broken, Heard::Say),
            Err(_) => Heard::Broken,
        };
        let said = match said {
            Heard::Say(Say::Done { out, data }) => match data {
                None => Heard::Done(out, None),
                Some(n) if n <= MAX_DATA => {
                    let mut data = vec![0; n];
                    from.read_exact(&mut data)
                        .map_or(Heard::Broken, |()| Heard::Done(out, Some(data)))
                }
                Some(_) => Heard::Broken,
            },
            other => other,
        };
        let last = !matches!(said, Heard::Say(_));
        if hear.send(said).is_err() || last {
            return;
        }
    }
}
