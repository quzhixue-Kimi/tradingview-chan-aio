// 峰值索引：集中起止端点的峰值 KLU 定位逻辑。
use super::*;

impl CBi {
    /// 获取指定合并 K 线的起点峰值 K 线单元索引。
    pub fn begin_peak_idx_for(
        ctx: &AnalysisCore,
        klc_idx: usize,
        direction: Direction,
    ) -> Result<usize> {
        Self::begin_peak_idx_for_parts(&ctx.klcs, &ctx.klus, klc_idx, direction)
    }

    /// 获取指定合并 K 线的末端峰值 K 线单元索引。
    pub fn end_peak_idx_for(
        ctx: &AnalysisCore,
        klc_idx: usize,
        direction: Direction,
    ) -> Result<usize> {
        Self::end_peak_idx_for_parts(&ctx.klcs, &ctx.klus, klc_idx, direction)
    }

    /// 用切片计算指定 KLC 的峰值 KLU 索引，避免热路径整借上下文。
    fn peak_idx_for_parts(klc: &CKLine, klus: &[KLineUnit], is_high: bool) -> Result<usize> {
        if is_high {
            for klu_idx in (klc.klu_start_idx..=klc.klu_end_idx).rev() {
                let klu = klus.get(klu_idx).ok_or_else(|| {
                    ChanError::Logic(
                        ErrCode::ElementIndexOutOfBounds,
                        format!(
                            "索引越界：klu_idx({})超出了klus长度({})",
                            klu_idx,
                            klus.len()
                        ),
                    )
                })?;
                if klu.high == klc.high {
                    return Ok(klu.idx);
                }
            }
        } else {
            for klu_idx in (klc.klu_start_idx..=klc.klu_end_idx).rev() {
                let klu = klus.get(klu_idx).ok_or_else(|| {
                    ChanError::Logic(
                        ErrCode::ElementIndexOutOfBounds,
                        format!(
                            "索引越界：klu_idx({})超出了klus长度({})",
                            klu_idx,
                            klus.len()
                        ),
                    )
                })?;
                if klu.low == klc.low {
                    return Ok(klu.idx);
                }
            }
        }

        Err(ChanError::Logic(
            ErrCode::CommonError,
            "找不到极值K线单元".to_string(),
        ))
    }

    /// 使用 `klcs/klus` 切片获取起点峰值 KLU 索引。
    pub fn begin_peak_idx_for_parts(
        klcs: &[CKLine],
        klus: &[KLineUnit],
        klc_idx: usize,
        direction: Direction,
    ) -> Result<usize> {
        let begin_klc = klcs.get(klc_idx).ok_or_else(|| {
            ChanError::Logic(
                ErrCode::ElementIndexOutOfBounds,
                format!(
                    "索引越界：begin_klc_idx({})超出了klcs长度({})",
                    klc_idx,
                    klcs.len()
                ),
            )
        })?;
        let find_high_for_down_begin = direction == Direction::Down;
        Self::peak_idx_for_parts(begin_klc, klus, find_high_for_down_begin)
    }

    /// 使用 `klcs/klus` 切片获取末端峰值 KLU 索引。
    pub fn end_peak_idx_for_parts(
        klcs: &[CKLine],
        klus: &[KLineUnit],
        klc_idx: usize,
        direction: Direction,
    ) -> Result<usize> {
        let end_klc = klcs.get(klc_idx).ok_or_else(|| {
            ChanError::Logic(
                ErrCode::ElementIndexOutOfBounds,
                format!(
                    "索引越界：end_klc_idx({})超出了klcs长度({})",
                    klc_idx,
                    klcs.len()
                ),
            )
        })?;
        let find_high_for_up_end = direction == Direction::Up;
        Self::peak_idx_for_parts(end_klc, klus, find_high_for_up_end)
    }
}
