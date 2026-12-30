//! The closed box at Cloudflare (`cloud/modules`, ADR 0006): the same program as WebAssembly, one
//! place per taking. What it asks comes back as the answer of the call, and the next call brings
//! Jeeta's answer. Nothing it says is believed, as with the box here.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use jt_outbound::{Egress, EgressScope, Method, Response, StatusCode};
use jt_own_box::job::{JOB, Job, MAX_DATA, MAX_LINE, Say, TIME, Work};
use serde_json::Value;
use tokio::runtime::Handle;
use url::Url;

use crate::bad::{Bad, Res};
use crate::closed::{Answer, Asked, Heard, STOPPED, line, next};

/// The Worker's address, exactly the `modules` entry of `jt_outbound::FIXED_HOSTS`.
pub const MODULES_HOST: &str = "modules.jeetagrowth.com";
const SCOPE: EgressScope = EgressScope::Connector("modules");
/// How long nothing is sent there after a call that failed: one tried change is many calls.
const REST: Duration = Duration::from_secs(60);
/// How often one run may be started again because its place forgot it.
const AGAIN: usize = 3;

/// What a run came to, and the records after it when it may have changed them.
type Ran = Res<(Value, Option<Vec<u8>>)>;

pub struct Away {
    egress: Arc<Egress>,
    base: Url,
    key: String,
    handle: Handle,
    failed: Mutex<Option<Instant>>,
    runs: AtomicU64,
}

impl Away {
    /// Over `key`, the one secret the Worker and this server share.
    pub fn new(egress: Arc<Egress>, key: String, handle: Handle) -> Away {
        let base = Url::parse(&format!("https://{MODULES_HOST}")).expect("a valid address");
        Away::at(egress, key, handle, base)
    }

    /// The same at `base`, for its tests.
    #[doc(hidden)]
    pub fn at(egress: Arc<Egress>, key: String, handle: Handle, base: Url) -> Away {
        Away {
            egress,
            base,
            key,
            handle,
            failed: Mutex::default(),
            runs: AtomicU64::default(),
        }
    }

    /// Whether it is worth calling: not right after it failed.
    pub fn answers(&self) -> bool {
        let failed = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
        failed.is_none_or(|at| at.elapsed() > REST)
    }

    /// Runs `job` over its `data` in `place`. The outer error: the place did not do its part.
    /// Never on an async thread.
    pub fn run(
        &self,
        place: &str,
        job: &Job,
        data: &[u8],
        answer: Answer<'_>,
    ) -> Result<Ran, String> {
        let out = self.calls(place, job, data, answer);
        let mut failed = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
        *failed = out.is_err().then(Instant::now);
        out
    }

    fn calls(
        &self,
        place: &str,
        job: &Job,
        data: &[u8],
        answer: Answer<'_>,
    ) -> Result<Ran, String> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        // Told apart from every other run of the place, also after this server started again.
        let run = format!(
            "{:016x}{:016x}",
            now.as_nanos() as u64,
            self.runs.fetch_add(1, Ordering::Relaxed)
        );
        let url = self
            .base
            .join(&format!("/{place}/{run}"))
            .map_err(|e| e.to_string())?;
        let most = match job.work {
            Work::Op { .. } | Work::Check => TIME * 2,
            Work::Tests { .. } | Work::Prepare { .. } => JOB,
        };
        let mut whole = line(job)?;
        whole.extend_from_slice(data);
        let (mut asked, mut answers, mut again) = (Asked::new(), 0_usize, 0);
        // What is new since the last call; none: everything goes.
        let mut new: Option<Vec<u8>> = None;
        loop {
            let start = new.is_none();
            let body = new.take().unwrap_or_else(|| whole.clone());
            let send = self
                .egress
                .prepare(Method::POST, url.clone())
                .header("authorization", format!("Bearer {}", self.key))
                .header("x-now", now.as_millis().to_string())
                .header("x-answers", answers.to_string())
                .header("x-start", if start { "1" } else { "0" })
                .body(body)
                .timeout(most)
                .send(SCOPE);
            let (status, said) = self.handle.block_on(async {
                let response = send.await.map_err(|e| e.to_string())?;
                Ok::<_, String>((response.status(), read(response).await?))
            })?;
            match status {
                StatusCode::OK => {}
                StatusCode::GONE if !start && again < AGAIN => {
                    again += 1;
                    continue;
                }
                other => return Err(format!("it answered {other}")),
            }
            match next(&mut said.as_slice()) {
                Heard::Say(Say::Ask { module, tool, args }) => {
                    let told = asked.line(answer, &module, &tool, args)?;
                    whole.extend_from_slice(&told);
                    answers += 1;
                    new = Some(told);
                }
                Heard::Done(out, data) => return Ok(out.map(|o| (o, data)).map_err(Bad::from)),
                Heard::Say(Say::Done { .. }) | Heard::Broken => return Ok(Err(STOPPED.into())),
            }
        }
    }
}

/// The whole answer, no more than the box may say.
async fn read(mut response: Response) -> Result<Vec<u8>, String> {
    let mut all = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "its answer broke off")? {
        if all.len() + chunk.len() > MAX_DATA + 2 * MAX_LINE {
            return Err("its answer is too large".into());
        }
        all.extend_from_slice(&chunk);
    }
    Ok(all)
}
