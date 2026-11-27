//! A site's queue as the window's Queue page shows it (the daemon's `GET /sites/<site>/queue`, from SHADE's
//! `queue --json`): each queue's jobs and the newest that failed.

use desk_core::queue;
use serde::Serialize;
use specta::Type;

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QueueCounts {
    pub queue: String,
    pub waiting: u32,
    pub in_flight: u32,
    pub failed: u32,
    pub finished: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FailedJob {
    pub id: String,
    pub queue: String,
    pub attempts: u32,
    /// As the job recorded it, this environment's secrets hidden by SHADE.
    pub error: Option<String>,
    pub failed_at: String,
    /// It delivers an event, which can be sent again.
    pub run_again: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QueueReport {
    pub since: String,
    pub queues: Vec<QueueCounts>,
    pub failed: Vec<FailedJob>,
}

impl From<queue::Report> for QueueReport {
    fn from(report: queue::Report) -> QueueReport {
        QueueReport {
            since: report.since,
            queues: report
                .queues
                .into_iter()
                .map(|each| QueueCounts {
                    queue: each.queue,
                    waiting: each.waiting,
                    in_flight: each.in_flight,
                    failed: each.failed,
                    finished: each.finished,
                })
                .collect(),
            failed: report
                .failed
                .into_iter()
                .map(|job| FailedJob {
                    id: job.id,
                    queue: job.queue,
                    attempts: job.attempts,
                    error: job.error,
                    failed_at: job.failed_at,
                    run_again: job.run_again,
                })
                .collect(),
        }
    }
}
