//! Staged production DAG, disk space estimator, CPU concurrency limiter, and
//! stale-revision write guard (ZK-21).

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ProductionGraphError {
    #[error("insufficient disk space: need {needed_mb} MB, available {available_mb} MB")]
    InsufficientDisk { needed_mb: u64, available_mb: u64 },
    #[error("stale worker revision {worker_rev} cannot overwrite active revision {active_rev}")]
    StaleRevisionWrite { worker_rev: i64, active_rev: i64 },
    #[error("cpu concurrency limit ({0}) reached")]
    ConcurrencyLimitReached(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PipelineStage {
    VoiceSynth,
    Align,
    SlideRender,
    Mux,
    MachineQc,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageNode {
    pub stage: PipelineStage,
    pub total_units: usize,
    pub done_units: usize,
}

/// Estimates required temporary disk space (MB) for voice + slide + mux staging (ZK-21).
pub fn estimate_required_disk_mb(unit_count: usize, page_count: usize) -> u64 {
    let voice_mb = (unit_count as u64) * 3;
    let video_mb = (page_count as u64) * 18;
    let mux_headroom_mb = 250;
    voice_mb + video_mb + mux_headroom_mb
}

pub fn check_disk_headroom(needed_mb: u64, available_mb: u64) -> Result<(), ProductionGraphError> {
    if available_mb < needed_mb {
        return Err(ProductionGraphError::InsufficientDisk {
            needed_mb,
            available_mb,
        });
    }
    Ok(())
}

/// Prevents an in-flight worker from an older revision from overwriting newer edits (ZK-21).
pub fn guard_active_revision(worker_rev: i64, active_rev: i64) -> Result<(), ProductionGraphError> {
    if worker_rev != active_rev {
        return Err(ProductionGraphError::StaleRevisionWrite {
            worker_rev,
            active_rev,
        });
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct ResourceLimiter {
    max_heavy_cpu_tasks: usize,
    active_heavy_cpu_tasks: usize,
}

impl ResourceLimiter {
    pub fn new(max_heavy_cpu_tasks: usize) -> Self {
        Self {
            max_heavy_cpu_tasks: max_heavy_cpu_tasks.max(1),
            active_heavy_cpu_tasks: 0,
        }
    }

    pub fn try_acquire(&mut self) -> Result<(), ProductionGraphError> {
        if self.active_heavy_cpu_tasks >= self.max_heavy_cpu_tasks {
            return Err(ProductionGraphError::ConcurrencyLimitReached(
                self.max_heavy_cpu_tasks,
            ));
        }
        self.active_heavy_cpu_tasks += 1;
        Ok(())
    }

    pub fn release(&mut self) {
        self.active_heavy_cpu_tasks = self.active_heavy_cpu_tasks.saturating_sub(1);
    }
}
