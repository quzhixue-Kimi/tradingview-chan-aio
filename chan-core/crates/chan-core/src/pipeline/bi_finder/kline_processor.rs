// 将 K 线预处理为笔查找所需序列
// chan-rs/src/processors/kline_processor.rs
// 该模块负责处理输入的 K 线单元 (KLU)，将它们合并成包含 K 线 (CKLine)，
// 并计算 CKLine 的分型 (FX)。

use crate::AnalysisContext;
use crate::CKLine;
use crate::KLineUnit;
use crate::common::{ChanError, ErrCode, FxType, KLineCombineDir, Result};
use serde::{Deserialize, Serialize};

/// 描述前一个 CKLine 与新 KLU 之间的高低点关系。
/// 用于决定是合并 KLU 还是创建新的 CKLine。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Relation {
    Contains,  // 前 CKLine 包含新 KLU -> 合并
    Contained, // 新 KLU 包含前 CKLine -> 合并
    Higher,    // 新 KLU 比前 CKLine 更高 -> 创建新的向上 CKLine
    Lower,     // 新 KLU 比前 CKLine 更低 -> 创建新的向下 CKLine
}

/// 热路径里推进 `CKLine` 所需的 `KLU` 字段快照。
#[derive(Debug, Clone, Copy)]
struct KluFields {
    idx: usize,
    freq: crate::CFreq,
    time: i64,
    high: f64,
    low: f64,
    max_positive_macd_abs: f64,
    max_negative_macd_abs: f64,
}

/// 使用字段快照执行与 `test_relation_klu()` 一致的关系判断。
#[inline]
fn test_relation_fields(prev_klc: &mut CKLine, new_klu: KluFields, ratio: f64) -> Relation {
    let ph = prev_klc.high;
    let pl = prev_klc.low;
    let bh = new_klu.high;
    let bl = new_klu.low;
    let contains = ph >= bh && pl <= bl;
    let contained = ph <= bh && pl >= bl;
    if contains || contained {
        let old_range = ph - pl;
        let new_range = bh - bl;
        let old_extreme =
            contains && ratio > 0.0 && new_range > 0.0 && old_range > new_range * ratio;
        let new_extreme =
            contained && ratio > 0.0 && old_range > 0.0 && new_range > old_range * ratio;
        if old_extreme {
            prev_klc.is_extreme = true;
        }
        if old_extreme || new_extreme || prev_klc.is_extreme {
            log::warn!(
                "extreme KLC idx={} old_range={} new_range={} ratio={}",
                prev_klc.idx,
                old_range,
                new_range,
                ratio
            );
            return if (bh / 2.0 + bl / 2.0) >= (ph / 2.0 + pl / 2.0) {
                Relation::Higher
            } else {
                Relation::Lower
            };
        }
        return if contains {
            Relation::Contains
        } else {
            Relation::Contained
        };
    }
    if bh > ph && bl >= pl {
        Relation::Higher
    } else if bl < pl && bh <= ph {
        Relation::Lower
    } else {
        Relation::Higher
    }
}

/// 使用字段快照把最新 `KLU` 合并进现有 `CKLine`。
#[inline]
fn merge_fields_into_klc(klc: &mut CKLine, klu: KluFields) -> Result<()> {
    match klc.direction {
        KLineCombineDir::Up => {
            if klu.high != klu.low || klu.high != klc.high {
                klc.high = klc.high.max(klu.high);
                klc.low = klc.low.max(klu.low);
            }
        }
        KLineCombineDir::Down => {
            if klu.high != klu.low || klu.low != klc.low {
                klc.high = klc.high.min(klu.high);
                klc.low = klc.low.min(klu.low);
            }
        }
        _ => panic!("Invalid CKLine direction"),
    }

    klc.time_end = klu.time;
    klc.klu_end_idx = klu.idx;
    if klu.max_positive_macd_abs > klc.max_positive_macd_abs {
        klc.max_positive_macd_abs = klu.max_positive_macd_abs;
    }
    if klu.max_negative_macd_abs > klc.max_negative_macd_abs {
        klc.max_negative_macd_abs = klu.max_negative_macd_abs;
    }

    if klc.high < klc.low {
        return Err(ChanError::Calculation(
            ErrCode::CommonError,
            format!(
                "CKLine {} merge resulted in high ({}) < low ({})",
                klc.idx, klc.high, klc.low
            ),
        ));
    }

    Ok(())
}

/// 直接使用字段快照创建新的 `CKLine`。
#[inline]
fn new_klc_from_fields(idx: usize, klu: KluFields, direction: KLineCombineDir) -> CKLine {
    CKLine {
        is_extreme: false,
        idx,
        freq: klu.freq,
        time_begin: klu.time,
        time_end: klu.time,
        high: klu.high,
        low: klu.low,
        direction,
        fx_type: FxType::Unknown,
        klu_start_idx: klu.idx,
        klu_end_idx: klu.idx,
        max_positive_macd_abs: klu.max_positive_macd_abs,
        max_negative_macd_abs: klu.max_negative_macd_abs,
    }
}

/// 根据一个 CKLine (`current`) 及其相邻的 CKLine (`prev`, `next`)
/// 来计算该 CKLine 的分型 (FX) 类型。
/// 严格遵循 Python 版本的逻辑，默认使用严格比较来确定顶和底分型。
fn calculate_fx(prev: Option<&CKLine>, current: &CKLine, next: Option<&CKLine>) -> FxType {
    match (prev, next) {
        (Some(p), Some(n)) => {
            // 获取三根相邻 K 线的高低点
            let ch = current.high;
            let cl = current.low;
            let ph = p.high;
            let pl = p.low;
            let nh = n.high;
            let nl = n.low;

            // 严格比较逻辑 (与 Python 一致)
            if ch > ph && ch > nh && cl > pl && cl > nl {
                // 当前 K 线的最高点和最低点都高于左右两边 -> 顶分型
                FxType::Top
            } else if cl < pl && cl < nl && ch < ph && ch < nh {
                // 当前 K 线的最高点和最低点都低于左右两边 -> 底分型
                FxType::Bottom
            } else {
                // 其他情况 -> 未知分型
                FxType::Unknown
            }
        }
        // 如果缺少左边或右边的 K 线，则无法判断分型
        _ => FxType::Unknown,
    }
}

/// 处理单个 KLineUnit 的结果。
#[derive(Debug, Serialize, Deserialize)]
pub enum ProcessKluResult {
    /// KLU 被合并到了指定索引的 CKLine 中。
    Merged { klc_idx: usize },
    /// 创建了一个新的 CKLine，并确认了前一个 CKLine。
    NewKlcCreated {
        new_klc_idx: usize,
        confirmed_klc_idx: usize,
    },
    /// 创建了第一个 CKLine。
    FirstKlc { klc_idx: usize },
}

/// 负责处理 KLineUnits (KLU)，生成包含 K 线 (CKLine)，并计算分型。
/// 管理迭代处理所需的状态。
#[derive(Debug, Clone, Serialize, Deserialize, Default)] // 使用 Default trait 来简化初始化
pub struct KLineProcessor {
    #[serde(default)]
    max_klc_range_ratio: f64,
    /// 上一个处理的 KLU 在全局 `ctx.kline_units` Vec 中的索引 (用于时间顺序检查)。
    last_klu_vec_idx: Option<usize>,
    /// 上一个被确认的 CKLine 的索引 (即 C_n-2)，用于计算下一个确认 KLC (C_n-1) 的分型。
    prev_confirmed_klc_idx: Option<usize>,
}

impl KLineProcessor {
    /// 创建一个新的、空的 KLineProcessor。
    pub fn new() -> Self {
        Default::default()
    }

    pub fn with_range_ratio(ratio: f64) -> Self {
        assert!(
            ratio.is_finite() && ratio >= 0.0,
            "invalid max_klc_range_ratio"
        );
        Self {
            max_klc_range_ratio: ratio,
            ..Self::new()
        }
    }

    pub(crate) fn capture_state(&self) -> crate::KLineProcessorState {
        crate::KLineProcessorState {
            last_klu_vec_idx: self.last_klu_vec_idx,
            prev_confirmed_klc_idx: self.prev_confirmed_klc_idx,
        }
    }

    pub(crate) fn restore_state(&mut self, state: &crate::KLineProcessorState) {
        self.last_klu_vec_idx = state.last_klu_vec_idx;
        self.prev_confirmed_klc_idx = state.prev_confirmed_klc_idx;
    }

    /// 处理一个新的 KLineUnit (Bar)，返回处理结果。
    /// 这是 KLC 生成和分型计算的核心入口。
    pub fn process_klu(
        &mut self,
        ctx: &mut AnalysisContext,
        klu: KLineUnit,
    ) -> Result<ProcessKluResult> {
        let klu_fields = KluFields {
            idx: klu.idx,
            freq: klu.freq,
            time: klu.time,
            high: klu.high,
            low: klu.low,
            max_positive_macd_abs: klu
                .metrics
                .macd
                .as_ref()
                .map(|item| item.macd)
                .filter(|macd| *macd > 0.0)
                .map(f64::abs)
                .unwrap_or(0.0),
            max_negative_macd_abs: klu
                .metrics
                .macd
                .as_ref()
                .map(|item| item.macd)
                .filter(|macd| *macd < 0.0)
                .map(f64::abs)
                .unwrap_or(0.0),
        };
        // 1. 初始检查 (例如，时间顺序)
        if let Some(last_klu_vec_idx) = self.last_klu_vec_idx {
            let last_klu = ctx.klus.get(last_klu_vec_idx).unwrap();
            // 确保当前 KLU 的时间戳晚于上一个 KLU
            if klu.time <= last_klu.time {
                return Err(ChanError::Parameter(
                    ErrCode::ParaError,
                    format!(
                        "Input KLU time {} is not after last KLU time {}",
                        klu.time, last_klu.time
                    ),
                ));
            }
        }
        // 2. 将新的 KLU 直接转移进 Context，避免 `on_bar` 里已经 clone 过一次后，
        // 这里再为了写入 `ctx.klus` 额外 clone 一次。
        ctx.klus.push(klu);
        // 3. 更新 Processor 的状态 (记录最后一个处理的 KLU 的 Vec 索引)
        let current_klu_idx = ctx.klus.len() - 1;
        self.last_klu_vec_idx = Some(current_klu_idx);
        // 4. 处理 KLC 生成或合并
        if ctx.klcs.is_empty() {
            // --- 情况 A: 第一个 KLC ---
            let new_klc_idx = 0;
            // 第一个 KLC 默认方向为向上 (Up)
            let new_klc = new_klc_from_fields(new_klc_idx, klu_fields, KLineCombineDir::Up);
            ctx.klcs.push(new_klc);

            // 新增 bar 只会追加一根 KLU，历史 KLU 的父 KLC 不会变化；
            // 因此这里只需要给尾部新 KLU 回填父索引，不必重扫整段范围。
            set_last_klu_parent_klc_idx(ctx, new_klc_idx);

            self.prev_confirmed_klc_idx = None; // 第一个 KLC 没有前一个确认的 KLC
            Ok(ProcessKluResult::FirstKlc {
                klc_idx: new_klc_idx,
            })
        } else {
            // --- 情况 B: 已存在 KLC ---
            let last_klc_idx = ctx.klcs.len() - 1;
            // 计算新 KLU 与最后一个 KLC 的关系
            let relation = test_relation_fields(
                ctx.klcs.get_mut(last_klc_idx).unwrap(),
                klu_fields,
                self.max_klc_range_ratio,
            );

            match relation {
                Relation::Contains | Relation::Contained => {
                    // --- 合并 KLC ---
                    let last_klc_mut = ctx.klcs.get_mut(last_klc_idx).unwrap();
                    // 调用合并函数
                    merge_fields_into_klc(last_klc_mut, klu_fields)?;

                    // 只有最新追加的那根 KLU 刚进入当前 KLC，需要补写父索引。
                    set_last_klu_parent_klc_idx(ctx, last_klc_idx);

                    // 返回合并结果
                    Ok(ProcessKluResult::Merged {
                        klc_idx: last_klc_idx,
                    })
                }
                Relation::Higher | Relation::Lower => {
                    // --- 创建新 KLC ---
                    // 最后一个 KLC (索引 last_klc_idx) 现在被确认了
                    let confirmed_klc_idx = last_klc_idx;
                    let new_klc_idx = ctx.klcs.len(); // 新 KLC 的索引
                    // 确定新 KLC 的方向
                    let new_direction = if relation == Relation::Higher {
                        KLineCombineDir::Up
                    } else {
                        KLineCombineDir::Down
                    };
                    // 创建新的 KLC
                    let mut new_klc = new_klc_from_fields(new_klc_idx, klu_fields, new_direction);
                    let prev_range = ctx.klcs[last_klc_idx].high - ctx.klcs[last_klc_idx].low;
                    if self.max_klc_range_ratio > 0.0
                        && prev_range > 0.0
                        && klu_fields.high - klu_fields.low > prev_range * self.max_klc_range_ratio
                    {
                        new_klc.is_extreme = true;
                        log::warn!(
                            "extreme incoming KLC idx={} ratio={}",
                            new_klc_idx,
                            self.max_klc_range_ratio
                        );
                    }

                    // --- 计算已确认 KLC (confirmed_klc_idx) 的分型 ---
                    // 获取 C_n-2 (如果存在)
                    let prev_klc_opt = self
                        .prev_confirmed_klc_idx
                        .and_then(|idx| ctx.klcs.get(idx));
                    // 获取 C_n-1 (刚刚被确认的 KLC)
                    let confirmed_klc = ctx.klcs.get(confirmed_klc_idx).unwrap();

                    // 使用 C_n-2, C_n-1, 和 C_n (新创建的 new_klc) 来计算 C_n-1 的分型
                    let fx_type = calculate_fx(prev_klc_opt, confirmed_klc, Some(&new_klc));

                    // 先将新 KLC (C_n) 添加到 Context
                    ctx.klcs.push(new_klc);

                    // 已确认的旧 KLC 历史范围此前已经写过父索引；本轮只需给新 KLC
                    // 尾部追加的那根 KLU 设上新父索引。
                    set_last_klu_parent_klc_idx(ctx, new_klc_idx);

                    // 将计算出的分型应用到已确认的 KLC (C_n-1) 上
                    if fx_type != FxType::Unknown {
                        let confirmed_klc_mut = ctx.klcs.get_mut(confirmed_klc_idx).unwrap();
                        confirmed_klc_mut.fx_type = fx_type;
                    }

                    // 更新状态：当前确认的 KLC 成为下一次计算分型时的 C_n-2
                    self.prev_confirmed_klc_idx = Some(confirmed_klc_idx);

                    // 返回创建新 KLC 的结果
                    Ok(ProcessKluResult::NewKlcCreated {
                        new_klc_idx,
                        confirmed_klc_idx,
                    })
                }
            }
        } // 返回处理结果 (Ok 或 Err)
    }
}

/// 只为最新追加的一根 KLU 回填父 KLC 索引。
///
/// `KLineProcessor` 每次只会在尾部追加一根新 `KLU`：
/// - 已经存在于历史区间内的 `KLU`，其 `parent_klc_idx` 在之前的 bar 中已经写定；
/// - 因此热路径只需要更新 `ctx.klus.last_mut()`，无需每次重扫整个 `KLC` 覆盖范围。
fn set_last_klu_parent_klc_idx(ctx: &mut AnalysisContext, klc_idx: usize) {
    if let Some(last_klu) = ctx.klus.last_mut() {
        last_klu.set_parent_klc_idx(klc_idx);
    }
}

// Note: KLineCombineDir::reverse() is not needed in this implementation based on reference logic.

#[cfg(test)]
mod extreme_kline_tests {
    use super::*;
    fn feed(ranges: &[(f64, f64)], ratio: f64) -> AnalysisContext {
        let mut ctx = AnalysisContext::default();
        let mut processor = KLineProcessor::with_range_ratio(ratio);
        for (idx, &(high, low)) in ranges.iter().enumerate() {
            let mid = (high + low) / 2.0;
            let klu = KLineUnit::new(
                idx,
                crate::CFreq::new(60),
                idx as i64 * 60000,
                mid,
                high,
                low,
                mid,
                None,
                true,
            )
            .unwrap();
            processor.process_klu(&mut ctx, klu).unwrap();
        }
        ctx
    }
    #[test]
    fn wide_existing_klc_releases_small_contained_bars_and_keeps_parent_links() {
        let ranges = [(210.0, 10.0), (111.0, 110.0), (113.0, 112.0)];
        let active = feed(&ranges, 100.0);
        assert_eq!(active.klcs.len(), 3);
        assert!(active.klcs[0].is_extreme);
        assert!(!active.klcs[1].is_extreme);
        for (idx, klu) in active.klus.iter().enumerate() {
            assert_eq!(klu.parent_klc_idx, Some(idx));
        }
        let disabled = feed(&ranges, 0.0);
        assert_eq!(disabled.klcs.len(), 1);
        assert!(!disabled.klcs[0].is_extreme);
    }
    #[test]
    fn wide_incoming_bar_gets_own_extreme_klc_and_midpoint_direction() {
        let active = feed(&[(111.0, 110.0), (210.0, 10.0)], 100.0);
        assert_eq!(active.klcs.len(), 2);
        assert!(!active.klcs[0].is_extreme);
        assert!(active.klcs[1].is_extreme);
        assert_eq!(active.klcs[1].direction, KLineCombineDir::Down);
        let decoded: CKLine =
            serde_json::from_str(&serde_json::to_string(&active.klcs[1]).unwrap()).unwrap();
        assert!(decoded.is_extreme);
    }
    #[test]
    fn ratio_boundary_is_strict_and_zero_range_does_not_divide() {
        assert_eq!(feed(&[(110.0, 10.0), (61.0, 60.0)], 100.0).klcs.len(), 1);
        assert_eq!(feed(&[(110.01, 10.0), (61.0, 60.0)], 100.0).klcs.len(), 2);
        assert_eq!(feed(&[(210.0, 10.0), (110.0, 110.0)], 100.0).klcs.len(), 1);
        assert_eq!(feed(&[(110.0, 110.0), (210.0, 10.0)], 100.0).klcs.len(), 1);
    }
    #[test]
    fn incoming_extreme_mark_also_applies_to_non_containing_new_klc() {
        let active = feed(&[(111.0, 110.0), (400.0, 200.0)], 100.0);
        assert!(active.klcs[1].is_extreme);
    }
}
