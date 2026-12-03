// 线段模块根：只保留共享依赖、模块接线和对外导出，避免一个文件同时承载缓存、枚举、结构与构造逻辑。
mod caches;
mod calculations;
mod constructor;
mod model;
mod reason;
mod traits;

use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::rc::Rc;

use crate::{
    AnalysisCore, CBi, CTrendLine, CZS, KLineUnit,
    common::{Direction, ErrCode, MACDAlgo, Result, TrendLineSide},
    pipeline::CEigenFX,
};
use serde::{Deserialize, Serialize};

use super::bsp::CBSPoint;
use super::element::{Element, ElementProvider, SegProvider, ZSProvider};

pub use caches::{SegMetricCache, SegMultiBiZsCache};
pub use model::CSeg;
pub(crate) use model::CSegEndpoint;
pub use reason::SegReason;
