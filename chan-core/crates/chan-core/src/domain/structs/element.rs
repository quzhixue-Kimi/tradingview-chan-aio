// 元素模块根：只保留对外导出，避免把端点快照、统一接口与 provider 接口挤在同一处。
mod endpoint;
mod providers;
mod traits;

pub use endpoint::ElementEndpointSnapshot;
pub use providers::{ElementProvider, SegProvider, ZSProvider};
pub use traits::Element;
