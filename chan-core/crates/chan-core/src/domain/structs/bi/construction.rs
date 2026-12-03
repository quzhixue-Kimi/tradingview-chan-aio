// 笔构造与校验：集中创建、端点校验和冻结尾端状态逻辑。
use super::*;

impl CBi {
    /// 创建新笔（对齐 Python `CBi.__init__`）。
    pub fn new(idx: usize, begin_klc: &CKLine, end_klc: &CKLine, is_sure: bool) -> Result<Self> {
        debug_assert!(begin_klc.fx_type != FxType::Unknown);

        let direction = match begin_klc.fx_type {
            FxType::Bottom => Direction::Up,
            FxType::Top => Direction::Down,
            _ => {
                return Err(ChanError::Bi(
                    ErrCode::BiErr,
                    format!(
                        "无法确定笔方向: 起始点({}, {})，终点({}, {})",
                        begin_klc.high, begin_klc.low, end_klc.high, end_klc.low
                    ),
                ));
            }
        };

        let bi = CBi {
            idx,
            begin_klc_idx: begin_klc.idx,
            end_klc_idx: end_klc.idx,
            direction,
            typ: BiType::Strict,
            is_sure,
            used_to_be_sure: is_sure,
            sure_end: Vec::new(),
            seg_idx: None,
            parent_seg_idx: None,
            next_idx: None,
            detached_next_endpoint: None,
            bsp: None,
            cached_end_klu_idx: None,
            frozen_end_klu_idx: None,
            endpoint_cache: BiEndpointCache::default(),
            metric_cache: Cell::new(BiMetricCache::default()),
        };

        bi.check(begin_klc, end_klc)?;
        Ok(bi)
    }

    /// 校验笔方向与端点值是否一致。
    pub fn check(&self, begin_klc: &CKLine, end_klc: &CKLine) -> Result<()> {
        match self.direction {
            Direction::Up => {
                if begin_klc.low > end_klc.high {
                    return Err(ChanError::Bi(
                        ErrCode::BiErr,
                        format!(
                            "向上笔方向与端点值不一致: 起始低点 {} > 终点高点 {}",
                            begin_klc.low, end_klc.high
                        ),
                    ));
                }
            }
            Direction::Down => {
                if begin_klc.high < end_klc.low {
                    return Err(ChanError::Bi(
                        ErrCode::BiErr,
                        format!(
                            "向下笔方向与端点值不一致: 起始高点 {} < 终点低点 {}",
                            begin_klc.high, end_klc.low
                        ),
                    ));
                }
            }
        }

        Ok(())
    }

    /// 对应 Python `CBi.check_with_ctx()`，使用上下文校验端点。
    pub fn check_with_ctx(&self, ctx: &AnalysisCore) -> Result<()> {
        let begin_klc = ctx.get_kline(self.begin_klc_idx)?;
        let end_klc = ctx.get_kline(self.end_klc_idx)?;
        self.check(begin_klc, end_klc)
    }

    /// 冻结当前尾端状态，避免 `CKLine` 后续继续合并时影响笔尾读取。
    pub fn freeze_end_state(&mut self, ctx: &AnalysisCore) {
        if self.frozen_end_klu_idx.is_some() {
            return;
        }
        if let Some(idx) = self.cached_end_klu_idx {
            self.frozen_end_klu_idx = Some(idx);
        } else if let Ok(idx) = Self::end_peak_idx_for(ctx, self.end_klc_idx, self.direction) {
            self.frozen_end_klu_idx = Some(idx);
        }
        if self.refresh_hot_cache(ctx).is_err() {
            // 这里只做尽力预热；正式读取仍会回到当前上下文重新校验。
        }
    }

    /// 根据一根已脱离活跃列表的后继笔，生成只读端点事实。
    pub(crate) fn build_detached_next_endpoint(
        ctx: &AnalysisCore,
        next_bi: &CBi,
    ) -> Result<DetachedBiNextEndpoint> {
        Ok(DetachedBiNextEndpoint {
            idx: next_bi.idx,
            endpoint: next_bi.endpoint_snapshot(ctx)?,
        })
    }

    /// 记录已脱离活跃列表的后继笔端点事实。
    pub(crate) fn remember_detached_next_endpoint(&mut self, snapshot: DetachedBiNextEndpoint) {
        self.detached_next_endpoint = Some(snapshot);
    }

    /// 读取仍被 `next_idx` 指向的已脱离后继端点事实。
    pub(crate) fn detached_next_endpoint_snapshot(
        &self,
        next_idx: usize,
    ) -> Option<ElementEndpointSnapshot> {
        let snapshot = self.detached_next_endpoint?;
        if snapshot.idx == next_idx {
            Some(snapshot.endpoint)
        } else {
            None
        }
    }
}
