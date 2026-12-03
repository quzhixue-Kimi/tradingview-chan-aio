// 线段中枢统计：集中多笔中枢缓存刷新与读取。
use super::super::*;

impl<T: Element + ElementProvider> CSeg<T> {
    /// 清空中枢索引列表，对齐 Python `clear_zs_lst`。
    pub fn clear_zs_lst(&mut self) {
        self.zs_lst.clear();
        self.multi_bi_zs_cache = SegMultiBiZsCache {
            ready: true,
            ..SegMultiBiZsCache::default()
        };
    }

    /// 使用正式附着后的中枢索引顺序刷新多笔中枢缓存。
    pub fn refresh_multi_bi_zs_cache_from_ordered(
        &mut self,
        zs_list: &[CZS<T>],
        ordered_zs_indices: &[usize],
    ) where
        T: ZSProvider,
    {
        let mut first_idx = None;
        let mut final_idx = None;
        let mut count = 0usize;

        for &zs_idx in ordered_zs_indices {
            if zs_idx >= zs_list.len() || zs_list[zs_idx].is_one_bi_zs_fast() {
                continue;
            }
            if first_idx.is_none() {
                first_idx = Some(zs_idx);
            }
            final_idx = Some(zs_idx);
            count += 1;
        }

        self.multi_bi_zs_cache = SegMultiBiZsCache {
            ready: true,
            first_idx,
            final_idx,
            count,
        };
    }

    /// 获取第一个多笔中枢，对齐 Python `get_first_multi_bi_zs`。
    pub fn get_first_multi_bi_zs<'ctx>(&self, ctx: &'ctx AnalysisCore) -> Option<&'ctx CZS<T>>
    where
        T: ZSProvider,
    {
        let zs_list = T::get_zs_list(ctx);
        if let Some(zs_idx) = self.multi_bi_zs_cache.first_idx {
            if zs_idx < zs_list.len() && !zs_list[zs_idx].is_one_bi_zs_fast() {
                return Some(&zs_list[zs_idx]);
            }
        }

        for &zs_idx in &self.zs_lst {
            if zs_idx < zs_list.len() {
                let zs = &zs_list[zs_idx];
                if !zs.is_one_bi_zs_fast() {
                    return Some(zs);
                }
            }
        }
        None
    }

    /// 迭代所有多笔中枢，对齐 Python `get_multi_bi_zs_lst`。
    pub fn iter_multi_bi_zs<'ctx>(
        &'ctx self,
        ctx: &'ctx AnalysisCore,
    ) -> impl Iterator<Item = &'ctx CZS<T>> + 'ctx
    where
        T: ZSProvider,
    {
        let zs_list = T::get_zs_list(ctx);
        self.zs_lst.iter().filter_map(move |&zs_idx| {
            if zs_idx >= zs_list.len() {
                return None;
            }
            let zs = &zs_list[zs_idx];
            (!zs.is_one_bi_zs_fast()).then_some(zs)
        })
    }

    /// 获取所有多笔中枢列表，对齐 Python `get_multi_bi_zs_lst`。
    pub fn get_multi_bi_zs_list<'ctx>(&'ctx self, ctx: &'ctx AnalysisCore) -> Vec<&'ctx CZS<T>>
    where
        T: ZSProvider,
    {
        self.iter_multi_bi_zs(ctx).collect()
    }

    /// 获取最后一个多笔中枢，对齐 Python `get_final_multi_bi_zs`。
    pub fn get_final_multi_bi_zs<'ctx>(&self, ctx: &'ctx AnalysisCore) -> Option<&'ctx CZS<T>>
    where
        T: ZSProvider,
    {
        let zs_list = T::get_zs_list(ctx);
        if let Some(zs_idx) = self.multi_bi_zs_cache.final_idx {
            if zs_idx < zs_list.len() && !zs_list[zs_idx].is_one_bi_zs_fast() {
                return Some(&zs_list[zs_idx]);
            }
        }

        let mut zs_idx = self.zs_lst.len();
        while zs_idx > 0 {
            zs_idx -= 1;
            let zs_ref_idx = self.zs_lst[zs_idx];
            if zs_ref_idx < zs_list.len() {
                let zs = &zs_list[zs_ref_idx];
                if !zs.is_one_bi_zs_fast() {
                    return Some(zs);
                }
            }
        }
        None
    }

    /// 获取多笔中枢数量，对齐 Python `get_multi_bi_zs_cnt`。
    pub fn get_multi_bi_zs_cnt(&self, ctx: &AnalysisCore) -> usize
    where
        T: ZSProvider,
    {
        // 与旧仓库主路径一致：按当前 `zs_lst` 现场统计，避免缓存未刷新时误判为 0。
        let zs_list = T::get_zs_list(ctx);
        let mut count = 0;
        for &zs_idx in &self.zs_lst {
            if zs_idx < zs_list.len() && !zs_list[zs_idx].is_one_bi_zs_fast() {
                count += 1;
            }
        }
        count
    }
}
