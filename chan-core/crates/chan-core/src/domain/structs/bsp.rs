// 买卖点结构与判定字段
use crate::{BSPointType, Element};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::HashMap;
use std::marker::PhantomData;

/// 无效 KLU 索引哨兵值。
pub(crate) const INVALID_KLU_IDX: usize = usize::MAX;

/// 特征集合，对应 Python 的 CFeatures 类
#[derive(Debug, Clone, PartialEq)]
pub struct Features {
    /// 背驰率（核心特征）
    divergence_rate: f64,
    /// 是否显式设置了背驰率。
    has_divergence_rate: bool,
    /// 其他扩展特征键值
    extras: Vec<(String, f64)>,
}

impl Default for Features {
    fn default() -> Self {
        Self {
            divergence_rate: 0.0,
            has_divergence_rate: false,
            extras: Vec::new(),
        }
    }
}

/// 买卖点类型集合。
///
/// `BSPointType` 的取值范围固定且很小，使用位图能避免热路径频繁分配 `Vec`。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BspTypeSet {
    /// 每一位对应一个 `BSPointType`
    bits: u8,
}

/// 买卖点类型集合迭代器。
///
/// 直接按位图最低位迭代，避免每次都扫描整套枚举。
pub struct BspTypeSetIter {
    /// 尚未迭代的位图。
    bits: u8,
}

impl BspTypeSet {
    /// 从单个买卖点类型创建集合。
    pub fn new(bs_type: BSPointType) -> Self {
        Self {
            bits: 1u8 << bs_type.as_index(),
        }
    }

    /// 从切片恢复集合。
    pub fn from_slice(types: &[BSPointType]) -> Self {
        let mut set = Self::default();
        for bs_type in types {
            set.insert(*bs_type);
        }
        set
    }

    /// 是否包含指定类型。
    #[inline(always)]
    pub fn contains(&self, bs_type: &BSPointType) -> bool {
        (self.bits & (1u8 << bs_type.as_index())) != 0
    }

    /// 是否包含 T1。
    #[inline(always)]
    pub fn contains_t1(&self) -> bool {
        self.contains(&BSPointType::T1)
    }

    /// 是否包含 T1 或 T1P。
    #[inline(always)]
    pub fn contains_t1_like(&self) -> bool {
        const T1_LIKE_MASK: u8 =
            (1u8 << BSPointType::T1.as_index()) | (1u8 << BSPointType::T1P.as_index());
        (self.bits & T1_LIKE_MASK) != 0
    }

    /// 插入类型。
    #[inline(always)]
    pub fn insert(&mut self, bs_type: BSPointType) {
        self.bits |= 1u8 << bs_type.as_index();
    }

    /// 删除一个买卖点类型。
    #[inline(always)]
    pub fn remove(&mut self, bs_type: BSPointType) {
        self.bits &= !(1u8 << bs_type.as_index());
    }

    /// 集合大小。
    #[inline(always)]
    pub fn len(&self) -> usize {
        self.bits.count_ones() as usize
    }

    /// 是否为空。
    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.bits == 0
    }

    /// 返回第一个类型，顺序与 `BSPointType::VARIANTS` 一致。
    pub fn first(&self) -> Option<BSPointType> {
        if self.bits == 0 {
            None
        } else {
            Some(BSPointType::from_index(self.bits.trailing_zeros() as usize))
        }
    }

    /// 迭代所有类型。
    pub fn iter(&self) -> BspTypeSetIter {
        BspTypeSetIter { bits: self.bits }
    }

    /// 保留满足条件的类型。
    pub fn retain<F>(&mut self, mut f: F)
    where
        F: FnMut(&BSPointType) -> bool,
    {
        let mut bits = 0u8;
        for bs_type in BSPointType::VARIANTS {
            if self.contains(&bs_type) && f(&bs_type) {
                bits |= 1u8 << bs_type.as_index();
            }
        }
        self.bits = bits;
    }

    /// 转成 `Vec`，供快照/展示层使用。
    pub fn to_vec(&self) -> Vec<BSPointType> {
        self.iter().collect()
    }
}

impl Iterator for BspTypeSetIter {
    type Item = BSPointType;

    fn next(&mut self) -> Option<Self::Item> {
        if self.bits == 0 {
            return None;
        }
        let bit_idx = self.bits.trailing_zeros() as usize;
        self.bits &= self.bits - 1;
        Some(BSPointType::from_index(bit_idx))
    }
}

impl IntoIterator for BspTypeSet {
    type Item = BSPointType;
    type IntoIter = BspTypeSetIter;

    fn into_iter(self) -> Self::IntoIter {
        BspTypeSetIter { bits: self.bits }
    }
}

impl IntoIterator for &BspTypeSet {
    type Item = BSPointType;
    type IntoIter = BspTypeSetIter;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl Features {
    /// 直接构建仅包含背驰率的特征集合。
    ///
    /// 热路径里的 `BS1/T1P` 目前只需要这个字段，直接走专用入口可避免
    /// 反复做字符串比较。
    #[inline(always)]
    pub fn with_divergence_rate(divergence_rate: f64) -> Self {
        Self {
            divergence_rate,
            has_divergence_rate: true,
            extras: Vec::new(),
        }
    }

    /// 从可选 HashMap 构建特征集合
    pub fn new(features: Option<HashMap<String, f64>>) -> Self {
        match features {
            Some(dict) => {
                let mut divergence_rate = 0.0;
                let mut has_divergence_rate = false;
                let mut extras = Vec::with_capacity(dict.len().saturating_sub(1));
                for (key, value) in dict {
                    if key == "divergence_rate" {
                        divergence_rate = value;
                        has_divergence_rate = true;
                    } else {
                        extras.push((key, value));
                    }
                }
                Self {
                    divergence_rate,
                    has_divergence_rate,
                    extras,
                }
            }
            None => Self::default(),
        }
    }

    /// 更新或插入扩展特征
    fn upsert_extra(&mut self, key: &str, value: f64) {
        if let Some(entry) = self
            .extras
            .iter_mut()
            .find(|(existing_key, _)| existing_key == key)
        {
            entry.1 = value;
        } else {
            self.extras.push((key.to_string(), value));
        }
    }

    /// 添加单个特征
    pub fn add_feat(&mut self, key: &str, value: f64) {
        if key == "divergence_rate" {
            self.divergence_rate = value;
            self.has_divergence_rate = true;
        } else {
            self.upsert_extra(key, value);
        }
    }

    /// 从另一个特征集合覆盖/合并
    pub fn add_from(&mut self, other: &Features) {
        if other.has_divergence_rate {
            self.divergence_rate = other.divergence_rate;
            self.has_divergence_rate = true;
        }
        for (key, value) in &other.extras {
            self.upsert_extra(key, *value);
        }
    }

    /// 从字典批量添加特征
    pub fn add_from_dict(&mut self, dict: &HashMap<String, f64>) {
        for (key, value) in dict {
            self.add_feat(key, *value);
        }
    }

    /// 获取背驰率
    #[inline(always)]
    pub fn divergence_rate(&self) -> f64 {
        if self.has_divergence_rate {
            self.divergence_rate
        } else {
            0.0
        }
    }

    /// 按正式字段顺序返回特征键值对。
    ///
    /// 顺序规则：
    /// - 若存在 `divergence_rate`，固定排在最前面；
    /// - 其余扩展特征保持内部 `Vec` 的真实存储顺序。
    ///
    /// 该接口主要给 Python 绑定与只读导出使用，避免先转 `HashMap`
    /// 再回退到 `Vec` 的额外构造成本。
    pub fn items(&self) -> Vec<(String, f64)> {
        let mut items =
            Vec::with_capacity(self.extras.len() + usize::from(self.has_divergence_rate));
        if self.has_divergence_rate {
            items.push(("divergence_rate".to_string(), self.divergence_rate));
        }
        items.extend(self.extras.iter().cloned());
        items
    }

    /// 将内部特征转换为 HashMap，便于快照序列化
    pub fn to_hash_map(&self) -> HashMap<String, f64> {
        let mut map =
            HashMap::with_capacity(self.extras.len() + usize::from(self.has_divergence_rate));
        if self.has_divergence_rate {
            map.insert("divergence_rate".to_string(), self.divergence_rate);
        }
        for (key, value) in &self.extras {
            map.insert(key.clone(), *value);
        }
        map
    }

    /// 从 HashMap 恢复特征，供快照回写使用
    pub fn from_hash_map(map: &HashMap<String, f64>) -> Self {
        let mut divergence_rate = 0.0;
        let mut has_divergence_rate = false;
        let mut extras = Vec::with_capacity(map.len().saturating_sub(1));
        for (key, value) in map {
            if key == "divergence_rate" {
                divergence_rate = *value;
                has_divergence_rate = true;
            } else {
                extras.push((key.clone(), *value));
            }
        }
        Self {
            divergence_rate,
            has_divergence_rate,
            extras,
        }
    }
}

impl Serialize for Features {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(
            self.extras.len() + usize::from(self.has_divergence_rate),
        ))?;
        if self.has_divergence_rate {
            map.serialize_entry("divergence_rate", &self.divergence_rate)?;
        }
        for (key, value) in &self.extras {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for Features {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let dict = HashMap::<String, f64>::deserialize(deserializer)?;
        Ok(Features::new(Some(dict)))
    }
}

/// 只读买卖点视图，用于快速对比 / 日志输出
#[derive(Debug, Clone, PartialEq)]
pub struct BspInfo {
    /// 关联元素索引
    pub element: usize,
    /// K 线单元索引
    pub klu_idx: usize,
    /// 是否买点
    pub is_buy: bool,
    /// 是否线段买卖点
    pub is_segbsp: bool,
    /// 类型集合。
    ///
    /// 直接复用正式位图表示，避免只读导出阶段再膨胀成 `Vec`。
    pub types: BspTypeSet,
    /// 关联的一类买卖点元素索引
    pub relate_bsp1_element: Option<usize>,
    /// 特征集合。
    ///
    /// 直接复用正式结构，避免只读导出阶段先转 `HashMap` 再转回其它表示。
    pub features: Features,
    /// 是否为目标买卖点
    pub is_target: bool,
}

impl BspInfo {
    /// 公开语义别名：返回关联元素索引。
    pub fn element_idx(&self) -> usize {
        self.element
    }

    /// 笔级 BSP 语义别名：返回 `bi.idx`。
    pub fn bi_idx(&self) -> usize {
        self.element
    }

    /// 线段级 BSP 语义别名：返回 `seg.idx`。
    pub fn seg_idx(&self) -> usize {
        self.element
    }

    /// 公开语义别名：返回 `relate_bsp1` 指向的一类 BSP 索引。
    pub fn relate_bsp1_idx(&self) -> Option<usize> {
        self.relate_bsp1_element
    }

    /// pychan 语义别名：对应 `CBS_Point.type2str()`。
    pub fn type2str(&self) -> String {
        self.types
            .iter()
            .map(|t| t.to_string())
            .collect::<Vec<String>>()
            .join(",")
    }
}

impl<T: Element> From<&CBSPoint<T>> for BspInfo {
    fn from(point: &CBSPoint<T>) -> Self {
        Self {
            element: point.element,
            klu_idx: point.klu_idx,
            is_buy: point.is_buy,
            is_segbsp: point.is_segbsp,
            types: point.types,
            relate_bsp1_element: point.relate_bsp1_element,
            features: point.features.clone(),
            is_target: point.is_target,
        }
    }
}

/// 买卖点结构，对应Python的CBS_Point类
/// Python代码: class CBS_Point(Generic[LINE_TYPE])
#[derive(Debug, Clone)]
pub struct CBSPoint<T: Element> {
    /// 关联的元素（笔或线段）
    pub element: usize,
    /// 关联的K线单元索引
    pub klu_idx: usize,
    /// 是否是买点（true=买点，false=卖点）
    pub is_buy: bool,
    /// 买卖点类型列表
    pub types: BspTypeSet,
    /// 关联的一类买卖点的元素索引
    pub relate_bsp1_element: Option<usize>,
    /// 特征集合
    pub features: Features,
    /// 是否是线段买卖点
    pub is_segbsp: bool,
    /// 是否是目标买卖点
    pub is_target: bool,
    /// 元素类型的标记
    pub _marker: PhantomData<T>,
}

impl<T> CBSPoint<T>
where
    T: Element,
{
    /// 创建新的买卖点，对应Python的__init__方法
    /// Python代码:
    /// def __init__(self, bi: LINE_TYPE, is_buy, bs_type: BSP_TYPE, relate_bsp1: Optional['CBS_Point'], feature_dict=None)
    pub fn new(
        //ctx: &mut AnalysisContext,
        element_idx: usize,
        is_buy: bool,
        bs_type: BSPointType,
        relate_bsp1_element: Option<usize>,
        features: Features,
    ) -> Self {
        Self {
            element: element_idx,
            klu_idx: INVALID_KLU_IDX, // 初始化为无效哨兵，后续在写入路径中设置正确的值
            is_buy,
            types: BspTypeSet::new(bs_type),
            relate_bsp1_element,
            features,
            is_segbsp: false,
            is_target: false,
            _marker: PhantomData,
        }
    }

    pub fn mark_target(&mut self) {
        self.is_target = true;
    }

    /// 添加买卖点类型，对应Python的add_type方法
    pub fn add_type(&mut self, bs_type: BSPointType) {
        self.types.insert(bs_type);
    }

    /// 将类型转换为字符串，对应Python的type2str方法
    pub fn type2str(&self) -> String {
        self.types
            .iter()
            .map(|t| t.to_string())
            .collect::<Vec<String>>()
            .join(",")
    }

    /// 添加特征，对应Python的add_feat方法
    pub fn add_feat(&mut self, key: &str, value: f64) {
        self.features.add_feat(key, value);
    }

    /// 添加特征从另一个Features对象
    pub fn add_feat_from(&mut self, other: &Features) {
        self.features.add_from(other);
    }

    /// 添加特征从字典
    pub fn add_feat_from_dict(&mut self, dict: &HashMap<String, f64>) {
        self.features.add_from_dict(dict);
    }

    pub fn set_relate_bsp1_element(&mut self, relate: Option<usize>) {
        self.relate_bsp1_element = relate;
    }

    pub fn relate_bsp1_element(&self) -> Option<usize> {
        self.relate_bsp1_element
    }
}
