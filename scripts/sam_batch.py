"""One lazy, local CPU predictor per registered batch. Uses only owned run files for IPC."""
from __future__ import annotations
import argparse
from contextlib import ExitStack
from copy import deepcopy
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import uuid

from bootstrap import activate_paths, entrypoint, skill_root

if __name__ == '__main__':
    entrypoint('layered' if 'serve' in sys.argv[1:2] else 'basic')
else:
    activate_paths()

from workspace import MARKER, inside_run, validate_run

TICKET = 'sam-batch.json'
IDLE_SECONDS = 15
WAIT_SECONDS = 240


def read(path):
    return json.loads(path.read_text(encoding='utf-8'))


def atomic(path, value):
    tmp = path.with_name('.b'+uuid.uuid4().hex[:12])
    try:
        tmp.write_text(json.dumps(value,ensure_ascii=True),encoding='utf-8')
        os.replace(tmp,path)
    finally:
        tmp.unlink(missing_ok=True)


def owned(run):
    run = Path(run).absolute()
    source = Path(read(inside_run(run,Path(MARKER)))['source'])
    return validate_run(source,run)


def session(run):
    """Both run and anchor must agree about membership. Never accept arbitrary IPC paths."""
    _,run,_,_ = owned(run)
    ticket = read(inside_run(run,Path(TICKET)))
    token = ticket['token']
    if not isinstance(token,str) or len(token)!=32 or uuid.UUID(hex=token).hex!=token:
        raise ValueError('Invalid SAM batch identifier.')
    _,anchor,_,_ = owned(ticket['anchor'])
    folder = inside_run(anchor,Path('sb-'+token[:12]))
    config = read(inside_run(anchor,folder/'members.json'))
    if config['token'] != token or str(run) not in config['runs']:
        raise ValueError('SAM batch membership changed.')
    return folder,config


def start(runs):
    runs = [owned(run)[1] for run in runs]
    if not 2<=len(runs)<=8 or len(set(runs))!=len(runs):
        raise ValueError('Register 2 to 8 distinct complex image runs.')
    # A retry may reuse the same registration, but cannot steal a run from another live batch.
    if all((r/TICKET).is_file() for r in runs):
        folder,config = session(runs[0])
        if set(config['runs'])==set(map(str,runs)) and all(session(r)[0]==folder for r in runs):
            return {'status':'registered','runs':len(runs),'anchor':str(runs[0])}
    if any((r/TICKET).exists() for r in runs):
        raise ValueError('A run is already registered to a different or incomplete SAM batch.')
    token = uuid.uuid4().hex
    folder = inside_run(runs[0],Path('sb-'+token[:12]))
    folder.mkdir()
    config = {'token':token,'runs':list(map(str,runs))}
    atomic(folder/'members.json',config)
    made = []
    try:
        for r in runs:
            path = inside_run(r,Path(TICKET))
            with path.open('x',encoding='utf-8') as f:
                made.append(path)
                json.dump({'token':token,'anchor':str(runs[0])},f)
    except BaseException:
        for p in made:
            p.unlink(missing_ok=True)
        raise
    return {'status':'registered','runs':len(runs),'anchor':str(runs[0])}


def alive(pid):
    if os.name=='nt':
        import ctypes
        from ctypes import wintypes
        api=ctypes.WinDLL('kernel32',use_last_error=True)
        api.OpenProcess.restype=wintypes.HANDLE
        handle=api.OpenProcess(0x100000, False, pid)
        if not handle:
            return ctypes.get_last_error()==5
        try:
            return api.WaitForSingleObject(wintypes.HANDLE(handle),0)==258
        finally:
            api.CloseHandle(wintypes.HANDLE(handle))
    try:
        os.kill(pid,0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True


def stop(runs):
    folder,_ = session(runs[0])
    atomic(folder/'stop.json',True)
    deadline = time.monotonic()+WAIT_SECONDS
    while (folder/'launch').exists() and not (folder/'closed.json').exists():
        path=folder/'pid.json'
        if path.exists() and not alive(read(path)):
            break
        if time.monotonic()>deadline:
            raise ValueError('SAM batch is still busy; retry stop before cleaning its anchor.')
        time.sleep(.1)
    return {'status':'stopped'}


def launch(folder,anchor):
    try:
        with (folder/'launch').open('x'):
            pass
    except FileExistsError:
        return
    # The submitting renderer already resolved the proper layered interpreter. No install or probe.
    try:
        script=skill_root()/'scripts'/'sam_batch.py'
        env={**os.environ, **{k:str(Path(anchor)/'runtime-temp') for k in ('TMP','TEMP','TMPDIR')}}
        child = subprocess.Popen([sys.executable,'-B',str(script),'serve','--runs',anchor],
            stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,
            creationflags=getattr(subprocess,'CREATE_NO_WINDOW',0),cwd=script.parent,env=env)
        atomic(folder/'pid.json',child.pid)
    except OSError:
        atomic(folder/'closed.json',{'reason':'launch failed'})


def submit(run,plan,pending):
    try:
        folder,config = session(run)
    except FileNotFoundError:
        return None  # The coordinator has already finished the anchor.
    if (folder/'closed.json').exists() or (folder/'stop.json').exists():
        return None
    job = uuid.uuid4().hex[:16]
    req = folder/('q-'+job+'.json')
    reply = folder/('r-'+job+'.json')
    started = time.perf_counter()
    atomic(req,{'token':config['token'],'run':str(run),'plan':plan,
                'checkpoint':pending[0][3]['checkpoint_sha256'], 'targets':[[r['id'],i] for r,i,*_ in pending]})
    launch(folder,config['runs'][0])
    while True:
        if reply.is_file():
            result = read(reply)
            if 'error' in result:
                raise ValueError('SAM batch inference: '+result['error'])
            timing=result['timing']
            timing['queue_seconds']=round(max(0,time.perf_counter()-started-timing['import_load_seconds']-timing['predict_cache_seconds']),3)
            return timing
        closed = (folder/'closed.json').exists()
        pid_file = folder/'pid.json'
        if not closed and time.perf_counter()-started>2 and pid_file.is_file():
            closed = not alive(read(pid_file))
        expired = time.perf_counter()-started>WAIT_SECONDS
        if closed or expired:
            try:
                req.unlink()
                return None  # Removed before service could claim it.
            except FileNotFoundError:
                if reply.is_file():
                    continue
                if closed:
                    # No worker can write further; a one-shot render can safely replace partial predictions.
                    return None
                raise ValueError('SAM batch is still processing this request; inspect worker before retry.')
        time.sleep(.06)


def run_request(folder,config,req,predictor,manifest,load_seconds):
    import layers
    data=read(req)
    if data['token']!=config['token'] or data['run'] not in config['runs']:
        raise ValueError('Unregistered SAM request.')
    source,run,_,record=owned(data['run'])
    if session(run)[0]!=folder:
        raise ValueError('SAM run membership changed during submission.')
    plan=data['plan']
    if record['source_sha256']!=plan['source_sha256']:
        raise ValueError('SAM request does not match the prepared source.')
    rgb,_,_=layers.color_engine.read_image(source)
    # Validation normalizes integer coordinates; keep the exact submitted JSON for cache names.
    layers.validate_plan(deepcopy(plan),source,rgb.shape[:2])
    if manifest['checkpoint_sha256']!=data['checkpoint']:
        raise ValueError('Loaded MobileSAM checkpoint differs from the requesting renderer.')
    regions={r['id']:r for r in plan['regions']}
    pending=[]
    cache=inside_run(run,Path('sam_cache'))
    for name,index in data['targets']:
        region=regions[name]
        target=region['selector']['targets'][index]
        ctx=layers.sam_cache_context(plan,manifest,region,target,index,rgb.shape[:2])
        path=inside_run(run,layers.sam_cache_path(cache,ctx))
        pending.append((region,index,target,ctx,path))
    started=time.perf_counter()
    layers.predict_mobile_targets(predictor,rgb,plan,run,manifest,pending)
    predictor.reset_image()  # Release image features while retaining model parameters.
    return {'execution':'batch','uncached_targets':len(pending),'import_load_seconds':round(load_seconds,3),
            'predict_cache_seconds':round(time.perf_counter()-started,3)}


def serve(anchor):
    folder,config=session(anchor)
    predictor=None
    last=time.monotonic()
    # Keep the global inference slot until the predictor is dropped; this bounds both CPU and model copies.
    try:
        with ExitStack() as scope:
            while folder.is_dir() and not (folder/'stop.json').exists():
                queued=next(iter(sorted(folder.glob('q-*.json'))),None)
                if queued is None:
                    if time.monotonic()-last>IDLE_SECONDS:
                        break
                    time.sleep(.06)
                    continue
                job=queued.name[2:]
                claimed=folder/('w-'+job)
                try:
                    queued.rename(claimed)
                except FileNotFoundError:
                    continue
                load_seconds=0.
                try:
                    if predictor is None:
                        import layers
                        root=layers.skill_root()
                        scope.enter_context(layers.inference_slot(root))
                        started=time.perf_counter()
                        manifest=layers.bundle_check(root)
                        predictor=layers.load_mobile_predictor(root)
                        load_seconds=time.perf_counter()-started
                    result={'timing':run_request(folder,config,claimed,predictor,manifest,load_seconds)}
                except Exception as exc:
                    result={'error':str(exc)}
                atomic(folder/('r-'+job),result)
                last=time.monotonic()
                if predictor is None:
                    break  # Failed initialization must release the slot.
            del predictor
    finally:
        if folder.is_dir():
            atomic(folder/'closed.json',{'reason':'worker exited'})


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('action',choices=('start','stop','serve'))
    p.add_argument('--runs',required=True,nargs='+',type=Path)
    args=p.parse_args()
    if args.action=='serve':
        serve(args.runs[0])
        return
    print(json.dumps((start if args.action=='start' else stop)(args.runs)))


if __name__=='__main__':
    main()