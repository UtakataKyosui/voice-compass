//! 軌跡を block ごとの位置にして、適用した値を記録する（`e02-spatial-trajectory` の
//! trajectory-render、Issue #58）。
//!
//! CLI の引数は知らない。

use std::io::Write;

use audio_core::Params;
use spatial_dsp::distance::distance_gain;
use trajectory::{Trajectory, seconds_of_frame};

use crate::convert::{PositionSource, RenderError};

/// 軌跡を評価し、block ごとに 1 行の JSON（JSON Lines）を `log` に書く。
#[derive(Debug)]
pub struct TrajectoryPositions<'a, W> {
    trajectory: &'a Trajectory,
    log: W,
    block_index: u64,
}

impl<'a, W: Write> TrajectoryPositions<'a, W> {
    /// `log` は呼び出し側が buffer を持つものを渡し、変換の後に flush する。
    pub const fn new(trajectory: &'a Trajectory, log: W) -> Self {
        Self {
            trajectory,
            log,
            block_index: 0,
        }
    }

    /// 書き終えた log を返す。
    pub fn into_log(self) -> W {
        self.log
    }
}

impl<W: Write> PositionSource for TrajectoryPositions<'_, W> {
    fn position(&mut self, start_frame: u64) -> Result<Params, RenderError> {
        let params = self.trajectory.position_at_frame(start_frame);
        // 値はすべて有限なので、そのまま JSON の数値になる。
        writeln!(
            self.log,
            "{{\"block_index\":{},\"start_frame\":{start_frame},\"time_s\":{},\
             \"azimuth_deg\":{},\"elevation_deg\":{},\"distance_m\":{},\"gain\":{}}}",
            self.block_index,
            seconds_of_frame(start_frame),
            params.azimuth_deg,
            params.elevation_deg,
            params.distance_m,
            distance_gain(params.distance_m),
        )
        .map_err(RenderError::PositionLog)?;
        self.block_index += 1;
        Ok(params)
    }
}

/// 軌跡を評価するだけで、記録しない。
pub(crate) struct Unlogged<'a>(pub(crate) &'a Trajectory);

impl PositionSource for Unlogged<'_> {
    fn position(&mut self, start_frame: u64) -> Result<Params, RenderError> {
        Ok(self.0.position_at_frame(start_frame))
    }
}
