// 定义跟踪开关与标志位（可由环境变量扩展）
macro_rules! define_flag {
    ($fn_name:ident, $env:literal) => {
        #[inline]
        /// 返回对应的 trace 开关（当前为占位实现）
        pub fn $fn_name() -> bool {
            // 预留 `$env` 形参是为了后续按环境变量接线，当前版本统一关闭。
            false
        }
    };
}

define_flag!(trace_bsp_cal_enabled, "TRACE_BSP_CAL");
define_flag!(trace_bsp_snapshot_enabled, "TRACE_BSP_SNAPSHOT");
define_flag!(trace_bsp_last_sure_enabled, "TRACE_BSP_LAST_SURE");
define_flag!(trace_bsp_final_state_enabled, "TRACE_BSP_FINAL_STATE");
define_flag!(trace_snapshot_enabled, "TRACE_SNAPSHOT");
define_flag!(trace_zs_entry_enabled, "TRACE_ZS_ENTRY");
define_flag!(trace_zs_seg_enabled, "TRACE_ZS_SEG");
define_flag!(trace_zs_stage_enabled, "TRACE_ZS_STAGE");
