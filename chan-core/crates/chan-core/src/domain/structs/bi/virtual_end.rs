// 笔尾端更新：集中确定尾、虚尾与恢复虚尾的正式写回。
use super::*;

impl CBi {
    // 以下 4 个方法必须精确对齐 Python 正式语义，保证笔状态正确。

    /// 对应 Python `CBi.append_sure_end()`。
    pub fn append_sure_end(&mut self, end_klc_idx: usize) {
        self.sure_end.push(end_klc_idx);
    }

    /// 对应 Python `CBi.restore_from_virtual_end()`。
    pub(crate) fn restore_from_virtual_end(
        &mut self,
        sure_end_idx: usize,
        end_peak_idx: usize,
        endpoint_cache: BiEndpointCache,
    ) {
        self.is_sure = true;
        self.used_to_be_sure = true;
        self.update_new_end(sure_end_idx, end_peak_idx, endpoint_cache);
        self.sure_end.clear();
    }

    /// 对应 Python `CBi.update_virtual_end()`。
    pub(crate) fn update_virtual_end(
        &mut self,
        end_klc_idx: usize,
        end_peak_idx: usize,
        endpoint_cache: BiEndpointCache,
    ) {
        self.append_sure_end(self.end_klc_idx);
        self.update_new_end(end_klc_idx, end_peak_idx, endpoint_cache);
        self.used_to_be_sure = self.is_sure;
        self.is_sure = false;
    }

    /// 对应 Python `CBi.update_new_end()`。
    pub(crate) fn update_new_end(
        &mut self,
        new_klc_idx: usize,
        end_peak_idx: usize,
        endpoint_cache: BiEndpointCache,
    ) {
        self.end_klc_idx = new_klc_idx;
        self.set_end_peak_idx(end_peak_idx);
        self.apply_endpoint_cache(endpoint_cache);
    }
}
