//! The process that runs a business's code: it closes itself in, takes one job, answers and ends.

use std::cell::RefCell;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Instant;

use serde_json::{Value, json};

use crate::engine::{Reader, Records, no_reader, operate};
use crate::job::{JOB, Job, MAX_LINE, Prepared, Say, Tested, Weighed, Work};
use crate::{Module, cage, job};

type Input = Rc<RefCell<BufReader<io::Stdin>>>;

/// `jeeta own-box`: never started by a person.
pub fn main() -> ExitCode {
    let closed = cage::close();
    let input: Input = Rc::new(RefCell::new(BufReader::new(io::stdin())));
    let done = match closed {
        Ok(()) => work(&input),
        Err(e) => Err(format!("The closed box could not be set up: {e}")),
    };
    let (out, data) = match done {
        Ok((out, data)) if out.to_string().len() < MAX_LINE => (Ok(out), data),
        Ok(_) => (
            Err("The answer is too large, split it into parts".into()),
            None,
        ),
        Err(e) => (Err(e), None),
    };
    let told = say(&Say::Done {
        out,
        data: data.as_ref().map(Vec::len),
    });
    let mut pipe = io::stdout().lock();
    if told.is_ok()
        && pipe
            .write_all(&data.unwrap_or_default())
            .and_then(|()| pipe.flush())
            .is_ok()
    {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn say(what: &Say) -> Result<(), String> {
    let mut line = serde_json::to_vec(what).map_err(|e| e.to_string())?;
    line.push(b'\n');
    let mut pipe = io::stdout().lock();
    pipe.write_all(&line)
        .and_then(|()| pipe.flush())
        .map_err(|e| e.to_string())
}

fn heard<T: serde::de::DeserializeOwned>(input: &Input) -> Result<T, String> {
    let mut line = Vec::new();
    input
        .borrow_mut()
        .read_until(b'\n', &mut line)
        .map_err(|e| e.to_string())?;
    serde_json::from_slice(&line).map_err(|e| e.to_string())
}

/// The answer to the job, and the records when they are to be kept and changed.
fn work(input: &Input) -> Result<(Value, Option<Vec<u8>>), String> {
    let job: Job = heard(input)?;
    let mut data = vec![0; job.data.min(job::MAX_DATA)];
    input
        .borrow_mut()
        .read_exact(&mut data)
        .map_err(|e| e.to_string())?;
    let records = Records::load(&data)?;
    drop(data);
    let before = records.mark()?;
    let reader: Reader = {
        let input = Rc::clone(input);
        Rc::new(move |module, tool, args| {
            say(&Say::Ask {
                module: module.into(),
                tool: tool.into(),
                args,
            })?;
            heard::<Result<Value, String>>(&input)?
        })
    };
    let (out, keep) = match job.work {
        Work::Check => (Value::Null, false),
        Work::Op { op, args, keep } => {
            let out = records.within(keep, |r| {
                operate(r, &job.modules, false, &op, &args, &reader)
            })?;
            (out, keep)
        }
        Work::Prepare { steps } => {
            let before = records.shape()?;
            let rows = records.rows(&before)?;
            records.within(true, |r| {
                steps
                    .iter()
                    .try_for_each(|(key, s)| r.migrate(key, s).map(drop))
            })?;
            let after = records.shape()?;
            let changed = records.changed(&before, &after, &rows)?;
            let told = Prepared {
                before,
                after,
                changed,
            };
            (json!(told), true)
        }
        Work::Tests { now } => (json!(tests(&records, &job.modules, &now)?), false),
        Work::Weigh { key, now } => (json!(weigh(&records, &job.modules, &key, &now)?), false),
    };
    let data = if keep && records.mark()? != before {
        Some(records.dump()?)
    } else {
        None
    };
    Ok((out, data))
}

fn tests(records: &Records, modules: &[Module], now: &str) -> Result<Tested, String> {
    let begun = Instant::now();
    let list = operate(records, modules, true, "tests", &json!({}), &no_reader())?;
    let mut out = Tested::default();
    for (index, t) in list.as_array().into_iter().flatten().enumerate() {
        let name = |k: &str| t[k].as_str().unwrap_or("?").to_owned();
        out.of.push(name("module"));
        let args = json!({"index": index, "now": now});
        let held = if begun.elapsed() > JOB / 2 {
            Err("the tests take too long".into())
        } else {
            records.within(false, |r| {
                operate(r, modules, true, "test", &args, &no_reader())
            })
        };
        if let Err(e) = held {
            out.bad
                .push(format!("{} / {}: {e}", name("module"), name("name")));
        }
    }
    Ok(out)
}

/// A part whose body is gone has to make a test fail; the first that does is enough.
fn weigh(records: &Records, modules: &[Module], key: &str, now: &str) -> Result<Weighed, String> {
    let begun = Instant::now();
    let ask = |op: &str, args: Value| operate(records, modules, true, op, &args, &no_reader());
    let run = |index: usize, left_out: Option<String>| {
        let args = json!({"index": index, "now": now, "left_out": left_out});
        records.within(false, |r| {
            operate(r, modules, true, "test", &args, &no_reader())
        })
    };
    let mut out = Weighed::default();
    for t in ask("tests", json!({}))?.as_array().into_iter().flatten() {
        out.tests.push(t["name"].as_str().unwrap_or("?").to_owned());
    }
    for (index, name) in out.tests.iter().enumerate() {
        let since = Instant::now();
        match run(index, None) {
            Ok(asked) => {
                let asked = asked.as_array().into_iter().flatten();
                out.asked
                    .extend(asked.filter_map(Value::as_str).map(str::to_owned));
            }
            Err(e) => out.bad.push(format!("{name}: {e}")),
        }
        let took = u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX);
        out.slowest_ms = out.slowest_ms.max(took);
        if begun.elapsed() > JOB / 2 {
            out.bad.push("the tests take too long".into());
        }
        if !out.bad.is_empty() {
            return Ok(out);
        }
    }
    out.asked.sort();
    out.asked.dedup();
    for part in ask("parts", json!({ "module": key }))?
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let left_out = format!("{key}/{part}");
        let mut late = false;
        let noticed = (0..out.tests.len()).any(|index| {
            late = begun.elapsed() > JOB / 2;
            late || run(index, Some(left_out.clone())).is_err()
        });
        if late {
            out.untried.push(part.to_owned());
        } else if !noticed {
            out.unnoticed.push(part.to_owned());
        }
    }
    Ok(out)
}
