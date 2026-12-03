// 笔基础属性：集中方向、确认态、链表索引与 BSP 绑定等轻量行为。
use super::*;

impl CBi {
    // pychan/Bi/Bi.py: property self.idx
    pub(super) fn element_idx(&self) -> i32 {
        self.idx as i32
    }

    // pychan/Bi/Bi.py: property self.dir
    pub(super) fn element_dir(&self) -> Direction {
        self.direction
    }

    // pychan/Bi/Bi.py: property self.is_sure
    pub(super) fn element_is_sure(&self) -> bool {
        self.is_sure
    }

    // pychan/Bi/Bi.py: def is_down(self)
    pub(super) fn element_is_down(&self) -> bool {
        self.direction == Direction::Down
    }

    // pychan/Bi/Bi.py: def is_up(self)
    pub(super) fn element_is_up(&self) -> bool {
        self.direction == Direction::Up
    }

    // pychan/Bi/Bi.py: property self.seg_idx / def set_seg_idx(self, idx)
    pub(super) fn element_set_seg_idx(&mut self, idx: Option<usize>) {
        self.seg_idx = idx;
    }

    // pychan/Bi/Bi.py: self.parent_seg = seg
    pub(super) fn element_set_parent_seg_idx(&mut self, idx: Option<usize>) {
        self.parent_seg_idx = idx;
    }

    pub(super) fn element_seg_idx(&self) -> Option<usize> {
        self.seg_idx
    }

    pub(super) fn element_parent_seg_idx(&self) -> Option<usize> {
        self.parent_seg_idx
    }

    pub(super) fn element_next_idx(&self) -> Option<usize> {
        self.next_idx
    }

    pub(super) fn element_set_next_idx(&mut self, idx: Option<usize>) {
        self.next_idx = idx;
        self.detached_next_endpoint = None;
    }

    pub(super) fn element_set_bsp(&mut self, bsp: Option<Rc<RefCell<CBSPoint<Self>>>>) {
        self.bsp = bsp;
    }

    pub(super) fn element_bsp(&self) -> Option<Rc<RefCell<CBSPoint<Self>>>> {
        self.bsp.clone()
    }
}
