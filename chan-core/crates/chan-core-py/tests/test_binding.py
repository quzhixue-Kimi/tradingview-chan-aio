"""Contract tests use synthetic bars, never execute source trading scripts."""
from datetime import datetime, timedelta, timezone
import math
from pathlib import Path
import unittest
import chan_core_py as c


def columns(n=1200):
    ts, o, h, l, cl, v = [], [], [], [], [], []
    for i in range(n):
        a=100+math.sin(i*.07)*8+math.sin(i*.013)*3
        b=a+math.sin(i*.31)*.5
        ts.append(1704067200000+i*60000); o.append(a);cl.append(b)
        h.append(max(a,b)+.5);l.append(min(a,b)-.5);v.append(10.)
    return ts,o,h,l,cl,v


def signature(bsps):
    return [(b.element,b.klu_idx,b.is_buy,tuple(b.types)) for b in bsps]


class BindingTests(unittest.TestCase):
    def test_rust_facade_matches_nonempty_native_bsps(self):
        engine = c.create_engine('chan_core', freq_seconds=60)
        self.assertEqual(engine.bsps(), ())
        seen = set()
        for ts, *ohlcv in zip(*columns()):
            engine.push_bar(datetime.fromtimestamp(ts / 1000, timezone.utc), *ohlcv)
            native = engine.native.bi_bsp_infos
            expected = tuple(dict(element=b.element, klu_idx=b.klu_idx, is_buy=b.is_buy,
                                  types=tuple(sorted(b.types))) for b in native)
            self.assertEqual(engine.bsps(), expected)
            seen.update(t for b in native for t in b.types)
        self.assertIn('1', seen)

    def test_rust_facade_sorts_composite_native_types(self):
        from types import SimpleNamespace
        from chan_core_py.backends import RustBackend

        backend = object.__new__(RustBackend)
        point = SimpleNamespace(element=3, klu_idx=20, is_buy=False,
                                types=['3b', '2s', '1p', '3a', '2', '1'])
        backend.native = SimpleNamespace(bi_bsp_infos=[point])
        self.assertEqual(backend.bsps(), (dict(element=3, klu_idx=20, is_buy=False,
                                               types=('1', '1p', '2', '2s', '3a', '3b')),))

    def test_config_roundtrip_without_optional_pyyaml(self):
        import json
        cfg=c.ChanConfig.default();cfg.trigger_step=True
        values=cfg.to_dict()
        self.assertEqual(values,json.loads(cfg.to_json()))
        self.assertEqual(c.ChanConfig.from_json(json.dumps(values)).to_dict(),values)

    def test_timezone_and_pre_epoch(self):
        with self.assertRaises(ValueError):c.BarData(datetime(2024,1,1),1,2,0,1)
        dt=datetime(1969,12,31,23,59,59,tzinfo=timezone.utc)
        self.assertEqual(c.BarData(dt,1,2,0,1).dt,dt)
        self.assertEqual(c.BarData(dt.astimezone(timezone(timedelta(hours=8))),1,2,0,1).dt,dt)

    def test_invalid_ohlc_and_frequency(self):
        for args in [(1,0,0,1,0),(1,2,0,float('nan'),0),(1,2,0,1,-1)]:
            with self.assertRaises(ValueError):c.BarData(datetime.now(timezone.utc),*args)
        with self.assertRaises(ValueError):c.CFreq(0)

    def test_order_and_input_rejection_preserves_state(self):
        e=c.ChanEngine();f=c.CFreq(60)
        e.on_bar(0,f,1,1,2,0,1)
        for idx,ts in [(0,2),(1,1),(5,2)]:
            with self.assertRaises(ValueError):e.on_bar(idx,f,ts,1,2,0,1)
        self.assertEqual(e.klu_count(),1)

    def test_batch_equals_incremental_at_every_step_and_changes(self):
        args=columns();cfg=c.ChanConfig.default();cfg.trigger_step=True
        batch=c.replay_batch(*args,config=cfg)
        e=c.ChanEngine(cfg);freq=c.CFreq(60);counts=[];changes=[];states=[];prev=[]
        for i,row in enumerate(zip(*args)):
            e.on_bar(i,freq,*row)
            counts.append((e.klc_count(),e.bi_count(),e.seg_count(),len(e.get_zs())))
            sig=signature(e.bi_bsp_infos)
            if sig!=prev:changes.append(i);states.append(sig);prev=sig
        self.assertEqual(batch.counts,counts)
        self.assertEqual(batch.changed_at,changes)
        self.assertEqual([signature(x) for x in batch.bsp_changes()],states)
        self.assertGreater(e.bi_count(),10)
        self.assertEqual([(b.begin_value,b.end_value) for b in batch.final_bis],[(b.begin_value,b.end_value) for b in e.get_bis()])

    def test_frozen_history_and_range(self):
        a=columns(500);e=c.ChanEngine();f=c.CFreq(60)
        for i,row in enumerate(zip(*a)):e.on_bar(i,f,*row)
        old=e.bis_range(0,1)[0];saved=(old.begin_value,old.end_value,old.end_klu_idx)
        klc=e.klcs_range(0,1)[0]
        self.assertLessEqual(klc.raw_low,klc.low)
        for i in range(500,600):e.on_bar(i,f,1704067200000+i*60000,100,101,99,100)
        self.assertEqual((old.begin_value,old.end_value,old.end_klu_idx),saved)
        with self.assertRaises((AttributeError,TypeError)):old.end_value=0
        with self.assertRaises(ValueError):e.bis_range(2,1)

    def test_batch_invalid_columns_and_false_step(self):
        a=columns(2)
        with self.assertRaises(ValueError):c.replay_batch(a[0],[],*a[2:])
        a[0][1]=a[0][0]
        with self.assertRaises(ValueError):c.replay_batch(*a)
        cfg=c.ChanConfig.default();cfg.trigger_step=False
        with self.assertRaises(ValueError):c.replay_batch(*columns(2),config=cfg)

    def test_explicit_switch_and_python_prefix(self):
        root=next(p for p in Path(__file__).resolve().parents if (p/'configs/standards.json').exists())
        args=columns(100)
        engines=[c.create_engine('chan_core',freq_seconds=60),c.create_engine('chan_py',freq_seconds=60,python_source=root/'vendor/chan.py-main')]
        for e in engines:
            for row in zip(*args):
                ts,*values=row;e.push_bar(datetime.fromtimestamp(ts/1000,timezone.utc),*values)
            self.assertEqual(e.counts()['klu'],100)
            self.assertIsInstance(e.bsps(),tuple)
        with self.assertRaises(ValueError):c.create_engine('missing')
        with self.assertRaises(ValueError):c.create_engine('chan_py')

    def test_real_fixture_batch_and_incremental(self):
        import csv
        root=next(p for p in Path(__file__).resolve().parents if (p/'configs/standards.json').exists())
        path=root/'data/fixtures/chan-core-tg26048/klu_1m_first10000.csv'
        args=[[] for _ in range(6)]
        with path.open() as stream:
            for i,row in enumerate(csv.DictReader(stream)):
                if i>=2000:break
                dt=datetime.strptime(row['time'],'%Y-%m-%d %H:%M:%S').replace(tzinfo=timezone.utc)
                vals=[int(dt.timestamp())*1000]+[float(row[k]) for k in ('open','high','low','close')]+[0.0]
                for col,value in zip(args,vals):col.append(value)
        cfg=c.ChanConfig.default();cfg.trigger_step=True
        a=c.replay_batch(*args,config=cfg)
        engine=c.ChanEngine(cfg);freq=c.CFreq(60);expected=[]
        for i,row in enumerate(zip(*args)):
            engine.on_bar(i,freq,*row)
            expected.append((engine.klc_count(),engine.bi_count(),engine.seg_count(),len(engine.get_zs())))
        self.assertEqual(a.counts,expected)
        self.assertEqual(len(a.counts),2000)

    def test_reference_source_remains_readonly(self):
        import shutil,subprocess,sys,tempfile,os
        root=next(p for p in Path(__file__).resolve().parents if (p/'configs/standards.json').exists())
        with tempfile.TemporaryDirectory() as d:
            source=Path(d)/'reference'
            shutil.copytree(root/'vendor/chan.py-main',source,ignore=shutil.ignore_patterns('__pycache__'))
            code="import sys; sys.dont_write_bytecode=False; import chan_core_py as c; e=c.create_engine('chan_py',freq_seconds=60,python_source=sys.argv[1]); from datetime import datetime,timezone; e.push_bar(datetime(2024,1,1,tzinfo=timezone.utc),1,2,.5,1,0)"
            env=dict(os.environ);env.pop('PYTHONDONTWRITEBYTECODE',None)
            subprocess.run([sys.executable,'-c',code,str(source)],check=True,env=env)
            self.assertEqual(list(source.rglob('*.pyc')),[])

    def test_multitimeframe_smoke(self):
        cfg=c.ChanConfig.default();cfg.trigger_step=True
        f=c.CFreq.from_str_list('1m,5m')
        multi=c.CMultiChan(f,base_freq=f[0],configs={'1m':cfg,'5m':cfg})
        for row in zip(*columns(30)):
            ts,*v=row;multi.push_bar(c.BarData(datetime.fromtimestamp(ts/1000,timezone.utc),*v))
        self.assertGreater(multi.stats_for(f[0])['klu_count'],0)

if __name__=='__main__':unittest.main()
