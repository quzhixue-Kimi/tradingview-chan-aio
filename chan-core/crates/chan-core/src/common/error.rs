// 定义 chan-core 全局错误类型与结果别名
use std::fmt;
use thiserror::Error;

/// 错误代码枚举，对应 Python 中的 ErrCode（保持数值一致）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum ErrCode {
    // chan错误
    CommonError = 1,
    SrcDataNotFound = 3,
    SrcDataTypeErr = 4,
    ParaError = 5,
    ExtraKluErr = 6,
    SegEndValueErr = 7,
    SegEigenErr = 8,
    BiErr = 9,
    CombinerErr = 10,
    PlotErr = 11,
    ModelError = 12,
    SegLenErr = 13,
    EnvConfErr = 14,
    UnknownDbType = 15,
    FeatureError = 16,
    ConfigError = 17,
    SrcDataFormatError = 18,
    ElementIndexOutOfBounds = 19,

    // 交易错误
    SignalExisted = 101,
    RecordNotExist = 102,
    RecordAlreadyOpened = 103,
    QuotaNotEnough = 104,
    RecordNotOpened = 105,
    TradeUnlockFail = 106,
    PlaceOrderFail = 107,
    ListOrderFail = 108,
    CancelOrderFail = 109,
    GetFutuPriceFail = 110,
    GetFutuLotSizeFail = 111,
    OpenRecordNotWatching = 112,
    GetHoldingQtyFail = 113,
    RecordClosed = 114,
    RequestTradingDaysFail = 115,
    CoverOrderIdNotUnique = 116,
    SignalTraded = 117,

    // K线数据错误
    PriceBelowZero = 201,
    KlDataNotAlign = 202,
    KlDataInvalid = 203,
    KlTimeInconsistent = 204,
    TradeInfoTooMuchZero = 205,
    KlNotMonotonous = 206,
    SnapshotErr = 207,
    Suspension = 208, // 疑似停牌
    StockIpoTooLate = 209,
    NoData = 210,
    StockNotActive = 211,
    StockPriceNotActive = 212,
}

impl fmt::Display for ErrCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let code = *self as i32;
        write!(f, "错误码: {}", code)
    }
}

/// 统一错误类型：细分错误来源，携带 ErrCode 与文本原因
#[derive(Error, Debug)]
pub enum ChanError {
    #[error("{1} (code={0})")]
    Parameter(ErrCode, String),

    #[error("{1} (code={0})")]
    Config(ErrCode, String),

    #[error("{1} (code={0})")]
    DataSource(ErrCode, String),

    #[error("{1} (code={0})")]
    KlDataInvalid(ErrCode, String),

    #[error("{1} (code={0})")]
    Calculation(ErrCode, String),

    #[error("{1} (code={0})")]
    Combiner(ErrCode, String),

    #[error("{1} (code={0})")]
    Bi(ErrCode, String),

    #[error("{1} (code={0})")]
    Seg(ErrCode, String),

    #[error("{1} (code={0})")]
    Zs(ErrCode, String),

    #[error("{1} (code={0})")]
    Bsp(ErrCode, String),

    #[error("{1} (code={0})")]
    Indicator(ErrCode, String),

    #[error("{1} (code={0})")]
    IndexError(ErrCode, String),

    #[error("{1} (code={0})")]
    Logic(ErrCode, String),

    #[error("IO错误: {0}")]
    Io(#[from] std::io::Error),

    #[error("{1} (code={0})")]
    Common(ErrCode, String),

    #[error("{1} (code={0})")]
    NotImplemented(ErrCode, String),
}

/// 创建错误的便捷宏（保持与 Python 侧错误分组一致）
#[macro_export]
macro_rules! chan_error {
    ($err_type:ident, $err_code:expr, $msg:expr) => {
        ChanError::$err_type($err_code, $msg.to_string())
    };
}

pub type Result<T> = std::result::Result<T, ChanError>;
