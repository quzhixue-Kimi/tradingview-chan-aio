// 引擎核心状态与执行循环实现
use crate::{
    AnalysisContext, CBi, CFreq, CSeg, CSegConfig, ChanConfig, Element, ElementProvider, KLineType,
    KLineUnit, SegProvider, ZSProvider,
    common::{ChanError, ErrCode, Result, SegType},
    domain::structs::{BspInfo, CKLine, CZS, EngineSnapshot, SegMultiBiZsCache},
    pipeline::{BiFinder, CSegListChan, KLineProcessor, ProcessKluResult, ZSList},
};
use serde::de::DeserializeOwned;

/// 单个元素的线段归属写回计划。
///
/// 该结构只复用热路径工作内存，不承载正式业务状态。
#[derive(Debug, Clone, Copy)]
pub(crate) struct SegIndexWritebackPlan {
    /// 元素在当前序列中的物理位置。
    element_pos: usize,
    /// 要写回的正式线段编号。
    seg_id: usize,
}

/// 线段归属写回热路径缓冲。
#[derive(Debug, Default)]
pub(crate) struct SegIndexWritebackScratch {
    /// 本轮待统一回写的元素归属。
    updates: Vec<SegIndexWritebackPlan>,
}

/// 单条线段的中枢附着更新计划。
#[derive(Debug, Clone)]
pub(crate) struct SegZsUpdatePlan {
    /// 目标线段索引。
    seg_idx: usize,
    /// 本轮是否要提升 `ele_inside_is_sure`。
    promote_ele_inside: bool,
    /// 该线段命中的中枢索引在平铺缓冲中的范围。
    zs_range: std::ops::Range<usize>,
    /// 该线段对应的多笔中枢缓存。
    multi_bi_zs_cache: SegMultiBiZsCache,
}

/// 单个中枢的字段写回计划。
#[derive(Debug, Clone, Copy)]
pub(crate) struct ZsElementUpdatePlan {
    /// 目标中枢索引。
    zs_idx: usize,
    /// 要写回的 `bi_in`。
    bi_in: Option<usize>,
    /// 要写回的 `bi_out`。
    bi_out: Option<usize>,
    /// 若需要重建 `element_list`，这里记录闭区间范围。
    element_range: Option<(usize, usize)>,
}

/// 中枢附着更新热路径缓冲。
#[derive(Debug, Default)]
pub(crate) struct ZsUpdateScratch {
    /// “线段 -> 中枢列表” 写回计划。
    seg_updates: Vec<SegZsUpdatePlan>,
    /// 平铺保存线段命中的中枢索引。
    seg_zs_flat: Vec<usize>,
    /// “中枢 -> bi_in / bi_out / element_list” 写回计划。
    element_updates: Vec<ZsElementUpdatePlan>,
    /// 单个中枢重建 `element_list` 时复用的缓冲。
    element_list_scratch: Vec<usize>,
}
/// 获取线段列表实例，对应 Python 的 get_seglist_instance
/// pychan/KLine/KLine_List.py: def get_seglist_instance(seg_config: CSegConfig, lv) -> CSegListComm
pub fn get_seglist_instance<T>(seg_config: CSegConfig, _lv: SegType) -> CSegListChan<T>
where
    T: Element + ElementProvider + SegProvider + Clone + DeserializeOwned,
{
    // pychan/KLine/KLine_List.py:
    // if seg_config.seg_algo == "chan":
    //     from Seg.SegListChan import CSegListChan
    //     return CSegListChan(seg_config, lv)
    // ... 忽略其他算法
    CSegListChan::new(seg_config, _lv)
}

/// 缠论引擎，负责处理 K 线、笔与线段，对应 Python 的 CKLine_List
/// pychan/KLine/KLine_List.py: class CKLine_List
pub struct ChanEngine {
    pub(crate) ctx: AnalysisContext,
    /// 配置信息
    /// pychan/KLine/KLine_List.py: self.config = conf
    pub config: ChanConfig,

    /// 笔查找器
    /// pychan/KLine/KLine_List.py: self.bi_list = CBiList(bi_conf=conf.bi_conf)
    pub(crate) bi_finder: BiFinder,

    /// 线段列表处理器
    /// pychan/KLine/KLine_List.py: self.seg_list: CSegListComm[CBi] = get_seglist_instance(seg_config=conf.seg_conf, lv=SEG_TYPE.BI)
    pub seg_list: CSegListChan<CBi>,

    /// 线段的线段列表处理器
    /// pychan/KLine/KLine_List.py: self.segseg_list: CSegListComm[CSeg[CBi]] = get_seglist_instance(seg_config=conf.seg_conf, lv=SEG_TYPE.SEG)
    pub segseg_list: CSegListChan<CSeg<CBi>>,

    /// K 线处理器
    pub kline_processor: KLineProcessor,

    /// 笔中枢列表
    /// pychan/KLine/KLine_List.py: self.zs_list = CZSList(zs_config=conf.zs_conf)
    pub bzs_list: ZSList<CBi>,

    /// 线段中枢列表
    /// pychan/KLine/KLine_List.py: self.segzs_list = CZSList(zs_config=conf.zs_conf)
    pub szs_list: ZSList<CSeg<CBi>>,

    /// 步骤计算标志（逐 Bar 是否计算虚笔）
    /// pychan/KLine/KLine_List.py: self.step_calculation = self.need_cal_step_by_step()
    pub step_calculation: bool,

    /// 最后一个确定线段的起始笔索引
    /// pychan/KLine/KLine_List.py: self.last_sure_seg_start_bi_idx = -1
    pub(crate) last_sure_seg_start_bi_idx: i32,

    /// 最后一个确定线段的线段起始笔索引
    /// pychan/KLine/KLine_List.py: self.last_sure_segseg_start_bi_idx = -1
    pub(crate) last_sure_segseg_start_bi_idx: i32,

    /// 自动快照：记录最近一次提交后的快照状态
    pub(crate) last_committed_state: Option<EngineSnapshot>,

    /// 线段归属写回热路径缓冲。
    pub(crate) seg_index_writeback_scratch: SegIndexWritebackScratch,

    /// 中枢附着更新热路径缓冲。
    pub(crate) zs_update_scratch: ZsUpdateScratch,
}

impl ChanEngine {
    /// 创建新的缠论引擎
    /// pychan/KLine/KLine_List.py: def __init__(self, kl_type, conf: CChanConfig)
    pub fn new(config: ChanConfig) -> Self {
        let mut ctx = AnalysisContext::default();

        // 创建并初始化指标模型，使用配置驱动
        let metric_models = Self::init_metric_models(&config);
        ctx.set_metric_models(metric_models);

        // 创建笔查找器
        let bi_finder = BiFinder::new(config.bi_config.clone());

        // 创建线段列表处理器
        let seg_list = get_seglist_instance(config.seg_config.clone(), SegType::Bi);

        // 创建线段的线段列表处理器
        let segseg_list = get_seglist_instance(config.seg_config.clone(), SegType::Seg);

        // 创建 K 线处理器
        let kline_processor =
            KLineProcessor::with_range_ratio(config.global_config.max_klc_range_ratio);

        // 创建笔中枢列表
        let bzs_list = ZSList::new(Some(config.zs_config.clone()));

        // 创建线段中枢列表
        let szs_list = ZSList::new(Some(config.zs_config.clone()));

        // 使用正式配置重置上下文内唯一一份 BSP 存储。
        ctx.reset_bsp_lists(
            config.bs_point_config.clone(),
            config.seg_bs_point_config.clone(),
        );

        // 创建引擎
        let mut engine = Self {
            ctx,
            config,
            bi_finder,
            seg_list,
            segseg_list,
            kline_processor,
            bzs_list,
            szs_list,
            step_calculation: false, // 稍后会设置正确的值
            last_sure_seg_start_bi_idx: -1,
            last_sure_segseg_start_bi_idx: -1,
            last_committed_state: None,
            seg_index_writeback_scratch: SegIndexWritebackScratch::default(),
            zs_update_scratch: ZsUpdateScratch::default(),
        };

        // 设置步骤计算标志
        engine.step_calculation = engine.need_cal_step_by_step();

        engine
    }

    /// 获取只读上下文
    pub fn context(&self) -> &AnalysisContext {
        &self.ctx
    }

    /// 获取可写上下文。
    pub(crate) fn context_mut(&mut self) -> &mut AnalysisContext {
        &mut self.ctx
    }

    /// 暴露 last_sure_seg_start_bi_idx，便于调试与对比。
    pub(crate) fn last_sure_seg_start_bi_idx(&self) -> i32 {
        self.last_sure_seg_start_bi_idx
    }

    /// 暴露 last_sure_segseg_start_bi_idx，便于调试与对比。
    pub(crate) fn last_sure_segseg_start_bi_idx(&self) -> i32 {
        self.last_sure_segseg_start_bi_idx
    }

    /// 返回 KLineProcessor 的内部状态，只读对比使用。
    pub(crate) fn kline_processor_state(&self) -> crate::KLineProcessorState {
        self.kline_processor.capture_state()
    }

    /// 按索引读取原始 K 线单元，对齐 Python `klu` 对象直接访问语义。
    pub fn klu(&self, idx: usize) -> Option<&KLineUnit> {
        self.ctx.klus.get(idx)
    }

    /// 按索引读取合并 K 线，对齐 Python `CKLine_List.__getitem__`。
    pub fn klc(&self, idx: usize) -> Option<&CKLine> {
        self.ctx.klcs.get(idx)
    }

    /// 读取 KLU 所属 KLC，对齐 Python `klu.klc`。
    pub fn klu_klc(&self, klu_idx: usize) -> Option<&CKLine> {
        let klc_idx = self.klu(klu_idx)?.parent_klc_idx?;
        self.klc(klc_idx)
    }

    /// 读取 KLC 覆盖的 KLU 切片，对齐 Python `klc.klu_list`。
    pub fn klc_klus(&self, klc_idx: usize) -> Option<&[KLineUnit]> {
        let klc = self.klc(klc_idx)?;
        if klc.klu_start_idx > klc.klu_end_idx || klc.klu_end_idx >= self.ctx.klus.len() {
            return None;
        }
        Some(&self.ctx.klus[klc.klu_start_idx..=klc.klu_end_idx])
    }

    /// 读取上一根合并 K 线。
    pub fn prev_klc(&self, klc_idx: usize) -> Option<&CKLine> {
        klc_idx.checked_sub(1).and_then(|idx| self.klc(idx))
    }

    /// 读取下一根合并 K 线。
    pub fn next_klc(&self, klc_idx: usize) -> Option<&CKLine> {
        self.klc(klc_idx + 1)
    }

    /// 按索引读取笔，对齐 Python `bi_list[idx]`。
    pub fn bi(&self, idx: usize) -> Option<&CBi> {
        self.ctx.bis.get(idx)
    }

    /// 读取上一笔。
    pub fn prev_bi(&self, bi_idx: usize) -> Option<&CBi> {
        bi_idx.checked_sub(1).and_then(|idx| self.bi(idx))
    }

    /// 读取下一笔，对齐 Python `bi.next`。
    pub fn next_bi(&self, bi_idx: usize) -> Option<&CBi> {
        let next_idx = self.bi(bi_idx)?.next_idx()?;
        self.bi(next_idx)
    }

    /// 读取笔的起始 KLC，对齐 Python `bi.begin_klc`。
    pub fn bi_begin_klc(&self, bi_idx: usize) -> Option<&CKLine> {
        self.klc(self.bi(bi_idx)?.begin_klc_idx)
    }

    /// 读取笔的结束 KLC，对齐 Python `bi.end_klc`。
    pub fn bi_end_klc(&self, bi_idx: usize) -> Option<&CKLine> {
        self.klc(self.bi(bi_idx)?.end_klc_idx)
    }

    /// 读取笔的起始 KLU，对齐 Python `bi.get_begin_klu()`。
    pub fn bi_begin_klu(&self, bi_idx: usize) -> Option<&KLineUnit> {
        self.bi(bi_idx)?.get_begin_klu(&self.ctx).ok()
    }

    /// 读取笔的结束 KLU，对齐 Python `bi.get_end_klu()`。
    pub fn bi_end_klu(&self, bi_idx: usize) -> Option<&KLineUnit> {
        self.bi(bi_idx)?.get_end_klu(&self.ctx).ok()
    }

    /// 读取笔所属线段，对齐 Python `bi.parent_seg`。
    pub fn bi_parent_seg(&self, bi_idx: usize) -> Option<&CSeg<CBi>> {
        let bi = self.bi(bi_idx)?;
        bi.get_parent_seg_idx()
            .or_else(|| bi.get_seg_idx())
            .and_then(|idx| self.seg(idx))
    }

    /// 读取笔尾部主 BSP，对齐 Python `bi.bsp` / `bsp_store_flat_dict[bi.idx]`。
    pub fn bi_bsp(&self, bi_idx: usize) -> Option<BspInfo> {
        self.ctx
            .with_bi_bsp(|bsp_list| bsp_list.stored_info_for_element(bi_idx))
    }

    /// 按索引读取线段，对齐 Python `seg_list[idx]`。
    pub fn seg(&self, idx: usize) -> Option<&CSeg<CBi>> {
        self.ctx.segs.get(idx)
    }

    /// 读取下一线段，对齐 Python `seg.next`。
    pub fn next_seg(&self, seg_idx: usize) -> Option<&CSeg<CBi>> {
        let next_idx = self.seg(seg_idx)?.next_idx()?;
        self.seg(next_idx)
    }

    /// 读取线段的起始笔，对齐 Python `seg.start_bi`。
    pub fn seg_start_bi(&self, seg_idx: usize) -> Option<&CBi> {
        self.bi(self.seg(seg_idx)?.start_element_id)
    }

    /// 读取线段的结束笔，对齐 Python `seg.end_bi`。
    pub fn seg_end_bi(&self, seg_idx: usize) -> Option<&CBi> {
        self.bi(self.seg(seg_idx)?.end_element_id)
    }

    /// 读取线段覆盖的笔列表，对齐 Python `seg.bi_list`。
    pub fn seg_bi_list(&self, seg_idx: usize) -> Vec<&CBi> {
        self.seg(seg_idx)
            .map(|seg| {
                seg.element_list
                    .iter()
                    .filter_map(|idx| self.bi(*idx))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 读取线段起始 KLU，对齐 Python `seg.get_begin_klu()`。
    pub fn seg_begin_klu(&self, seg_idx: usize) -> Option<&KLineUnit> {
        self.seg(seg_idx)?.get_begin_klu(&self.ctx).ok()
    }

    /// 读取线段结束 KLU，对齐 Python `seg.get_end_klu()`。
    pub fn seg_end_klu(&self, seg_idx: usize) -> Option<&KLineUnit> {
        self.seg(seg_idx)?.get_end_klu(&self.ctx).ok()
    }

    /// 读取线段挂接的笔中枢列表，对齐 Python `seg.zs_lst`。
    pub fn seg_zs_list(&self, seg_idx: usize) -> Vec<&CZS<CBi>> {
        self.seg(seg_idx)
            .map(|seg| seg.zs_lst.iter().filter_map(|idx| self.zs(*idx)).collect())
            .unwrap_or_default()
    }

    /// 读取线段所属的上级线段，对齐 Python `seg.parent_seg`。
    pub fn seg_parent_seg(&self, seg_idx: usize) -> Option<&CSeg<CSeg<CBi>>> {
        let seg = self.seg(seg_idx)?;
        seg.get_parent_seg_idx()
            .or_else(|| seg.get_seg_idx())
            .and_then(|idx| self.segseg(idx))
    }

    /// 读取线段尾部主 BSP，对齐 Python `seg.bsp` / `seg_bs_point_lst.bsp_store_flat_dict[seg.idx]`。
    pub fn seg_bsp(&self, seg_idx: usize) -> Option<BspInfo> {
        self.ctx
            .with_seg_bsp(|bsp_list| bsp_list.stored_info_for_element(seg_idx))
    }

    /// 按索引读取“线段的线段”，对齐 Python `segseg_list[idx]`。
    pub fn segseg(&self, idx: usize) -> Option<&CSeg<CSeg<CBi>>> {
        self.ctx.segs_seg.get(idx)
    }

    /// 读取下一条“线段的线段”。
    pub fn next_segseg(&self, segseg_idx: usize) -> Option<&CSeg<CSeg<CBi>>> {
        let next_idx = self.segseg(segseg_idx)?.next_idx()?;
        self.segseg(next_idx)
    }

    /// 读取上级线段的起始线段。
    pub fn segseg_start_seg(&self, segseg_idx: usize) -> Option<&CSeg<CBi>> {
        self.seg(self.segseg(segseg_idx)?.start_element_id)
    }

    /// 读取上级线段的结束线段。
    pub fn segseg_end_seg(&self, segseg_idx: usize) -> Option<&CSeg<CBi>> {
        self.seg(self.segseg(segseg_idx)?.end_element_id)
    }

    /// 读取上级线段覆盖的线段列表。
    pub fn segseg_seg_list(&self, segseg_idx: usize) -> Vec<&CSeg<CBi>> {
        self.segseg(segseg_idx)
            .map(|segseg| {
                segseg
                    .element_list
                    .iter()
                    .filter_map(|idx| self.seg(*idx))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 读取上级线段挂接的线段中枢列表，对齐 Python `segseg.zs_lst`。
    pub fn segseg_zs_list(&self, segseg_idx: usize) -> Vec<&CZS<CSeg<CBi>>> {
        self.segseg(segseg_idx)
            .map(|segseg| {
                segseg
                    .zs_lst
                    .iter()
                    .filter_map(|idx| self.segzs(*idx))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 按索引读取笔中枢，对齐 Python `zs_list[idx]`。
    pub fn zs(&self, idx: usize) -> Option<&CZS<CBi>> {
        self.ctx.bzs.get(idx)
    }

    /// 读取笔中枢起始笔，对齐 Python `zs.begin_bi`。
    pub fn zs_begin_bi(&self, zs_idx: usize) -> Option<&CBi> {
        self.bi(self.zs(zs_idx)?.begin_element_id)
    }

    /// 读取笔中枢结束笔，对齐 Python `zs.end_bi`。
    pub fn zs_end_bi(&self, zs_idx: usize) -> Option<&CBi> {
        self.bi(self.zs(zs_idx)?.end_element_id)
    }

    /// 读取进入笔中枢的笔，对齐 Python `zs.get_bi_in()` / `zs.bi_in`。
    pub fn zs_bi_in(&self, zs_idx: usize) -> Option<&CBi> {
        let bi_idx = self.zs(zs_idx)?.bi_in_id?;
        self.bi(bi_idx)
    }

    /// 读取离开笔中枢的笔，对齐 Python `zs.bi_out`。
    pub fn zs_bi_out(&self, zs_idx: usize) -> Option<&CBi> {
        let bi_idx = self.zs(zs_idx)?.bi_out_id?;
        self.bi(bi_idx)
    }

    /// 读取笔中枢覆盖的笔列表，对齐 Python `zs.bi_lst`。
    pub fn zs_bi_list(&self, zs_idx: usize) -> Vec<&CBi> {
        self.zs(zs_idx)
            .map(|zs| {
                zs.element_list
                    .iter()
                    .filter_map(|idx| self.bi(*idx))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 读取合并产生的子笔中枢列表，对齐 Python `zs.sub_zs_lst`。
    pub fn zs_sub_zs_list(&self, zs_idx: usize) -> Option<&[CZS<CBi>]> {
        Some(self.zs(zs_idx)?.sub_zs_lst.as_slice())
    }

    /// 按索引读取线段中枢，对齐 Python `segzs_list[idx]`。
    pub fn segzs(&self, idx: usize) -> Option<&CZS<CSeg<CBi>>> {
        self.ctx.szs.get(idx)
    }

    /// 读取线段中枢起始线段。
    pub fn segzs_begin_seg(&self, segzs_idx: usize) -> Option<&CSeg<CBi>> {
        self.seg(self.segzs(segzs_idx)?.begin_element_id)
    }

    /// 读取线段中枢结束线段。
    pub fn segzs_end_seg(&self, segzs_idx: usize) -> Option<&CSeg<CBi>> {
        self.seg(self.segzs(segzs_idx)?.end_element_id)
    }

    /// 读取进入线段中枢的线段。
    pub fn segzs_seg_in(&self, segzs_idx: usize) -> Option<&CSeg<CBi>> {
        let seg_idx = self.segzs(segzs_idx)?.bi_in_id?;
        self.seg(seg_idx)
    }

    /// 读取离开线段中枢的线段。
    pub fn segzs_seg_out(&self, segzs_idx: usize) -> Option<&CSeg<CBi>> {
        let seg_idx = self.segzs(segzs_idx)?.bi_out_id?;
        self.seg(seg_idx)
    }

    /// 读取线段中枢覆盖的线段列表。
    pub fn segzs_seg_list(&self, segzs_idx: usize) -> Vec<&CSeg<CBi>> {
        self.segzs(segzs_idx)
            .map(|zs| {
                zs.element_list
                    .iter()
                    .filter_map(|idx| self.seg(*idx))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 读取合并产生的子线段中枢列表。
    pub fn segzs_sub_zs_list(&self, segzs_idx: usize) -> Option<&[CZS<CSeg<CBi>>]> {
        Some(self.segzs(segzs_idx)?.sub_zs_lst.as_slice())
    }

    /// 读取 BSP 所在 KLU，对齐 Python `bsp.klu`。
    pub fn bsp_klu(&self, info: &BspInfo) -> Option<&KLineUnit> {
        self.klu(info.klu_idx)
    }

    /// 读取笔级 BSP 所在笔，对齐 Python `bsp.bi`。
    pub fn bsp_bi(&self, info: &BspInfo) -> Option<&CBi> {
        if info.is_segbsp {
            None
        } else {
            self.bi(info.bi_idx())
        }
    }

    /// 读取线段级 BSP 所在线段，对齐 Python `bsp.bi` 在 seg BSP 中指向线段对象。
    pub fn bsp_seg(&self, info: &BspInfo) -> Option<&CSeg<CBi>> {
        if info.is_segbsp {
            self.seg(info.seg_idx())
        } else {
            None
        }
    }

    /// 处理单根基础 K 线
    pub(crate) fn on_bar(&mut self, klu: &KLineUnit) -> Result<()> {
        // 设置指标数据
        let mut klu_with_metrics = klu.clone();
        if let Some(ref mut metric_models) = self.ctx.metric_models {
            klu_with_metrics.set_metric(metric_models)?;
        }

        // 1. 处理 K 线单元，产生合并 K 线与分型
        let process_result = self
            .kline_processor
            .process_klu(&mut self.ctx, klu_with_metrics)?;

        // 2. 根据合并 K 线结果驱动笔查找器
        // 对齐 Python: trigger_step=false 时，逐Bar阶段不计算虚笔
        let cal_virtual = self.step_calculation;
        let bi_changed = match process_result {
            ProcessKluResult::NewKlcCreated {
                new_klc_idx,
                confirmed_klc_idx,
            } => {
                // 对应 bi_list.update_bi(lst[-2], lst[-1], step_calculation)
                self.bi_finder.update_bi(
                    &mut self.ctx,
                    confirmed_klc_idx,
                    new_klc_idx,
                    cal_virtual,
                )?
            }
            ProcessKluResult::Merged { klc_idx } => {
                // 仅在逐步计算模式下才尝试虚笔更新
                if cal_virtual {
                    self.bi_finder
                        .try_add_virtual_bi(&mut self.ctx, klc_idx, true)?
                } else {
                    false
                }
            }
            ProcessKluResult::FirstKlc { klc_idx } => {
                // 首根KLC，仍遵循 cal_virtual 开关
                self.bi_finder
                    .update_bi(&mut self.ctx, klc_idx, klc_idx, cal_virtual)?
            }
        };

        // 3. 处理线段查找逻辑
        // 当笔发生变化且配置要求每步计算时，更新线段、中枢和买卖点
        if bi_changed && self.step_calculation {
            self.cal_seg_and_zs()?;
        }

        Ok(())
    }

    /// pychan 语义别名：对应 `CKLine_List.add_single_klu()`。
    pub fn add_single_klu(&mut self, klu: &KLineUnit) -> Result<()> {
        self.on_bar(klu)
    }

    /// 计算线段、中枢与买卖点
    /// pychan/KLine/KLine_List.py: def cal_seg_and_zs(self)
    pub(crate) fn cal_seg_and_zs(&mut self) -> Result<()> {
        // Python: if not self.step_calculation:
        //             self.bi_list.try_add_virtual_bi(self.lst[-1])
        if !self.step_calculation {
            let last_klc_idx = self.ctx.klcs.len() - 1;
            self.bi_finder
                .try_add_virtual_bi(&mut self.ctx, last_klc_idx, false)?;
        }

        // 1. 计算最后一个确定线段的起始笔索引
        // Python: self.last_sure_seg_start_bi_idx = cal_seg(self.bi_list, self.seg_list, self.last_sure_seg_start_bi_idx)
        // 注意：这里不需要调用self.seg_list.update，因为cal_seg内部会调用
        self.last_sure_seg_start_bi_idx = Self::cal_seg::<CBi>(
            &mut self.seg_list,
            &mut self.ctx,
            self.last_sure_seg_start_bi_idx,
            &mut self.seg_index_writeback_scratch,
        )?;

        // 2. 计算笔中枢并更新线段中枢关系
        // Python:
        // self.zs_list.cal_bi_zs(self.bi_list, self.seg_list)
        // update_zs_in_seg(self.bi_list, self.seg_list, self.zs_list)
        self.bzs_list.cal_bi_zs(&mut self.ctx)?;
        Self::update_zs_in_seg::<CBi>(&mut self.ctx, true, &mut self.zs_update_scratch)?;

        // 3. 计算线段的线段起始索引
        // Python: self.last_sure_segseg_start_bi_idx = cal_seg(self.seg_list, self.segseg_list, self.last_sure_segseg_start_bi_idx)
        self.last_sure_segseg_start_bi_idx = Self::cal_seg::<CSeg<CBi>>(
            &mut self.segseg_list,
            &mut self.ctx,
            self.last_sure_segseg_start_bi_idx,
            &mut self.seg_index_writeback_scratch,
        )?;

        // 4. 计算线段中枢并更新线段线段中的中枢关系
        // Python:
        // self.segzs_list.cal_bi_zs(self.seg_list, self.segseg_list)
        // update_zs_in_seg(self.seg_list, self.segseg_list, self.segzs_list)
        self.szs_list.cal_bi_zs(&mut self.ctx)?;
        Self::update_zs_in_seg::<CSeg<CBi>>(&mut self.ctx, true, &mut self.zs_update_scratch)?;

        // 5. 计算买卖点
        // Python: self.seg_bs_point_lst.cal(...); self.bs_point_lst.cal(...)
        self.ctx.recalc_seg_bsp()?;
        self.ctx.recalc_bi_bsp()?;

        Ok(())
    }

    /// 计算线段（静态内部实现）
    /// pychan/KLine/KLine_List.py: def cal_seg(bi_list, seg_list: CSegListComm, last_sure_seg_start_bi_idx)
    fn cal_seg<T>(
        chan_list: &mut CSegListChan<T>,
        ctx: &mut AnalysisContext,
        last_sure_seg_start_bi_idx: i32,
        scratch: &mut SegIndexWritebackScratch,
    ) -> Result<i32>
    where
        T: Element + ElementProvider + SegProvider + Clone + DeserializeOwned,
    {
        // 1. 更新线段列表
        chan_list.update(ctx)?;

        // 2. 如果线段列表为空，设置所有元素的线段索引为 0
        // Python: if len(seg_list) == 0:
        //             for bi in bi_list:
        //                 bi.set_seg_idx(0)
        //             return -1
        let segments = T::get_seg_list(ctx);
        if segments.is_empty() {
            let elements_mut = T::get_element_list_mut(ctx);
            for element in elements_mut.iter_mut() {
                element.set_seg_idx(Some(0));
            }
            return Ok(-1);
        }

        // 3. 收集需要修改的元素数据
        scratch.updates.clear();
        let mut new_last_sure_seg_start_bi_idx = -1;

        {
            // 读取阶段 - 只读不写
            let elements = T::get_element_list(ctx);

            if elements.is_empty() {
                return Ok(-1);
            }

            // 从最后一个元素开始逆序处理
            let mut bi_idx = elements.len() as i32 - 1;
            let mut cur_seg_idx = segments.len() - 1;

            while bi_idx >= 0 {
                let bi_idx_usize = bi_idx as usize;
                let bi = &elements[bi_idx_usize];

                // 检查是否跳过元素
                if bi.get_seg_idx().is_some() && bi.idx() < last_sure_seg_start_bi_idx {
                    break;
                }

                // 获取当前段信息
                let cur_seg = &segments[cur_seg_idx];
                let end_bi = &elements[cur_seg.end_element_id];

                // 如果元素索引大于当前段的结束元素索引
                if bi.idx() > end_bi.idx() {
                    scratch.updates.push(SegIndexWritebackPlan {
                        element_pos: bi_idx_usize,
                        seg_id: cur_seg.id + 1,
                    });
                    bi_idx -= 1;
                    continue;
                }

                // 如果元素索引小于当前段的起始元素索引
                let start_bi = &elements[cur_seg.start_element_id];
                if bi.idx() < start_bi.idx() {
                    // 查找前一个段
                    if cur_seg_idx > 0 {
                        cur_seg_idx -= 1;
                        continue;
                    } else {
                        return Err(ChanError::Logic(
                            ErrCode::CommonError,
                            format!(
                                "笔 {} 在第一个线段 {} 之前，无法找到前序线段",
                                bi.idx(),
                                segments[0].id
                            ),
                        ));
                    }
                }

                // 设置元素的段索引
                scratch.updates.push(SegIndexWritebackPlan {
                    element_pos: bi_idx_usize,
                    seg_id: cur_seg.id,
                });
                bi_idx -= 1;
            }

            // 查找最后一个确定的段
            for seg_idx in (0..segments.len()).rev() {
                let seg = &segments[seg_idx];
                if seg.is_sure() {
                    let start_bi = &elements[seg.start_element_id];
                    new_last_sure_seg_start_bi_idx = start_bi.idx();
                    break;
                }
            }
        }

        // 4. 应用修改
        let elements_mut = T::get_element_list_mut(ctx);
        for update in &scratch.updates {
            if update.element_pos < elements_mut.len() {
                elements_mut[update.element_pos].set_seg_idx(Some(update.seg_id));
            }
        }

        Ok(new_last_sure_seg_start_bi_idx)
    }

    /// 更新中枢在线段内，静态方法避免借用冲突
    pub(crate) fn update_zs_in_seg<T>(
        ctx: &mut AnalysisContext,
        promote_ele_inside: bool,
        scratch: &mut ZsUpdateScratch,
    ) -> Result<()>
    where
        T: Element + ElementProvider + SegProvider + ZSProvider,
    {
        scratch.seg_updates.clear();
        scratch.seg_zs_flat.clear();
        scratch.element_updates.clear();
        let mut min_touched_zs_idx: Option<usize> = None;

        {
            // 读取阶段 - 只读取不修改
            let segments = T::get_seg_list(ctx);
            let elements = T::get_element_list(ctx);
            let zs_list = T::get_zs_list(ctx);

            let mut sure_seg_cnt = 0;
            let mut seg_idx = segments.len();

            // Python: seg_idx = len(seg_list) - 1
            //         while seg_idx >= 0:
            while seg_idx > 0 {
                seg_idx -= 1;
                let seg = &segments[seg_idx];

                // Python: if seg.ele_inside_is_sure: break
                if seg.ele_inside_is_sure {
                    break;
                }

                // Python: if seg.is_sure: sure_seg_cnt += 1
                if seg.is_sure() {
                    sure_seg_cnt += 1;
                }

                // 获取段的起始K线单元索引
                let start_element = &elements[seg.start_element_id];
                let start_klu = start_element.get_begin_klu(ctx)?;
                let start_klu_idx = start_klu.idx;

                // 缓存对当前段的更新
                let flat_begin = scratch.seg_zs_flat.len();
                let mut first_multi_bi_zs = None;
                let mut final_multi_bi_zs = None;
                let mut multi_bi_zs_count = 0usize;
                let mut zs_idx = zs_list.len();

                // 从后向前遍历中枢列表
                // Python: _zs_idx = len(zs_list) - 1
                //         while _zs_idx >= 0:
                while zs_idx > 0 {
                    zs_idx -= 1;
                    let zs = &zs_list[zs_idx];

                    // Python: if zs.end.idx < seg.start_bi.get_begin_klu().idx: break
                    if zs.end_klu_id < start_klu_idx {
                        break;
                    }

                    min_touched_zs_idx = Some(match min_touched_zs_idx {
                        Some(existing) => existing.min(zs_idx),
                        None => zs_idx,
                    });

                    // Python: if zs.is_inside(seg):
                    //             seg.add_zs(zs)
                    let seg_begin_idx = seg.start_element_id as i32;
                    let seg_end_idx = seg.end_element_id as i32;

                    if zs.is_inside(seg_begin_idx, seg_end_idx) {
                        scratch.seg_zs_flat.push(zs_idx);
                        if !zs.is_one_bi_zs_fast() {
                            if final_multi_bi_zs.is_none() {
                                final_multi_bi_zs = Some(zs_idx);
                            }
                            first_multi_bi_zs = Some(zs_idx);
                            multi_bi_zs_count += 1;
                        }
                    }
                }

                // 记录需要更新的段信息
                scratch.seg_zs_flat[flat_begin..].reverse();
                scratch.seg_updates.push(SegZsUpdatePlan {
                    seg_idx,
                    promote_ele_inside: sure_seg_cnt > 2 && !seg.ele_inside_is_sure,
                    zs_range: flat_begin..scratch.seg_zs_flat.len(),
                    multi_bi_zs_cache: SegMultiBiZsCache {
                        ready: true,
                        first_idx: first_multi_bi_zs,
                        final_idx: final_multi_bi_zs,
                        count: multi_bi_zs_count,
                    },
                });
            }
        }

        // 应用修改阶段
        // 1. 更新段中的中枢列表
        for plan in &scratch.seg_updates {
            let zs_indices = &scratch.seg_zs_flat[plan.zs_range.clone()];
            let segs_mut = T::get_seg_list_mut(ctx);
            if segs_mut[plan.seg_idx].zs_lst != zs_indices {
                segs_mut[plan.seg_idx].zs_lst.clear();
                segs_mut[plan.seg_idx].zs_lst.extend_from_slice(zs_indices);
            }
            segs_mut[plan.seg_idx].multi_bi_zs_cache = plan.multi_bi_zs_cache;
            if promote_ele_inside && plan.promote_ele_inside {
                segs_mut[plan.seg_idx].ele_inside_is_sure = true;
            }
        }

        // 2. 更新中枢的bi_in, bi_out和bi_lst
        {
            let elements = T::get_element_list(ctx);
            let zs_list = T::get_zs_list(ctx);
            let last_element_idx = elements.len().saturating_sub(1);
            let has_elements = !elements.is_empty();
            let touched_start = min_touched_zs_idx.unwrap_or(zs_list.len());

            scratch
                .element_updates
                .reserve(zs_list.len().saturating_sub(touched_start));
            for zs_idx in touched_start..zs_list.len() {
                if let Some(zs) = zs_list.get(zs_idx) {
                    let bi_in = if zs.begin_element_id > 0 {
                        let idx = zs.begin_element_id - 1;
                        if idx <= last_element_idx {
                            Some(idx)
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    // Python: if zs.end_bi.idx+1 < len(bi_list): zs.set_bi_out(bi_list[zs.end_bi.idx+1])
                    // 若下一个元素存在则更新 bi_out，否则保留原值（Python 不会清空旧值）
                    let bi_out_candidate = zs.end_element_id + 1;
                    let mut bi_out = zs.bi_out_id;
                    if bi_out_candidate < elements.len() {
                        bi_out = Some(bi_out_candidate);
                    }

                    let (begin_id, end_id, expected_len, expected_first, expected_last) =
                        if has_elements {
                            let begin_id = zs.begin_element_id.min(last_element_idx);
                            let end_id = zs.end_element_id.min(last_element_idx);
                            let expected_len = if begin_id <= end_id {
                                end_id - begin_id + 1
                            } else {
                                0
                            };
                            let expected_first =
                                (expected_len > 0).then(|| elements[begin_id].idx() as usize);
                            let expected_last =
                                (expected_len > 0).then(|| elements[end_id].idx() as usize);
                            (
                                begin_id,
                                end_id,
                                expected_len,
                                expected_first,
                                expected_last,
                            )
                        } else {
                            (0, 0, 0, None, None)
                        };

                    let bi_out_changed = zs.bi_out_id != bi_out;
                    let bi_in_changed = zs.bi_in_id != bi_in;
                    let element_list_changed = zs.element_list.len() != expected_len
                        || zs.element_list.first().copied() != expected_first
                        || zs.element_list.last().copied() != expected_last;

                    if !bi_in_changed && !bi_out_changed && !element_list_changed {
                        continue;
                    }

                    let element_range = if element_list_changed {
                        if expected_len > 0 {
                            Some((begin_id, end_id))
                        } else {
                            Some((0, 0))
                        }
                    } else {
                        None
                    };

                    scratch.element_updates.push(ZsElementUpdatePlan {
                        zs_idx,
                        bi_in,
                        bi_out,
                        element_range,
                    });
                }
            }
        }

        for update in &scratch.element_updates {
            let rebuilt_element_list = if let Some((begin_id, end_id)) = update.element_range {
                scratch.element_list_scratch.clear();
                if begin_id <= end_id {
                    let elements = T::get_element_list(ctx);
                    scratch
                        .element_list_scratch
                        .reserve(end_id.saturating_sub(begin_id) + 1);
                    for element_id in begin_id..=end_id {
                        if let Some(element) = elements.get(element_id) {
                            scratch.element_list_scratch.push(element.idx() as usize);
                        }
                    }
                }
                Some(scratch.element_list_scratch.clone())
            } else {
                None
            };

            if let Some(zs) = T::get_zs_list_mut(ctx).get_mut(update.zs_idx) {
                zs.bi_in_id = update.bi_in;
                zs.bi_out_id = update.bi_out;
                if let Some(element_list) = rebuilt_element_list {
                    zs.element_list = element_list;
                }
            }
        }

        Ok(())
    }

    /// 返回全部笔买卖点，顺序为从旧到新。
    pub(crate) fn bi_bsp_infos(&self) -> Vec<BspInfo> {
        self.ctx.bi_bsp_infos()
    }

    /// pychan 语义别名：返回 `bs_point_lst.getSortedBspList()` 对应的主 BSP 结果。
    pub fn get_bsp_list(&self) -> Vec<BspInfo> {
        self.bi_bsp_infos()
    }

    /// 返回全部线段买卖点，顺序为从旧到新。
    pub(crate) fn seg_bsp_infos(&self) -> Vec<BspInfo> {
        self.ctx.seg_bsp_infos()
    }

    /// pychan 语义别名：返回 `seg_bs_point_lst.getSortedBspList()` 对应的主 BSP 结果。
    pub fn get_seg_bsp_list(&self) -> Vec<BspInfo> {
        self.seg_bsp_infos()
    }

    /// Main BSPs plus hidden T1/T1P anchors. Duplicate elements represent
    /// distinct point slots; filter is_target for trading candidates.
    pub fn bi_bsp_infos_with_t1_anchors(&self) -> Vec<BspInfo> {
        self.ctx.bi_bsp_infos_with_t1_anchors()
    }

    /// Segment-level BSPs plus hidden T1/T1P anchors.
    pub fn seg_bsp_infos_with_t1_anchors(&self) -> Vec<BspInfo> {
        self.ctx.seg_bsp_infos_with_t1_anchors()
    }

    /// 返回最新一条笔买卖点；热路径仅读取最新 BSP，避免为单条状态构造全量列表。
    pub(crate) fn latest_bi_bsp_info(&self) -> Option<BspInfo> {
        self.ctx.latest_bi_bsp_info()
    }

    /// 语义明确的单条入口：返回最新一条主 BSP 结果。
    pub fn latest_bsp(&self) -> Option<BspInfo> {
        self.latest_bi_bsp_info()
    }

    /// 返回最新一条线段买卖点；热路径仅读取最新 BSP，避免为单条状态构造全量列表。
    pub(crate) fn latest_seg_bsp_info(&self) -> Option<BspInfo> {
        self.ctx.latest_seg_bsp_info()
    }

    /// 语义明确的单条入口：返回最新一条线段级主 BSP 结果。
    pub fn latest_seg_bsp(&self) -> Option<BspInfo> {
        self.latest_seg_bsp_info()
    }

    /// 返回笔买卖点数量。
    pub fn bi_bsp_count(&self) -> usize {
        self.ctx.bi_bsp_count()
    }

    /// 返回线段买卖点数量。
    pub fn seg_bsp_count(&self) -> usize {
        self.ctx.seg_bsp_count()
    }

    /// 从笔级 2/3 类买卖点快照直接读取关联的一类买卖点。
    pub fn get_relate_bsp1(&self, info: &BspInfo) -> Option<BspInfo> {
        self.ctx.bi_bsp_related_bsp1_info(info)
    }

    /// 兼容旧命名：从笔级 2/3 类买卖点快照直接读取关联的一类买卖点。
    pub(crate) fn bi_bsp_related_bsp1_info(&self, info: &BspInfo) -> Option<BspInfo> {
        self.get_relate_bsp1(info)
    }

    /// 从线段级 2/3 类买卖点快照直接读取关联的一类买卖点。
    pub fn get_seg_relate_bsp1(&self, info: &BspInfo) -> Option<BspInfo> {
        self.ctx.seg_bsp_related_bsp1_info(info)
    }

    /// 兼容旧命名：从线段级 2/3 类买卖点快照直接读取关联的一类买卖点。
    pub(crate) fn seg_bsp_related_bsp1_info(&self, info: &BspInfo) -> Option<BspInfo> {
        self.get_seg_relate_bsp1(info)
    }

    /// 返回笔买卖点最后稳定的 KLU 索引。
    pub(crate) fn bi_bsp_last_stable_klu_index(&self) -> i32 {
        self.ctx.bi_bsp_last_stable_klu_index()
    }

    /// pychan 语义别名：返回 `bs_point_lst.last_sure_pos`。
    pub(crate) fn bsp_last_sure_pos(&self) -> i32 {
        self.ctx.bi_bsp_last_sure_pos()
    }

    /// pychan 语义别名：返回 `seg_bs_point_lst.last_sure_pos`。
    pub(crate) fn seg_bsp_last_sure_pos(&self) -> i32 {
        self.ctx.seg_bsp_last_sure_pos()
    }

    /// 返回最新笔买卖点对应的源元素索引。
    pub(crate) fn latest_bi_bsp_source_index(&self) -> Option<usize> {
        self.ctx.latest_bi_bsp_source_index()
    }

    /// 基于当前笔序列刷新本级派生结构（窗口递归路径复用）。
    ///
    /// `finalized` 当前仅用于兼容旧调用约定：主流程仍统一执行一次完整派生刷新。
    pub(crate) fn refresh_local_bi_level_structures_from_current_bis(
        &mut self,
        _finalized: bool,
    ) -> Result<()> {
        self.cal_seg_and_zs()
    }
}

pub fn freq_to_kl_type(freq: &CFreq) -> KLineType {
    freq.to_kl_type()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ChanConfig, KLineType, KLineUnit, MetricModelEnum};
    use chrono::NaiveDateTime;
    use csv::ReaderBuilder;
    use std::path::PathBuf;

    fn load_real_bars(limit: usize) -> Vec<KLineUnit> {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let csv_path = std::env::var_os("CHAN_FIXTURE_CSV")
            .map(PathBuf::from)
            .unwrap_or_else(|| manifest_dir.join("../../test_data/klu_1m.csv"));

        let mut reader = ReaderBuilder::new()
            .has_headers(true)
            .from_path(&csv_path)
            .expect("open klu csv");

        let mut bars = Vec::new();
        for (idx, record) in reader.records().enumerate() {
            let record = record.expect("read csv record");
            let time_str = record.get(0).expect("time col");
            let open = record
                .get(1)
                .expect("open col")
                .parse::<f64>()
                .expect("open parse");
            let high = record
                .get(2)
                .expect("high col")
                .parse::<f64>()
                .expect("high parse");
            let low = record
                .get(3)
                .expect("low col")
                .parse::<f64>()
                .expect("low parse");
            let close = record
                .get(4)
                .expect("close col")
                .parse::<f64>()
                .expect("close parse");

            let timestamp = NaiveDateTime::parse_from_str(time_str, "%Y-%m-%d %H:%M:%S")
                .expect("parse time")
                .and_utc()
                .timestamp_nanos_opt()
                .expect("timestamp nanos");

            let klu = KLineUnit::new(
                idx,
                CFreq::from_kl_type(KLineType::Min1),
                timestamp,
                open,
                high,
                low,
                close,
                None,
                true,
            )
            .expect("build klu");
            bars.push(klu);

            if limit > 0 && bars.len() >= limit {
                break;
            }
        }

        bars
    }

    #[test]
    fn segments_consistent_when_reprocessed() {
        let config = ChanConfig::default();
        let mut engine = ChanEngine::new(config.clone());

        let bars = load_real_bars(8000);
        assert!(bars.len() > 3000, "insufficient data for test");

        for bar in &bars {
            engine.on_bar(bar).expect("process bar");
        }

        let mut replay = ChanEngine::new(config);
        for bar in &bars {
            replay.on_bar(bar).expect("replay bar");
        }

        assert_eq!(
            replay.ctx.segs.len(),
            engine.ctx.segs.len(),
            "segment count mismatch after replay"
        );
        for (baseline, replay_seg) in engine.ctx.segs.iter().zip(replay.ctx.segs.iter()) {
            assert_eq!(replay_seg.id, baseline.id);
            assert_eq!(replay_seg.start_element_id, baseline.start_element_id);
            assert_eq!(replay_seg.end_element_id, baseline.end_element_id);
            assert_eq!(replay_seg.element_list, baseline.element_list);
        }
    }

    #[test]
    fn object_lookup_api_links_pychan_style_relations() {
        let config = ChanConfig::default();
        let mut engine = ChanEngine::new(config);

        let bars = load_real_bars(8000);
        assert!(
            bars.len() > 3000,
            "insufficient data for object lookup test"
        );

        for bar in &bars {
            engine.on_bar(bar).expect("process bar");
        }
        engine
            .cal_seg_and_zs()
            .expect("derive segments, zs and bsp for lookup test");

        assert!(!engine.context().klus.is_empty());
        assert!(!engine.context().klcs.is_empty());
        assert!(!engine.context().bis.is_empty());

        for klu in engine.context().klus.iter().take(100) {
            let klc = engine
                .klu_klc(klu.idx)
                .expect("KLU should resolve parent KLC");
            assert!(klc.klu_start_idx <= klu.idx && klu.idx <= klc.klu_end_idx);
        }

        for klc in engine.context().klcs.iter().take(100) {
            let klus = engine
                .klc_klus(klc.idx)
                .expect("KLC should resolve covered KLU slice");
            assert_eq!(klus.first().map(|klu| klu.idx), Some(klc.klu_start_idx));
            assert_eq!(klus.last().map(|klu| klu.idx), Some(klc.klu_end_idx));
        }

        for bi in engine.context().bis.iter().take(50) {
            assert_eq!(
                engine.bi_begin_klc(bi.idx).map(|klc| klc.idx),
                Some(bi.begin_klc_idx)
            );
            assert_eq!(
                engine.bi_end_klc(bi.idx).map(|klc| klc.idx),
                Some(bi.end_klc_idx)
            );
            assert!(engine.bi_begin_klu(bi.idx).is_some());
            assert!(engine.bi_end_klu(bi.idx).is_some());
            if let Some(next_idx) = bi.next_idx() {
                assert_eq!(engine.next_bi(bi.idx).map(|next| next.idx), Some(next_idx));
            }
        }

        assert!(
            !engine.context().segs.is_empty(),
            "real data should produce segments for object lookup test"
        );
        for seg in engine.context().segs.iter().take(30) {
            assert_eq!(
                engine.seg_start_bi(seg.id).map(|bi| bi.idx),
                Some(seg.start_element_id)
            );
            assert_eq!(
                engine.seg_end_bi(seg.id).map(|bi| bi.idx),
                Some(seg.end_element_id)
            );
            let seg_bis = engine.seg_bi_list(seg.id);
            assert_eq!(seg_bis.first().map(|bi| bi.idx), Some(seg.start_element_id));
            assert_eq!(seg_bis.last().map(|bi| bi.idx), Some(seg.end_element_id));
            assert!(engine.seg_begin_klu(seg.id).is_some());
            assert!(engine.seg_end_klu(seg.id).is_some());
        }

        for (zs_idx, zs) in engine.context().bzs.iter().enumerate().take(30) {
            assert_eq!(
                engine.zs_begin_bi(zs_idx).map(|bi| bi.idx),
                Some(zs.begin_element_id)
            );
            assert_eq!(
                engine.zs_end_bi(zs_idx).map(|bi| bi.idx),
                Some(zs.end_element_id)
            );
            let zs_bis = engine.zs_bi_list(zs_idx);
            if !zs.element_list.is_empty() {
                assert_eq!(
                    zs_bis.first().map(|bi| bi.idx),
                    zs.element_list.first().copied()
                );
                assert_eq!(
                    zs_bis.last().map(|bi| bi.idx),
                    zs.element_list.last().copied()
                );
            }
        }

        for segseg in engine.context().segs_seg.iter().take(20) {
            assert_eq!(
                engine.segseg_start_seg(segseg.id).map(|seg| seg.id),
                Some(segseg.start_element_id)
            );
            assert_eq!(
                engine.segseg_end_seg(segseg.id).map(|seg| seg.id),
                Some(segseg.end_element_id)
            );
            let child_segs = engine.segseg_seg_list(segseg.id);
            if !segseg.element_list.is_empty() {
                assert_eq!(
                    child_segs.first().map(|seg| seg.id),
                    segseg.element_list.first().copied()
                );
                assert_eq!(
                    child_segs.last().map(|seg| seg.id),
                    segseg.element_list.last().copied()
                );
            }
        }

        let bsp_list = engine.get_bsp_list();
        assert!(
            !bsp_list.is_empty(),
            "real data should produce BSP for object lookup test"
        );
        for info in bsp_list.iter().take(50) {
            assert_eq!(engine.bsp_klu(info).map(|klu| klu.idx), Some(info.klu_idx));
            assert_eq!(engine.bsp_bi(info).map(|bi| bi.idx), Some(info.bi_idx()));
            assert_eq!(
                engine
                    .bi_bsp(info.bi_idx())
                    .map(|found| found.element_idx()),
                Some(info.element_idx())
            );
            if let Some(relate_idx) = info.relate_bsp1_idx() {
                assert_eq!(
                    engine
                        .get_relate_bsp1(info)
                        .map(|found| found.element_idx()),
                    Some(relate_idx)
                );
            }
        }

        for info in engine.get_seg_bsp_list().iter().take(50) {
            assert_eq!(engine.bsp_klu(info).map(|klu| klu.idx), Some(info.klu_idx));
            assert_eq!(engine.bsp_seg(info).map(|seg| seg.id), Some(info.seg_idx()));
            assert_eq!(
                engine
                    .seg_bsp(info.seg_idx())
                    .map(|found| found.element_idx()),
                Some(info.element_idx())
            );
            if let Some(relate_idx) = info.relate_bsp1_idx() {
                assert_eq!(
                    engine
                        .get_seg_relate_bsp1(info)
                        .map(|found| found.element_idx()),
                    Some(relate_idx)
                );
            }
        }
    }

    #[test]
    fn capture_and_restore_preserves_klu_and_klc_tail() {
        use crate::common::{CFreq, FxType, KLineType};
        use crate::structs::TradeInfo;

        fn build_bar(idx: usize, price: f64) -> KLineUnit {
            KLineUnit::new(
                idx,
                CFreq::from_kl_type(KLineType::Min1),
                (idx as i64) * 60_000_000_000,
                price,
                price + 0.5,
                price - 0.5,
                price,
                Some(TradeInfo::new()),
                true,
            )
            .expect("build test klu")
        }

        let mut engine = ChanEngine::new(ChanConfig::default());
        for idx in 0..12 {
            let price = 100.0 + (((idx % 4) as f64) - 1.5);
            let bar = build_bar(idx, price);
            engine.on_bar(&bar).expect("seed engine");
        }

        assert!(
            engine.ctx.klcs.len() >= 2,
            "insufficient KLC history for test"
        );

        let snapshot = engine.capture_snapshot();
        assert!(
            snapshot.klc.klcs_len > 0,
            "snapshot must capture at least one KLC"
        );
        let baseline_last = snapshot.klc.last_klc.clone();
        let baseline_prev_fx = snapshot.klc.prev_fx_type;
        let baseline_seg_snapshot = snapshot.seg.clone();
        let baseline_bzs_snapshot = snapshot.bzs.clone();
        let baseline_szs_snapshot = snapshot.szs.clone();
        let baseline_metric_snapshot = snapshot.metric.clone();

        let next_idx = engine.ctx.klus.len();
        let next_bar = build_bar(next_idx, 120.0);
        engine
            .on_bar(&next_bar)
            .expect("advance engine after snapshot");

        if snapshot.klc.klcs_len > 0 {
            let target_idx = snapshot.klc.klcs_len - 1;
            if let Some(last) = engine.ctx.klcs.get_mut(target_idx) {
                last.high += 1234.0;
                last.low -= 1234.0;
            }
        }

        if snapshot.klc.klcs_len >= 2 {
            engine.ctx.klcs[snapshot.klc.klcs_len - 2].fx_type = FxType::Unknown;
        }

        if engine.ctx.klcs.len() == snapshot.klc.klcs_len {
            if let Some(last) = engine.ctx.klcs.last().cloned() {
                engine.ctx.klcs.push(last);
            }
        }

        let bi_snapshot = &snapshot.bi;
        if bi_snapshot.bis_len > 0 {
            let mut mutated = bi_snapshot.clone();
            if let Some(last) = mutated.tail.last_mut() {
                last.end_klc_idx += 42;
            }
            mutated.state.free_klc_lst.push(999);
            mutated.state.last_end_klc_idx = Some(usize::MAX);

            engine.bi_finder.restore_snapshot(&mut engine.ctx, &mutated);

            if let Some(extra) = engine.ctx.bis.last().cloned() {
                engine.ctx.bis.push(extra);
            }

            assert!(engine.ctx.bis.len() > bi_snapshot.bis_len);
        }

        engine.ctx.segs.clear();
        engine.ctx.segs.extend(snapshot.seg.tail().iter().cloned());

        engine.ctx.bzs.clear();
        engine.ctx.bzs.extend(snapshot.bzs.tail().iter().cloned());

        engine.ctx.szs.clear();
        engine.ctx.szs.extend(snapshot.szs.tail().iter().cloned());

        engine.ctx.metric_models = Some(ChanEngine::init_metric_models(&engine.config));

        engine.restore_snapshot(&snapshot);

        assert_eq!(engine.ctx.klus.len(), snapshot.klu_len);
        assert_eq!(engine.ctx.klcs.len(), snapshot.klc.klcs_len);

        if let Some(expected_last) = baseline_last {
            let restored_last = engine.ctx.klcs.last().expect("restored last KLC");
            assert_eq!(restored_last.idx, expected_last.idx);
            assert!((restored_last.high - expected_last.high).abs() < 1e-9);
            assert!((restored_last.low - expected_last.low).abs() < 1e-9);
            assert_eq!(
                restored_last.direction as u8, expected_last.direction as u8,
                "direction should match after restore"
            );
            assert_eq!(restored_last.fx_type as u8, expected_last.fx_type as u8);
        }

        if let Some(prev_fx) = baseline_prev_fx {
            let restored_prev = engine.ctx.klcs[snapshot.klc.klcs_len - 2].fx_type;
            assert_eq!(restored_prev as u8, prev_fx as u8);
        }

        let bi_snapshot = &snapshot.bi;
        let restored_bi_snapshot = engine.bi_finder.take_snapshot(&engine.ctx);

        assert_eq!(engine.ctx.bis.len(), bi_snapshot.bis_len);
        assert_eq!(restored_bi_snapshot.bis_len, bi_snapshot.bis_len);

        if let (Some(last_expected), Some(last_restored)) =
            (bi_snapshot.tail.last(), restored_bi_snapshot.tail.last())
        {
            assert_eq!(last_restored.end_klc_idx, last_expected.end_klc_idx);
            assert_eq!(last_restored.direction as u8, last_expected.direction as u8);
        }

        assert_eq!(
            restored_bi_snapshot.state.last_end_klc_idx,
            bi_snapshot.state.last_end_klc_idx
        );
        assert_eq!(
            restored_bi_snapshot.state.free_klc_lst,
            bi_snapshot.state.free_klc_lst
        );

        let orig_seg_snapshot = &baseline_seg_snapshot;
        let restored_seg_snapshot = engine.seg_list.take_snapshot(&engine.ctx);
        assert_eq!(
            restored_seg_snapshot.confirmed_len,
            orig_seg_snapshot.confirmed_len
        );

        if let (Some(orig_last), Some(restored_last)) = (
            orig_seg_snapshot.last_confirmed(),
            restored_seg_snapshot.last_confirmed(),
        ) {
            assert_eq!(restored_last.id, orig_last.id);
            assert_eq!(restored_last.start_element_id, orig_last.start_element_id);
            assert_eq!(restored_last.end_element_id, orig_last.end_element_id);
        }

        assert_eq!(
            restored_seg_snapshot.tail.len(),
            orig_seg_snapshot.tail.len()
        );

        let orig_bzs_snapshot = &baseline_bzs_snapshot;
        let restored_bzs_snapshot = engine.bzs_list.take_snapshot(&engine.ctx);
        assert_eq!(
            restored_bzs_snapshot.confirmed_len,
            orig_bzs_snapshot.confirmed_len
        );
        assert_eq!(
            restored_bzs_snapshot.free_item_lst,
            orig_bzs_snapshot.free_item_lst
        );
        assert_eq!(
            restored_bzs_snapshot.last_sure_pos,
            orig_bzs_snapshot.last_sure_pos
        );
        assert_eq!(
            restored_bzs_snapshot.last_seg_idx,
            orig_bzs_snapshot.last_seg_idx
        );
        assert_eq!(
            restored_bzs_snapshot.tail.len(),
            orig_bzs_snapshot.tail.len()
        );

        let orig_szs_snapshot = &baseline_szs_snapshot;
        let restored_szs_snapshot = engine.szs_list.take_snapshot(&engine.ctx);
        assert_eq!(
            restored_szs_snapshot.confirmed_len,
            orig_szs_snapshot.confirmed_len
        );
        assert_eq!(
            restored_szs_snapshot.tail.len(),
            orig_szs_snapshot.tail.len()
        );

        let orig_metric_snapshot = &baseline_metric_snapshot;
        if let Some(metric_models) = engine.ctx.metric_models.as_ref() {
            for model in &metric_models.models {
                match model {
                    MetricModelEnum::Macd(macd) => {
                        if let Some(tail) = &orig_metric_snapshot.macd_tail {
                            assert_eq!(macd.snapshot_tail().len, tail.len);
                        }
                    }
                    MetricModelEnum::Boll(boll) => {
                        if let Some(tail) = &orig_metric_snapshot.boll_tail {
                            assert_eq!(boll.snapshot_tail().len_before, tail.len_before);
                        }
                    }
                    MetricModelEnum::TrendModel(trend) => {
                        if let Some(tail) = orig_metric_snapshot
                            .trend_tails
                            .iter()
                            .find(|tail| tail.trend_type == trend.trend_type && tail.t == trend.t)
                        {
                            assert_eq!(trend.snapshot_tail().len_before, tail.len_before);
                        }
                    }
                    MetricModelEnum::Rsi(rsi) => {
                        if let Some(tail) = &orig_metric_snapshot.rsi_tail {
                            assert_eq!(rsi.snapshot_tail().len, tail.len);
                        }
                    }
                    MetricModelEnum::Kdj(kdj) => {
                        if let Some(tail) = &orig_metric_snapshot.kdj_tail {
                            assert_eq!(kdj.snapshot_tail().len_before, tail.len_before);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn aligned_bar_provisional_cycle_preserves_trend_models() {
        use crate::common::CFreq;
        use crate::pipeline::bar_generator::BarData;
        use chrono::{Duration, TimeZone, Utc};

        fn bar(dt: chrono::DateTime<Utc>, close: f64) -> BarData {
            BarData::new(dt, close, close, close, close, 0.0)
        }

        let mut config = ChanConfig::default();
        config.global_config.mean_metrics = vec![5];
        config.global_config.trend_metrics.clear();

        let freq = CFreq::parse("5m").expect("parse 5m");
        let start = Utc.with_ymd_and_hms(2024, 10, 1, 0, 0, 0).unwrap();

        let mut baseline = ChanEngine::new(config.clone());
        let mut snapshot = ChanEngine::new(config);

        // 先灌入足够多的正式 5m bar，让 Trend(5) 进入稳定滑窗阶段。
        for i in 0..8 {
            let close = 100.0 + i as f64;
            let dt = start + Duration::minutes(i as i64 * 5);
            let current_bar = bar(dt, close);
            baseline
                .apply_bar(&freq, &current_bar)
                .expect("baseline apply final 5m bar");
            snapshot
                .apply_aligned_bar(&freq, &current_bar, true)
                .expect("snapshot apply final 5m bar");
        }

        // 同一个 5m 窗口内多次 provisional 更新，最后再落正式 final。
        let next_dt = start + Duration::minutes(40);
        for close in [200.0, 201.0, 202.0, 203.0] {
            snapshot
                .apply_aligned_bar(&freq, &bar(next_dt, close), false)
                .expect("snapshot apply provisional 5m bar");
        }

        let final_bar = bar(next_dt, 204.0);
        baseline
            .apply_bar(&freq, &final_bar)
            .expect("baseline apply final rollover bar");
        snapshot
            .apply_aligned_bar(&freq, &final_bar, true)
            .expect("snapshot apply final rollover bar");

        let baseline_models = baseline
            .context()
            .metric_models
            .as_ref()
            .expect("baseline metric models");
        let snapshot_models = snapshot
            .context()
            .metric_models
            .as_ref()
            .expect("snapshot metric models");

        for (idx, (lhs, rhs)) in baseline_models
            .models
            .iter()
            .zip(snapshot_models.models.iter())
            .enumerate()
        {
            if let (MetricModelEnum::TrendModel(left), MetricModelEnum::TrendModel(right)) =
                (lhs, rhs)
            {
                assert_eq!(
                    left.arr, right.arr,
                    "TrendModel arr mismatch after provisional cycle @model {}",
                    idx
                );
            }
        }
    }
}
