"""Combined acceptance used by recorded engineering experiment."""
from pathlib import Path
import json,os,subprocess,sys
work=Path(__file__).resolve().parent.parent
artifact=Path(os.environ['CHAN_ARTIFACT_DIR']);artifact.mkdir(parents=True,exist_ok=True)
metrics={};used_data=[]
for name in ['check_release_core.py','check_python.py']:
    result=subprocess.run([sys.executable,str(work/'local'/name)],check=True,cwd=work,
        env=dict(os.environ,PYTHONDONTWRITEBYTECODE='1'),text=True,capture_output=True)
    print(result.stdout,end='');print(result.stderr,end='',file=sys.stderr)
    if name=='check_release_core.py':
        values=json.loads(result.stdout.strip().splitlines()[-1])
        metrics.update(values['metrics']);used_data.extend(values.get('used_data',[]))
    else:
        metrics.update(json.loads((artifact/'metrics.json').read_text()))
(artifact/'metrics.json').write_text(json.dumps(metrics,indent=2)+'\n')
print(json.dumps({'metrics':metrics,'used_data':used_data}))
