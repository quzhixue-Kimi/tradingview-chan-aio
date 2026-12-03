"""示例：逐步记录BSP特征并训练离线二分类模型"""
import json
import math
import os
from datetime import datetime, timezone
from pathlib import Path
from typing import Optional

from chan_core_py import *


def get_data_path(relative: str) -> str:
    for base in [
        Path(__file__).parent.parent.parent.parent,
        Path(__file__).parent.parent.parent,
        Path.cwd(),
    ]:
        p = base / relative
        if p.exists():
            return str(p)
    return relative


def load_bars(path: str) -> list:
    """读取CSV并转换为BarData列表"""
    import csv

    bars = []
    with open(path, "r") as f:
        reader = csv.reader(f)
        next(reader)  # skip header
        for row in reader:
            if len(row) < 5:
                continue
            dt = datetime.strptime(row[0], "%Y-%m-%d %H:%M:%S").replace(tzinfo=timezone.utc)
            bar = BarData(dt, float(row[1]), float(row[2]), float(row[3]), float(row[4]), 0.0)
            bars.append(bar)
    return bars


def build_demo_config() -> ChanConfig:
    """构建与Python demo5对齐的配置"""
    config = ChanConfig.default()
    config.trigger_step = True
    config.skip_step = 0
    config.print_warning = True

    config.is_strict = True
    config.zs_algo = "normal"

    config.set_divergence_rate(float("inf"))
    config.set_bsp2_follow_1(False)
    config.set_bsp3_follow_1(False)
    config.set_min_zs_cnt(0)
    config.set_bs1_peak(False)

    return config


def sigmoid(x: float) -> float:
    """Sigmoid激活函数"""
    if x >= 0:
        exp = math.exp(-x)
        return 1.0 / (1.0 + exp)
    else:
        exp = math.exp(x)
        return exp / (1.0 + exp)


def dot(lhs: list, rhs: list) -> float:
    """向量点积"""
    return sum(a * b for a, b in zip(lhs, rhs))


def format_time_ms(timestamp_ms: int) -> str:
    """将毫秒时间戳格式化为字符串"""
    dt = datetime.fromtimestamp(timestamp_ms / 1000.0, tz=timezone.utc)
    return dt.strftime("%Y-%m-%d %H:%M:%S")


class StrategySample:
    """被策略记录下来的样本"""
    def __init__(self, bsp_klu_idx: int, is_buy: bool, open_time: str, features: dict):
        self.bsp_klu_idx = bsp_klu_idx
        self.is_buy = is_buy
        self.open_time = open_time
        self.features = features
        self.label: Optional[int] = None
        self.predicted_prob: Optional[float] = None

    def to_dict(self):
        return {
            "bsp_klu_idx": self.bsp_klu_idx,
            "is_buy": self.is_buy,
            "open_time": self.open_time,
            "label": self.label,
            "predicted_prob": self.predicted_prob,
            "features": self.features,
        }


class LogisticModel:
    """逻辑回归模型的持久化结构"""
    def __init__(self, bias: float, weights: list, feature_meta: dict):
        self.bias = bias
        self.weights = weights
        self.feature_meta = feature_meta  # feature_name -> column_index

    def to_dict(self):
        return {
            "bias": self.bias,
            "weights": self.weights,
            "feature_meta": self.feature_meta,
        }

    @classmethod
    def from_dict(cls, d: dict):
        return cls(d["bias"], d["weights"], d["feature_meta"])


def build_feature_meta(samples: list) -> dict:
    """汇总全部特征名并生成稳定列索引"""
    names = set()
    for sample in samples:
        names.update(sample.features.keys())
    return {name: idx for idx, name in enumerate(sorted(names))}


def dense_feature_vector(features: dict, feature_meta: dict) -> list:
    """将特征映射转换为稠密向量"""
    vector = [0.0] * len(feature_meta)
    for name, value in features.items():
        if name in feature_meta:
            vector[feature_meta[name]] = value
    return vector


def collect_strategy_samples(bars: list, freq: CFreq, config: ChanConfig) -> list:
    """逐步推进引擎，并在策略触发时记录样本"""
    engine = ChanEngine(config)
    samples_map = {}
    last_bar_ohlc = None

    for bar in bars:
        engine.push_bar(freq, bar)
        last_bar_ohlc = (bar.open, bar.close)

        latest_bsp = engine.latest_bi_bsp_info()
        if latest_bsp is None:
            continue
        if latest_bsp.klu_idx in samples_map:
            continue

        # Record all BSP-triggered samples (simplified trigger condition)
        features = dict(latest_bsp.features)
        if last_bar_ohlc is not None:
            if abs(last_bar_ohlc[0]) > 1e-10:
                features["open_klu_rate"] = (last_bar_ohlc[1] - last_bar_ohlc[0]) / last_bar_ohlc[0]
            else:
                features["open_klu_rate"] = 0.0

        # Get KLU time from engine metrics
        klu_dicts = engine.get_klu_metrics_dicts()
        last_klu = klu_dicts[-1] if klu_dicts else {"ts": 0}
        open_time = format_time_ms(last_klu["ts"]) if isinstance(last_klu.get("ts"), int) else str(last_klu.get("ts", ""))

        sample = StrategySample(
            bsp_klu_idx=latest_bsp.klu_idx,
            is_buy=latest_bsp.is_buy,
            open_time=open_time,
            features=features,
        )
        print("记录样本: time={} klu_idx={} is_buy={}".format(
            sample.open_time, sample.bsp_klu_idx, sample.is_buy
        ))
        samples_map[sample.bsp_klu_idx] = sample

    return list(samples_map.values())


def label_samples_by_final_bsp(samples: list, bars: list, freq: CFreq, config: ChanConfig):
    """根据全量回放结果给样本打标签"""
    engine = ChanEngine(config)
    for bar in bars:
        engine.push_bar(freq, bar)

    final_bsp_klu = set()
    for info in engine.bi_bsp_infos_latest_first:
        final_bsp_klu.add(info.klu_idx)

    for sample in samples:
        sample.label = 1 if sample.bsp_klu_idx in final_bsp_klu else 0


def train_logistic_regression(samples: list, feature_meta: dict, epochs: int,
                              learning_rate: float, l2: float) -> LogisticModel:
    """训练轻量逻辑回归模型"""
    if not samples:
        raise ValueError("样本为空，无法训练模型")

    labels = [float(s.label or 0) for s in samples]
    positive_count = sum(1 for l in labels if l > 0.5)
    if positive_count == 0 or positive_count == len(labels):
        positive_ratio = max(min(positive_count / len(labels), 1.0 - 1e-6), 1e-6)
        return LogisticModel(
            bias=math.log(positive_ratio / (1.0 - positive_ratio)),
            weights=[0.0] * len(feature_meta),
            feature_meta=feature_meta,
        )

    bias = 0.0
    weights = [0.0] * len(feature_meta)

    for _ in range(epochs):
        for sample in samples:
            x = dense_feature_vector(sample.features, feature_meta)
            y = float(sample.label or 0)
            logit = dot(weights, x) + bias
            prob = sigmoid(logit)
            error = prob - y

            bias -= learning_rate * error
            for idx, value in enumerate(x):
                grad = error * value + l2 * weights[idx]
                weights[idx] -= learning_rate * grad

    return LogisticModel(bias=bias, weights=weights, feature_meta=feature_meta)


def apply_predictions(samples: list, model: LogisticModel):
    """对所有样本打分"""
    for sample in samples:
        x = dense_feature_vector(sample.features, model.feature_meta)
        sample.predicted_prob = sigmoid(dot(model.weights, x) + model.bias)


def calc_accuracy(samples: list) -> float:
    """计算训练集准确率"""
    if not samples:
        return 0.0
    correct = sum(
        1 for s in samples
        if (1 if (s.predicted_prob or 0.0) >= 0.5 else 0) == (s.label or 0)
    )
    return correct / len(samples)


def build_plot_markers(samples: list) -> dict:
    """构建画图标记数据"""
    markers = {}
    for sample in samples:
        label = "√" if sample.label == 1 else "×"
        direction = "down" if sample.is_buy else "up"
        markers[sample.open_time] = {"label": label, "direction": direction}
    return markers


def write_libsvm(path: str, samples: list, feature_meta: dict):
    """按libsvm格式写样本"""
    with open(path, "w") as f:
        for sample in samples:
            label = sample.label or 0
            entries = []
            for name, value in sample.features.items():
                if name in feature_meta:
                    entries.append("{}:{}".format(feature_meta[name], value))
            f.write("{} {}\n".format(label, " ".join(entries)))


def main():
    import argparse
    parser = argparse.ArgumentParser(description="逐步记录BSP特征并训练离线二分类模型")
    parser.add_argument("--input", default=None, help="输入CSV路径")
    parser.add_argument("--freq", default="1m", help="单周期频率")
    parser.add_argument("--limit", type=int, default=0, help="最多读取多少根K线")
    parser.add_argument("--out-dir", default="target/strategy_demo5", help="输出目录")
    parser.add_argument("--epochs", type=int, default=300, help="训练轮数")
    parser.add_argument("--learning-rate", type=float, default=0.05, help="学习率")
    parser.add_argument("--l2", type=float, default=0.0001, help="L2正则强度")
    args = parser.parse_args()

    input_path = args.input or get_data_path("test_data/klu_1m.csv")
    freq = CFreq.parse(args.freq)

    bars = load_bars(input_path)
    if args.limit > 0 and len(bars) > args.limit:
        bars = bars[:args.limit]
    if not bars:
        print("输入数据为空: {}".format(input_path))
        return

    os.makedirs(args.out_dir, exist_ok=True)

    config = build_demo_config()
    samples = collect_strategy_samples(bars, freq, config)
    if not samples:
        print("本次运行未采到任何策略样本，请尝试更长的数据区间")
        return

    feature_meta = build_feature_meta(samples)
    label_samples_by_final_bsp(samples, bars, freq, config)

    libsvm_path = os.path.join(args.out_dir, "feature.libsvm")
    feature_meta_path = os.path.join(args.out_dir, "feature.meta.json")
    model_path = os.path.join(args.out_dir, "model.json")
    samples_path = os.path.join(args.out_dir, "samples.json")
    markers_path = os.path.join(args.out_dir, "markers.json")
    summary_path = os.path.join(args.out_dir, "summary.json")

    write_libsvm(libsvm_path, samples, feature_meta)
    with open(feature_meta_path, "w") as f:
        json.dump(feature_meta, f, indent=2)

    model = train_logistic_regression(samples, feature_meta, args.epochs, args.learning_rate, args.l2)
    with open(model_path, "w") as f:
        json.dump(model.to_dict(), f, indent=2)

    with open(model_path, "r") as f:
        loaded_dict = json.load(f)
    loaded_model = LogisticModel.from_dict(loaded_dict)
    apply_predictions(samples, loaded_model)

    with open(samples_path, "w") as f:
        json.dump([s.to_dict() for s in samples], f, indent=2)

    markers = build_plot_markers(samples)
    with open(markers_path, "w") as f:
        json.dump(markers, f, indent=2)

    accuracy = calc_accuracy(samples)
    positive_count = sum(1 for s in samples if s.label == 1)

    summary = {
        "input": input_path,
        "freq": args.freq,
        "bar_count": len(bars),
        "sample_count": len(samples),
        "positive_count": positive_count,
        "feature_count": len(feature_meta),
        "train_accuracy": accuracy,
        "libsvm_path": libsvm_path,
        "feature_meta_path": feature_meta_path,
        "model_path": model_path,
        "samples_path": samples_path,
        "markers_path": markers_path,
    }
    with open(summary_path, "w") as f:
        json.dump(summary, f, indent=2)

    print("策略样本数: {}".format(len(samples)))
    print("正样本数: {}".format(positive_count))
    print("特征数: {}".format(len(feature_meta)))
    print("训练集准确率: {:.4f}".format(accuracy))
    print("已写出: {}".format(libsvm_path))
    print("已写出: {}".format(feature_meta_path))
    print("已写出: {}".format(model_path))
    print("已写出: {}".format(samples_path))
    print("已写出: {}".format(markers_path))
    print("已写出: {}".format(summary_path))

    print("预测前十条:")
    for sample in samples[:10]:
        print("  klu_idx={} label={} prob={:.6f} is_buy={} open_time={}".format(
            sample.bsp_klu_idx,
            sample.label or 0,
            sample.predicted_prob or 0.0,
            sample.is_buy,
            sample.open_time,
        ))


if __name__ == "__main__":
    main()
