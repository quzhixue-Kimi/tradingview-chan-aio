// BSP 快照：集中买卖点条目与列表快照结构。
use serde::{Deserialize, Serialize};

use crate::domain::structs::{BspTypeSet, Features};

/// 单条买卖点快照。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BspEntrySnapshot {
    /// 对应源元素索引。
    pub element: usize,
    /// 是否为买点。
    pub is_buy: bool,
    /// 是否为线段级买卖点。
    pub is_segbsp: bool,
    /// 对应 KLU 索引。
    pub klu_idx: usize,
    /// 买卖点类型集合。
    ///
    /// 快照层直接沿用正式对象的位图表示，避免在 capture/restore 热路径
    /// 中临时扩成 `Vec<BSPointType>`。
    pub types: BspTypeSet,
    /// 关联的一类买卖点元素索引。
    pub relate_bsp1_element: Option<usize>,
    /// 计算出的特征值集合。
    ///
    /// 快照层直接复用正式 `Features` 结构，避免退回 `HashMap<String, f64>`
    /// 带来的字符串分配与哈希开销。
    pub features: Features,
    /// 是否为目标买卖点。
    pub is_target: bool,
}

/// 买卖点列表快照。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BspListSnapshot {
    /// 快照对应的正式状态版本号。
    ///
    /// 只要买卖点列表或其确认游标发生正式变化，版本号就会递增。
    /// restore 时若当前版本与快照一致，可直接跳过整段恢复。
    pub version: u64,
    /// 最后确认位置。
    pub last_sure_pos: i32,
    /// 最后确认线段索引。
    pub last_sure_seg_idx: i32,
    /// 最后一个“已确认且仍可见”的条目。
    ///
    /// 同段增量会在确认前缀上追加类型或更新特征；恢复 committed 状态时，
    /// 需要把这一个前缀锚点恢复成拍照时的正式值。
    pub confirmed_visible_entry: Option<BspEntrySnapshot>,
    /// 可变尾部条目。
    pub mutable_tail: Vec<BspEntrySnapshot>,
}
