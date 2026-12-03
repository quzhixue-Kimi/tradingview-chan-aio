// 主配置体 ChanConfig 的字段定义
//! 主配置结构体定义

use super::{
    BSPointConfig, BSPointTypeSet, BiConfig, CSegConfig, GlobalConfig, IndicatorConfigs, ZSConfig,
};
use crate::BSPointType;
use serde::de::{self, SeqAccess, Visitor};
use serde::ser::SerializeTuple;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// 主配置结构体 - 完全层次化设计
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChanConfig {
    /// 笔配置
    #[serde(default)]
    pub bi_config: BiConfig,

    /// 线段配置
    #[serde(default)]
    pub seg_config: CSegConfig,

    /// 中枢配置
    #[serde(default)]
    pub zs_config: ZSConfig,

    /// 买卖点配置
    #[serde(rename = "bs_point_config", default)]
    pub bs_point_config: BSPointConfig,

    /// 线段买卖点配置
    #[serde(
        rename = "seg_bs_point_config",
        default = "BSPointConfig::default_for_seg"
    )]
    pub seg_bs_point_config: BSPointConfig,

    /// 扁平化买卖点类型别名（对齐 Python bs_type），仅用于反序列化后写入 b_conf/s_conf
    #[serde(default, rename = "bs_type")]
    pub bs_type_flat: Option<RawBsType>,
    /// 扁平化线段买卖点类型别名（Python bs_type-seg）
    #[serde(default, rename = "bs_type-seg")]
    pub bs_type_seg_flat: Option<RawBsType>,

    /// 全局配置
    #[serde(default)]
    pub global_config: GlobalConfig,

    /// 技术指标配置组
    #[serde(default)]
    pub indicators: IndicatorConfigs,
}

/// 用于chan_configs格式的核心配置结构（不包含全局配置和技术指标）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChanCoreConfig {
    /// 笔配置
    #[serde(default)]
    pub bi_config: BiConfig,

    /// 线段配置
    #[serde(default)]
    pub seg_config: CSegConfig,

    /// 中枢配置
    #[serde(default)]
    pub zs_config: ZSConfig,

    /// 买卖点配置
    #[serde(rename = "bs_point_config", default)]
    pub bs_point_config: BSPointConfig,

    /// 线段买卖点配置
    #[serde(
        rename = "seg_bs_point_config",
        default = "BSPointConfig::default_for_seg"
    )]
    pub seg_bs_point_config: BSPointConfig,

    #[serde(default, rename = "bs_type")]
    pub bs_type_flat: Option<RawBsType>,
    #[serde(default, rename = "bs_type-seg")]
    pub bs_type_seg_flat: Option<RawBsType>,
}

impl Default for ChanConfig {
    fn default() -> Self {
        Self {
            bi_config: BiConfig::default(),
            seg_config: CSegConfig::default(),
            zs_config: ZSConfig::default(),
            bs_point_config: BSPointConfig::default(),
            seg_bs_point_config: BSPointConfig::default_for_seg(),
            bs_type_flat: None,
            bs_type_seg_flat: None,
            global_config: GlobalConfig::default(),
            indicators: IndicatorConfigs::default(),
        }
    }
}

impl Default for ChanCoreConfig {
    fn default() -> Self {
        Self {
            bi_config: BiConfig::default(),
            seg_config: CSegConfig::default(),
            zs_config: ZSConfig::default(),
            bs_point_config: BSPointConfig::default(),
            seg_bs_point_config: BSPointConfig::default_for_seg(),
            bs_type_flat: None,
            bs_type_seg_flat: None,
        }
    }
}

// 转换实现：从ChanCoreConfig到ChanConfig
impl From<ChanCoreConfig> for ChanConfig {
    fn from(core_config: ChanCoreConfig) -> Self {
        Self {
            bi_config: core_config.bi_config,
            seg_config: core_config.seg_config,
            zs_config: core_config.zs_config,
            bs_point_config: core_config.bs_point_config,
            seg_bs_point_config: core_config.seg_bs_point_config,
            bs_type_flat: core_config.bs_type_flat,
            bs_type_seg_flat: core_config.bs_type_seg_flat,
            global_config: GlobalConfig::default(),
            indicators: IndicatorConfigs::default(),
        }
    }
}

impl ChanConfig {
    /// 创建新的配置实例
    pub fn new() -> Self {
        Self::default()
    }

    /// 从路径加载配置
    pub fn from_path<P: AsRef<std::path::Path>>(path: P) -> Result<Self, crate::ConfigError> {
        use crate::config::serde::{ConfigLoader, DefaultConfigLoader};
        let mut cfg = DefaultConfigLoader::load_from_path(path)?;
        cfg.apply_flat_bs_types()?;
        cfg.validate()?; // Rust 提前校验（线段 MACD 仅允许 slope/amp）
        Ok(cfg)
    }

    /// 从路径加载配置；若请求的是仓库内置样例配置但文件未随仓库携带，则回退默认配置。
    pub fn from_path_or_default_sample<P: AsRef<std::path::Path>>(
        path: P,
    ) -> Result<Self, crate::ConfigError> {
        let input = path.as_ref();
        let resolved = crate::common::resolve_runtime_path(input);
        if resolved.exists() {
            return Self::from_path(&resolved);
        }

        if is_builtin_sample_config_path(input) || is_builtin_sample_config_path(&resolved) {
            return Ok(Self::default());
        }

        Self::from_path(input)
    }

    /// 保存配置到路径
    pub fn save_to_path<P: AsRef<std::path::Path>>(
        &self,
        path: P,
    ) -> Result<(), crate::ConfigError> {
        use crate::config::serde::ConfigFormat;
        let path = path.as_ref();
        let format = ConfigFormat::from_extension(path)?;
        let content = self.save_to_str(format)?;
        std::fs::write(path, content)?;
        Ok(())
    }

    /// 保存配置到字符串
    pub fn save_to_str(
        &self,
        format: crate::config::serde::ConfigFormat,
    ) -> Result<String, crate::ConfigError> {
        use crate::config::serde::formats;
        match format {
            crate::config::serde::ConfigFormat::Toml => formats::TomlHandler::save(self),
            crate::config::serde::ConfigFormat::Json => formats::JsonHandler::save(self),
            crate::config::serde::ConfigFormat::Yaml => formats::YamlHandler::save(self),
        }
    }

    /// 从chan_configs YAML格式加载
    pub fn from_chan_configs_yaml<P: AsRef<std::path::Path>>(
        path: P,
        config_name: &str,
    ) -> Result<Self, crate::ConfigError> {
        let content = std::fs::read_to_string(path)?;
        let yaml_value: serde_yml::Value = serde_yml::from_str(&content)?;

        // 导航到 chan_configs -> config_name
        let chan_configs = yaml_value.get("chan_configs").ok_or_else(|| {
            crate::ConfigError::LogicError("Missing chan_configs section".to_string())
        })?;

        let config_data = chan_configs.get(config_name).ok_or_else(|| {
            crate::ConfigError::LogicError(format!(
                "Missing config '{}' in chan_configs",
                config_name
            ))
        })?;

        // 使用ChanCoreConfig反序列化，然后转换为ChanConfig
        let mut core_config: ChanCoreConfig = serde_yml::from_value(config_data.clone())?;
        core_config.apply_flat_bs_types()?;
        let mut config: ChanConfig = core_config.into();
        config.apply_flat_bs_types()?;
        config.validate()?;
        Ok(config)
    }

    /// 保存到chan_configs YAML格式
    pub fn save_to_chan_configs_yaml<P: AsRef<std::path::Path>>(
        &self,
        path: P,
        config_name: &str,
    ) -> Result<(), crate::ConfigError> {
        // 创建ChanCoreConfig（只包含核心配置，不包含全局配置和技术指标）
        let core_config = ChanCoreConfig {
            bi_config: self.bi_config.clone(),
            seg_config: self.seg_config.clone(),
            zs_config: self.zs_config.clone(),
            bs_point_config: self.bs_point_config.clone(),
            seg_bs_point_config: self.seg_bs_point_config.clone(),
            bs_type_flat: self.bs_type_flat.clone(),
            bs_type_seg_flat: self.bs_type_seg_flat.clone(),
        };

        let config_value = serde_yml::to_value(&core_config)?;

        let mut chan_configs_mapping = serde_yml::Mapping::new();
        chan_configs_mapping.insert(
            serde_yml::Value::String(config_name.to_string()),
            config_value,
        );

        let final_structure = serde_yml::Value::Mapping({
            let mut root_mapping = serde_yml::Mapping::new();
            root_mapping.insert(
                serde_yml::Value::String("chan_configs".to_string()),
                serde_yml::Value::Mapping(chan_configs_mapping),
            );
            root_mapping
        });

        let yaml_content = serde_yml::to_string(&final_structure)?;
        std::fs::write(path, yaml_content)?;

        Ok(())
    }

    /// 验证配置的完整性
    pub fn validate(&self) -> Result<(), crate::ConfigError> {
        self.bi_config.validate()?;
        self.seg_config.validate()?;
        self.zs_config.validate()?;
        self.bs_point_config.validate()?;
        // 与 Python 行为不一致（Python 在运行时才报错），已获授权提前截断
        self.seg_bs_point_config.validate_for_seg()?;
        self.global_config.validate()?;
        self.indicators.validate()?;
        Ok(())
    }

    /// 将扁平化 bs_type/bs_type-seg 写入目标类型集合，模拟 Python set_bsp_config
    pub fn apply_flat_bs_types(&mut self) -> Result<(), crate::ConfigError> {
        if let Some(raw) = &self.bs_type_flat {
            let set = parse_bs_types(raw)?;
            self.bs_point_config.b_conf.target_types = set.clone();
            self.bs_point_config.s_conf.target_types = set;
        }
        if let Some(raw) = &self.bs_type_seg_flat {
            let set = parse_bs_types(raw)?;
            self.seg_bs_point_config.b_conf.target_types = set.clone();
            self.seg_bs_point_config.s_conf.target_types = set;
        }
        Ok(())
    }

    /// 检查配置是否为默认值
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// 判断路径是否指向仓库内置的样例配置别名。
fn is_builtin_sample_config_path(path: &std::path::Path) -> bool {
    let normalized = path
        .to_string_lossy()
        .replace('\\', "/")
        .trim_start_matches("./")
        .to_string();
    matches!(
        normalized.as_str(),
        "test_data/chan_config.yaml"
            | "../test_data/chan_config.yaml"
            | "test_data/chan_config.toml"
            | "../test_data/chan_config.toml"
    )
}

impl ChanCoreConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn validate(&self) -> Result<(), crate::ConfigError> {
        self.bi_config.validate()?;
        self.seg_config.validate()?;
        self.zs_config.validate()?;
        self.bs_point_config.validate()?;
        // 与 Python 行为不一致（Python 在运行时才报错），已获授权提前截断
        self.seg_bs_point_config.validate_for_seg()?;
        Ok(())
    }

    pub fn apply_flat_bs_types(&mut self) -> Result<(), crate::ConfigError> {
        if let Some(raw) = &self.bs_type_flat {
            let set = parse_bs_types(raw)?;
            self.bs_point_config.b_conf.target_types = set.clone();
            self.bs_point_config.s_conf.target_types = set;
        }
        if let Some(raw) = &self.bs_type_seg_flat {
            let set = parse_bs_types(raw)?;
            self.seg_bs_point_config.b_conf.target_types = set.clone();
            self.seg_bs_point_config.s_conf.target_types = set;
        }
        Ok(())
    }
}

/// 支持字符串（逗号分隔）或列表形式的 bs_type 解析，对齐 Python set_bsp_config
#[derive(Debug, Clone, PartialEq)]
pub enum RawBsType {
    List(Vec<String>),
    Str(String),
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum HumanRawBsType {
    List(Vec<String>),
    Str(String),
}

impl Serialize for RawBsType {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        if serializer.is_human_readable() {
            // 与 Python 行为保持一致：人类可读格式允许字符串或列表
            match self {
                RawBsType::List(v) => HumanRawBsType::List(v.clone()).serialize(serializer),
                RawBsType::Str(s) => HumanRawBsType::Str(s.clone()).serialize(serializer),
            }
        } else {
            // bincode 等二进制格式使用显式标签，避免 deserialize_any 不被支持
            let mut tup = serializer.serialize_tuple(2)?;
            match self {
                RawBsType::List(v) => {
                    tup.serialize_element(&0u8)?;
                    tup.serialize_element(v)?;
                }
                RawBsType::Str(s) => {
                    tup.serialize_element(&1u8)?;
                    tup.serialize_element(s)?;
                }
            }
            tup.end()
        }
    }
}

impl<'de> Deserialize<'de> for RawBsType {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        if deserializer.is_human_readable() {
            let helper = HumanRawBsType::deserialize(deserializer)?;
            Ok(match helper {
                HumanRawBsType::List(v) => RawBsType::List(v),
                HumanRawBsType::Str(s) => RawBsType::Str(s),
            })
        } else {
            struct BinaryVisitor;

            impl<'de> Visitor<'de> for BinaryVisitor {
                type Value = RawBsType;

                fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                    formatter.write_str("a tagged RawBsType tuple (tag, payload)")
                }

                fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
                where
                    A: SeqAccess<'de>,
                {
                    let tag: u8 = seq
                        .next_element()?
                        .ok_or_else(|| de::Error::invalid_length(0, &self))?;
                    match tag {
                        0 => {
                            let data: Vec<String> = seq
                                .next_element()?
                                .ok_or_else(|| de::Error::invalid_length(1, &self))?;
                            Ok(RawBsType::List(data))
                        }
                        1 => {
                            let data: String = seq
                                .next_element()?
                                .ok_or_else(|| de::Error::invalid_length(1, &self))?;
                            Ok(RawBsType::Str(data))
                        }
                        other => Err(de::Error::custom(format!(
                            "invalid RawBsType tag {}",
                            other
                        ))),
                    }
                }
            }

            deserializer.deserialize_tuple(2, BinaryVisitor)
        }
    }
}

fn parse_bs_types(raw: &RawBsType) -> Result<BSPointTypeSet, crate::ConfigError> {
    let items: Vec<String> = match raw {
        RawBsType::List(v) => v.clone(),
        RawBsType::Str(s) => s.split(',').map(|t| t.trim().to_string()).collect(),
    };

    let mut set = BSPointTypeSet::new();
    for t in items {
        let mapped = match t {
            ref x if x.eq_ignore_ascii_case("1") => BSPointType::T1,
            ref x if x.eq_ignore_ascii_case("1p") => BSPointType::T1P,
            ref x if x.eq_ignore_ascii_case("2") => BSPointType::T2,
            ref x if x.eq_ignore_ascii_case("2s") => BSPointType::T2S,
            ref x if x.eq_ignore_ascii_case("3a") => BSPointType::T3A,
            ref x if x.eq_ignore_ascii_case("3b") => BSPointType::T3B,
            other => {
                return Err(crate::ConfigError::LogicError(format!(
                    "unknown bs_type entry: {}",
                    other
                )));
            }
        };
        set.insert(mapped);
    }
    Ok(set)
}

#[cfg(test)]
mod tests {
    use super::ChanConfig;
    use crate::MACDAlgo;
    use tempfile::NamedTempFile;

    #[test]
    fn from_chan_configs_yaml_validates_after_loading() {
        let mut config = ChanConfig::default();
        config.seg_bs_point_config.b_conf.macd_algo = MACDAlgo::Peak;

        let file = NamedTempFile::new().expect("temp file");
        config
            .save_to_chan_configs_yaml(file.path(), "bad")
            .expect("save invalid config fixture");

        let err = ChanConfig::from_chan_configs_yaml(file.path(), "bad")
            .expect_err("chan_configs 入口必须执行最终配置校验");
        assert!(
            err.to_string().contains("seg_bs_point_config.macd_algo"),
            "错误应指向线段 BSP MACD 配置，实际: {err}"
        );
    }
}
