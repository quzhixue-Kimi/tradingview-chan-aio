// 线段构造与校验：集中 `new/check` 等基础生命周期逻辑。
use super::*;

impl<T: Element + ElementProvider> CSeg<T> {
    /// 创建线段（对齐 Python `CSeg.__init__`）。
    pub fn new(
        ctx: &AnalysisCore,
        id: usize,
        start_element_id: usize,
        end_element_id: usize,
        is_sure: bool,
        seg_dir: Option<Direction>,
        reason: SegReason,
    ) -> Result<Self> {
        let element_list = T::get_element_list(ctx);

        if start_element_id >= element_list.len() {
            return Err(crate::common::ChanError::Logic(
                crate::common::ErrCode::ElementIndexOutOfBounds,
                format!(
                    "创建线段时索引越界: start_element_id({})超出了element_list的长度({})",
                    start_element_id,
                    element_list.len()
                ),
            ));
        }

        if end_element_id >= element_list.len() {
            return Err(crate::common::ChanError::Logic(
                crate::common::ErrCode::ElementIndexOutOfBounds,
                format!(
                    "创建线段时索引越界: end_element_id({})超出了element_list的长度({})",
                    end_element_id,
                    element_list.len()
                ),
            ));
        }

        let start_element = &element_list[start_element_id];
        let end_element = &element_list[end_element_id];
        let start_endpoint = CSegEndpoint::from_element(ctx, start_element)?;
        let end_endpoint = CSegEndpoint::from_element(ctx, end_element)?;

        debug_assert!(
            start_element.idx() == 0 || start_element.dir() == end_element.dir() || !is_sure,
            "CSeg init assert failed: start_element.dir != end_element.dir for sure segment. Start ID: {}, End ID: {}",
            start_element.idx(),
            end_element.idx()
        );

        let determined_dir = seg_dir.unwrap_or_else(|| end_element.dir());
        let element_span = end_element_id.saturating_sub(start_element_id) + 1;

        let mut new_seg = Self {
            id,
            start_element_id,
            end_element_id,
            start_endpoint,
            end_endpoint,
            is_sure,
            used_to_be_sure: is_sure,
            dir: determined_dir,
            zs_lst: Vec::new(),
            multi_bi_zs_cache: SegMultiBiZsCache {
                ready: true,
                ..SegMultiBiZsCache::default()
            },
            eigen_fx: None,
            seg_idx: None,
            parent_seg_idx: None,
            next_idx: None,
            bsp: None,
            // `add_new_seg()` 紧接着就会把完整元素区间写入这里，提前按跨度预留可避免
            // 单周期热路径里再做一次 `reserve/grow`。
            element_list: Vec::with_capacity(element_span),
            reason,
            support_trend_line: None,
            resistance_trend_line: None,
            ele_inside_is_sure: false,
            last_eigen_third_element_idx: None,
            last_eigen_third_was_sure: false,
            metric_cache: Cell::new(SegMetricCache::default()),
            _phantom: PhantomData,
        };

        if (end_endpoint.element_idx - start_endpoint.element_idx).abs() < 2 {
            new_seg.is_sure = false;
        }

        new_seg.check(ctx)?;
        Ok(new_seg)
    }

    /// 校验线段基本约束（对齐 Python `CSeg.check`）。
    pub fn check(&self, _ctx: &AnalysisCore) -> Result<()> {
        if !self.is_sure {
            return Ok(());
        }

        if self.is_down() {
            if self.start_endpoint.begin_val < self.end_endpoint.end_val {
                return Err(crate::common::ChanError::Seg(
                    ErrCode::SegEndValueErr,
                    format!(
                        "下降线段 ({}) 起始点 {:.2} 应高于结束点 {:.2}",
                        self.id, self.start_endpoint.begin_val, self.end_endpoint.end_val
                    ),
                ));
            }
        } else if self.is_up() && self.start_endpoint.begin_val > self.end_endpoint.end_val {
            return Err(crate::common::ChanError::Seg(
                ErrCode::SegEndValueErr,
                format!(
                    "上升线段 ({}) 起始点 {:.2} 应低于结束点 {:.2}",
                    self.id, self.start_endpoint.begin_val, self.end_endpoint.end_val
                ),
            ));
        }

        if (self.end_endpoint.element_idx - self.start_endpoint.element_idx).abs() < 2 {
            return Err(crate::common::ChanError::Seg(
                ErrCode::SegLenErr,
                format!(
                    "线段 ({}) 长度 {} 不能小于2",
                    self.id,
                    (self.end_endpoint.element_idx - self.start_endpoint.element_idx).abs()
                ),
            ));
        }
        Ok(())
    }

    /// 记录中枢索引；与 Python 一样保持头插语义。
    pub fn add_zs(&mut self, zs_idx: usize) {
        self.zs_lst.insert(0, zs_idx);
    }

    /// 返回线段挂接的中枢索引切片。
    pub fn zs_indices(&self) -> &[usize] {
        &self.zs_lst
    }
}
