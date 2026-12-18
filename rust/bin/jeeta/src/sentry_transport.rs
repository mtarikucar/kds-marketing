//! Sentry's transport over the one HTTP egress (`jt_outbound`, spec §4.3): no HTTP client of
//! Sentry's own. Envelopes queue (at most [`QUEUE`]; more are dropped, never blocking the caller)
//! to a thread of their own, which posts each to the DSN's envelope address under the `sentry`
//! connector's fixed hosts, so a DSN naming any other host reaches nothing.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::time::{Duration, Instant};

use jt_outbound::{Egress, EgressScope, FIXED_HOSTS, Method, Url, header};
use sentry::{ClientOptions, Envelope, Transport};

/// Envelopes waiting at most; more are dropped.
const QUEUE: usize = 64;
/// How long one post may take.
const POST_TIMEOUT: Duration = Duration::from_secs(10);

/// Builds the transport for `options` (`ClientOptions::transport`).
pub fn factory(options: &ClientOptions) -> Arc<dyn Transport> {
    Arc::new(EgressTransport::start(options))
}

struct EgressTransport {
    queue: Option<SyncSender<Envelope>>,
    pending: Arc<AtomicUsize>,
}

impl EgressTransport {
    fn start(options: &ClientOptions) -> EgressTransport {
        let pending = Arc::new(AtomicUsize::new(0));
        let Some(dsn) = options.dsn.clone() else {
            return EgressTransport {
                queue: None,
                pending,
            };
        };
        let (queue, envelopes) = sync_channel::<Envelope>(QUEUE);
        let left = pending.clone();
        let agent = format!("jeeta/{}", env!("CARGO_PKG_VERSION"));
        let spawned = std::thread::Builder::new()
            .name("sentry-transport".into())
            .spawn(move || {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                let egress = Egress::new(FIXED_HOSTS);
                let Ok(url) = Url::parse(dsn.envelope_api_url().as_str()) else {
                    return;
                };
                let auth = dsn.to_auth(Some(&agent)).to_string();
                for envelope in envelopes {
                    let mut body = Vec::new();
                    if envelope.to_writer(&mut body).is_ok() {
                        let request = egress
                            .prepare(Method::POST, url.clone())
                            .header("X-Sentry-Auth", auth.as_str())
                            .header(header::CONTENT_TYPE, "application/x-sentry-envelope")
                            .body(body)
                            .timeout(POST_TIMEOUT);
                        // A report that cannot be sent is dropped: logging it would report again.
                        let _ = runtime.block_on(request.send(EgressScope::Connector("sentry")));
                    }
                    left.fetch_sub(1, Ordering::SeqCst);
                }
            });
        let queue = spawned.ok().map(|_| queue);
        EgressTransport { queue, pending }
    }
}

impl Transport for EgressTransport {
    fn send_envelope(&self, envelope: Envelope) {
        let Some(queue) = &self.queue else { return };
        self.pending.fetch_add(1, Ordering::SeqCst);
        if let Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) = queue.try_send(envelope)
        {
            self.pending.fetch_sub(1, Ordering::SeqCst);
        }
    }

    fn flush(&self, timeout: Duration) -> bool {
        let until = Instant::now() + timeout;
        while self.pending.load(Ordering::SeqCst) > 0 {
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    }
}
