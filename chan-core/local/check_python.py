"""Build, install and accept the local native wheel in the shared environment."""
from pathlib import Path
import hashlib
import importlib.util
import json
import os
import platform
import statistics
import subprocess
import sys
import time
import unittest

WORK=Path(__file__).resolve().parent.parent
ROOT=next(p for p in WORK.parents if (p/'configs/standards.json').is_file())
PY=ROOT/'.venv/bin/python'
TARGET=ROOT/'data/cache/chan-core-python-target'
PKG=WORK/'crates/chan-core-py'
ART=Path(os.environ.get('CHAN_ARTIFACT_DIR') or os.environ.get('CHAN_CHECK_DIR') or ROOT/'data/artifacts/chan-core-python-check')
ART.mkdir(parents=True,exist_ok=True)
ENV=dict(os.environ,CARGO_TARGET_DIR=str(TARGET),PYTHONDONTWRITEBYTECODE="1")


def run(args):
    p=subprocess.run([str(x) for x in args],cwd=WORK,env=ENV,text=True,capture_output=True)
    (ART/'last-command.log').write_text(p.stdout+p.stderr)
    if p.returncode:
        print(p.stdout+p.stderr);raise RuntimeError(f'failed {args}')
    return p.stdout


def main():
    wheels=ART/'wheels';wheels.mkdir(exist_ok=True)
    run([ROOT/'.venv/bin/maturin','build','--release','--locked','--manifest-path',PKG/'Cargo.toml','-i',PY,'-o',wheels])
    choices=list(wheels.glob('chan_core_py-0.2.3-cp314-cp314-macosx*_arm64.whl'))
    if len(choices)!=1:raise RuntimeError('expected one wheel for validated macOS arm64 / CPython3.14')
    wheel=choices[0]
    run([PY,'-m','pip','install','--no-deps','--force-reinstall',wheel])
    # Use a subprocess with shared interpreter to avoid global-python package mismatch.
    if Path(sys.executable).resolve()!=PY.resolve():
        raise RuntimeError('execute check_python.py using shared .venv interpreter')
    import chan_core_py as c
    spec=importlib.util.spec_from_file_location('binding_tests',PKG/'tests/test_binding.py')
    fixture=importlib.util.module_from_spec(spec);spec.loader.exec_module(fixture)
    run(['cargo','build','--release','--locked','--manifest-path',PKG/'Cargo.toml','--example','native_benchmark'])
    # The archived 2024-10 CSV belongs to the final holdout.
    names = [name for name in unittest.defaultTestLoader.getTestCaseNames(fixture.BindingTests)
             if name != 'test_real_fixture_batch_and_incremental']
    suite = unittest.TestSuite(fixture.BindingTests(name) for name in names)
    result = unittest.TextTestRunner().run(suite)
    if not result.wasSuccessful():
        raise RuntimeError('binding regression failed')
    contract_tests = result.testsRun
    n=20000;args=fixture.columns(n);cfg=c.ChanConfig.default();cfg.trigger_step=True
    native=[];batch=[];captured=[]
    for _ in range(5):
        ref=json.loads(run([TARGET/'release/examples/native_benchmark',n]));native.append(ref['seconds'])
        start=time.perf_counter();output=c.replay_batch(*args,config=cfg,capture_bsp=False);batch.append(time.perf_counter()-start)
        assert list(output.counts[-1])==ref['final_counts']
        start=time.perf_counter();full=c.replay_batch(*args,config=cfg,capture_bsp=True);captured.append(time.perf_counter()-start)
        assert output.counts==full.counts
    ratio=statistics.median(batch)/statistics.median(native)
    # Frozen before measurement in L0007: counts-only batch <= 1.5x pure core.
    assert ratio<=1.5, f'binding overhead {ratio:.3f} exceeds 1.5'
    # Diagnostic cross-engine comparison; no blanket parity claim.
    values=fixture.columns(1200)
    rust=c.create_engine('chan_core',freq_seconds=60)
    python=c.create_engine('chan_py',freq_seconds=60,python_source=ROOT/'vendor/chan.py-main')
    from datetime import datetime,timezone
    differing=0;first=None
    for i,row in enumerate(zip(*values)):
        ts,*v=row;dt=datetime.fromtimestamp(ts/1000,timezone.utc)
        for engine in (rust,python):engine.push_bar(dt,*v)
        a,b=rust.counts(),python.counts()
        if a!=b:
            differing+=1
            if first is None:first={'bar':i,'rust':a,'python':b}
    report={'status':'passed','wheel':str(wheel.relative_to(ROOT)),
        'wheel_sha256':hashlib.sha256(wheel.read_bytes()).hexdigest(),
        'python':sys.version,'platform':platform.platform(),'machine':platform.machine(),
        'unit_contract_tests':contract_tests,'benchmark_bars':n,'repeats':5,
        'native_seconds':native,'batch_seconds':batch,'batch_with_bsp_changes_seconds':captured,
        'batch_to_native_ratio':ratio,'threshold':1.5,
        'python_diagnostic':{'bars':1200,'count_difference_bars':differing,'first_difference':first,
          'qualification':'fixed synthetic workload and backend defaults; not a full configuration/feature parity certification'},
        'limitations':['Only CPython3.14 macOS arm64 wheel validated','Full chan-quant feature compatibility not certified',
                      'Batch change log tracks BSP identities/types, not every-bar feature values','No financial performance experiment']}
    (ART/'python-acceptance.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
    metrics={'python_binding_contract_tests':{'value':contract_tests,'unit':'tests'},'python_batch_to_native_ratio':{'value':ratio,'unit':'ratio'},'python_batch_bars':{'value':n,'unit':'bars'}}
    (ART/'metrics.json').write_text(json.dumps(metrics,indent=2)+'\n')
    print(json.dumps(report,ensure_ascii=False))

if __name__=='__main__':main()
