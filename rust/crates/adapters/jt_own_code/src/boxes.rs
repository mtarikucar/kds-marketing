//! Which box a job runs in. A business's own code runs in the one on this server; what came from
//! another business runs away from it, each taking in a place of its own ([`crate::away`]). A run
//! changes nothing but what it answers, so when that place does not answer the job runs here, from
//! its start. What the code itself does wrong there never brings it here.

use std::sync::Arc;

use jt_own_box::job::Job;

use crate::away::Away;
use crate::closed::{Answer, Closed, Out};

#[derive(Clone)]
pub struct Boxes {
    here: Closed,
    away: Option<Arc<Away>>,
}

impl Boxes {
    pub fn new(here: Closed, away: Option<Away>) -> Boxes {
        Boxes {
            here,
            away: away.map(Arc::new),
        }
    }

    /// Runs `job` over `data`. `place`: the taking it is for; none for a business's own code.
    pub fn run(&self, place: Option<&str>, mut job: Job, data: &[u8], answer: Answer<'_>) -> Out {
        job.data = data.len();
        if let (Some(place), Some(away)) = (place, &self.away)
            && away.answers(place)
        {
            match away.run(place, &job, data, answer) {
                Ok(done) => return done,
                Err(why) => tracing::warn!(why, "a module runs here: its own place did not answer"),
            }
        }
        self.here.run(&job, data, answer)
    }
}

impl From<Closed> for Boxes {
    fn from(here: Closed) -> Boxes {
        Boxes::new(here, None)
    }
}
