"""Backend selection. Common value API does not promise identical algorithms.

Each engine consumes complete bars whose timestamps represent available_at in UTC.
Native objects remain available via .native for explicitly backend-specific research.
Only the single-timeframe 1m/5m/15m/30m/1h subset is shared here.
"""
from datetime import datetime, timezone
import math
from pathlib import Path
import importlib
import sys
from functools import wraps


def _without_bytecode(method):
    @wraps(method)
    def guarded(*args, **kwargs):
        previous = sys.dont_write_bytecode
        sys.dont_write_bytecode = True
        try:
            return method(*args, **kwargs)
        finally:
            sys.dont_write_bytecode = previous
    return guarded


def _validate(dt, o, h, l, c, v):
    if not isinstance(dt, datetime) or dt.tzinfo is None or dt.utcoffset() is None:
        raise ValueError('timezone-aware datetime required')
    if dt.microsecond:
        raise ValueError('complete bars require whole-second timestamps')
    if not all(math.isfinite(x) for x in (o, h, l, c, v)) or v < 0 or h < max(o, c) or l > min(o, c) or h < l:
        raise ValueError('invalid OHLCV')
    return dt.astimezone(timezone.utc)


class RustBackend:
    backend = 'chan_core'

    def __init__(self, freq_seconds, config):
        from ._native import ChanEngine, CFreq, ChanConfig
        if config is None:
            config = ChanConfig.default()
            config.trigger_step = True
        if not isinstance(config, ChanConfig):
            raise TypeError('chan_core requires native ChanConfig; Python config keys are not silently translated')
        if not config.trigger_step:
            raise ValueError('research backend requires trigger_step=True')
        self.native = ChanEngine(config)
        self.freq = CFreq(freq_seconds)
        self._last = None

    def push_bar(self, dt, open, high, low, close, volume):
        dt = _validate(dt, open, high, low, close, volume)
        if self._last is not None and dt <= self._last:
            raise ValueError('strictly increasing time required')
        self.native.on_bar(self.native.klu_count(), self.freq,
                           int(dt.timestamp()) * 1000, open, high, low, close, volume)
        self._last = dt

    def counts(self):
        e = self.native
        return dict(klu=e.klu_count(), klc=e.klc_count(), bi=e.bi_count(), seg=e.seg_count())

    def bsps(self):
        return tuple(dict(element=b.element, klu_idx=b.klu_idx, is_buy=b.is_buy,
                          types=tuple(sorted(b.types)))
                     for b in self.native.bi_bsp_infos)


class PythonBackend:
    backend = 'chan_py'

    @_without_bytecode
    def __init__(self, freq_seconds, config, source):
        if source is None:
            raise ValueError('chan_py requires an explicit fixed python_source directory')
        source = Path(source).resolve(strict=True)
        if not (source / 'Chan.py').is_file():
            raise ValueError('python_source must contain Chan.py')
        # Upstream uses top-level imports. Reject collisions rather than replacing modules.
        names = ('Chan', 'ChanConfig', 'Common', 'KLine', 'Bi', 'Seg', 'ZS', 'BuySellPoint', 'Math', 'Combiner')
        for name, mod in list(sys.modules.items()):
            if name.split('.')[0] in names:
                path = getattr(mod, '__file__', None)
                if path and not Path(path).resolve().is_relative_to(source):
                    raise ImportError(f'conflicting upstream module: {name}')
        previous_bytecode = sys.dont_write_bytecode
        sys.dont_write_bytecode = True
        sys.path.insert(0, str(source))
        try:
            Chan = importlib.import_module('Chan').CChan
            Config = importlib.import_module('ChanConfig').CChanConfig
            enums = importlib.import_module('Common.CEnum')
            self._CTime = importlib.import_module('Common.CTime').CTime
            self._KLU = importlib.import_module('KLine.KLine_Unit').CKLine_Unit
        finally:
            sys.path.remove(str(source))
            sys.dont_write_bytecode = previous_bytecode
        names_by_seconds = {60:'K_1M', 300:'K_5M', 900:'K_15M', 1800:'K_30M', 3600:'K_60M'}
        self.freq = getattr(enums.KL_TYPE, names_by_seconds[freq_seconds])
        self._fields = enums.DATA_FIELD
        values = dict(config or {})
        if values.get('trigger_step', True) is not True:
            raise ValueError('research backend requires trigger_step=True')
        values['trigger_step'] = True
        self.native = Chan(code='RESEARCH', lv_list=[self.freq], config=Config(values))
        self._last = None

    @_without_bytecode
    def push_bar(self, dt, open, high, low, close, volume):
        dt = _validate(dt, open, high, low, close, volume)
        if self._last is not None and dt <= self._last:
            raise ValueError('strictly increasing time required')
        f = self._fields
        t = self._CTime(dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second, auto=False)
        t.ts = dt.timestamp()  # upstream CTime uses host timezone; provide the UTC epoch explicitly
        klu = self._KLU({f.FIELD_TIME:t, f.FIELD_OPEN:open, f.FIELD_HIGH:high,
                         f.FIELD_LOW:low, f.FIELD_CLOSE:close, f.FIELD_VOLUME:volume})
        self.native.trigger_load({self.freq:[klu]})
        self._last = dt

    def counts(self):
        e = self.native[self.freq]
        return dict(klu=sum(len(k) for k in e), klc=len(e), bi=len(e.bi_list), seg=len(e.seg_list))

    def bsps(self):
        return tuple(dict(element=b.bi.idx, klu_idx=b.klu.idx, is_buy=b.is_buy,
                          types=tuple(sorted(t.value for t in b.type)))
                     for b in self.native.get_latest_bsp(idx=0, number=0))


def create_engine(backend='chan_py', *, freq_seconds=900, config=None, python_source=None):
    """Select a backend for a NEW run; no silent fallback or mid-run state transfer.

    Config objects are backend-specific; record effective configurations in the caller.
    Common API: push_bar(aware_dt, o,h,l,c,volume), counts(), bsps(), native.
    """
    if freq_seconds not in (60, 300, 900, 1800, 3600):
        raise ValueError('shared backend supports 1m/5m/15m/30m/1h only')
    if backend == 'chan_core':
        return RustBackend(freq_seconds, config)
    if backend == 'chan_py':
        return PythonBackend(freq_seconds, config, python_source)
    raise ValueError(f'unknown backend: {backend}')
