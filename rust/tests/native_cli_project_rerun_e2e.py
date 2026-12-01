#!/usr/bin/env python3
"""Isolated native CLI + daemon Project Run node rerun regression."""
import json, os, pathlib, shutil, socket, subprocess, tempfile, time

base=pathlib.Path(__file__).resolve().parents[2]
target=pathlib.Path(os.environ.get('CARGO_TARGET_DIR',str(base/'rust/target')))
binary=target/'debug/agents-relay-rust'; daemon=target/'debug/agents-relayd-rust'
temp_root=pathlib.Path.home()/'Workspace/.tmp/relay-project-rerun-e2e'
temp_root.mkdir(parents=True,exist_ok=True)
root=pathlib.Path(tempfile.mkdtemp(prefix='run-',dir=temp_root)).resolve()
project=root/'fixture'; run=project/'runs/2026-12-01-test'; run.mkdir(parents=True)
(root/'stores').mkdir()
(project/'AGENTS.md').write_text('Isolated project rerun test\n')
(project/'README.md').write_text('Temporary deterministic fixture\n')
graph=project/'graph.mmd'
graph.write_text('flowchart LR\nsource[agent:source] --> editor[agent:editor]\nsource --> sibling[agent:sibling]\neditor --> finish[agent:finish]\nsibling --> finish\n')
manifest=project/'project.run.json'
manifest.write_text(json.dumps({'schemaVersion':1,'rerunEnabled':True,'input':{'type':'path'},'reviewEnabled':False}))
for name in ['source','editor','sibling','finish']:
    (project/'agents/.shortcut').mkdir(parents=True,exist_ok=True)
    (project/f'agents/{name}.agent.md').write_text(f'---\nname: {name}\ncapabilities: [script]\n---\n# {name}\n')
    (project/f'agents/.shortcut/{name}.agent.mjs').write_text(
        "export async function run({input}) { return {status:'COMPLETED',output:{taskId:input.taskId,execution:input.executionId,rerun:input.projectRerun||null,request:input.instructionInput||null,predecessors:input.predecessorOutputs},artifacts:[]} }\n")
subprocess.run(['git','init','-q','-b','main'],cwd=project,check=True)
subprocess.run(['git','add','.'],cwd=project,check=True)
subprocess.run(['git','-c','user.name=Fixture','-c','user.email=fixture@example.invalid','commit','-qm','fixture'],cwd=project,check=True)
run_input=run/'neo-project-run.input.md'; run_input.write_text(f'# Run\n- Canonical run: {run}\n')
original=run/'neo-project-run.result.json'
sock=socket.socket(); sock.bind(('127.0.0.1',0)); port=sock.getsockname()[1]; sock.close()
log=(root/'daemon.log').open('w')
env=os.environ.copy(); env.pop('AGENTS_RELAY_STORE_DIR',None); env['AGENTS_RELAY_RESOURCE_ROOT']=str(base); env['AGENTS_RELAY_SCRIPT_NODE']=shutil.which('node') or 'node'
p=subprocess.Popen([str(daemon),'--isolated-write-store-dir',str(root/'stores'),'--workspace-root',str(root),'--repo','fixture','--port',str(port),'--interval','100'],cwd=base,env=env,stdout=subprocess.DEVNULL,stderr=log)
def cli(args,ok=True):
    r=subprocess.run([str(binary),*args,'--port',str(port)],cwd=base,env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,timeout=30)
    if ok and r.returncode: raise RuntimeError(f'{args}: {r.stderr}')
    if not ok: assert r.returncode!=0,(args,r.stdout); return r
    return json.loads(r.stdout)
def show(): return cli(['job','show','--id',jid,'--repo','fixture'])
def settled(path):
    for _ in range(300):
        j=show()
        if j['state']=='COMPLETED' and path.exists(): return j
        time.sleep(.1)
    raise RuntimeError(str(j)[-5000:])
def nodes(path): return json.loads(path.read_text())['output']['nodes']
try:
    for _ in range(200):
        try: socket.create_connection(('127.0.0.1',port),timeout=.2).close(); break
        except OSError: time.sleep(.05)
    created=cli(['job','create','--repo','fixture','--project-root',str(project),'--objective','Isolated Project Run rerun','--no-review','--preflight=true','--project-run-manifest',str(manifest),'--coordinator-graph-file',str(graph),'--coordinator-input-file',str(run_input),'--coordinator-output-path',str(original),'--coordinator-project-root',str(project),'--coordinator-workspace-root',str(root)])
    jid=created['job']; root_coord=created['taskId']
    cli(['job','run','--id',jid,'--task-id',root_coord,'--workspace-root',str(root)])
    before=settled(original); original_bytes=original.read_bytes(); base_nodes=nodes(original)
    args=['project','rerun','--id',jid,'--repo','fixture','--from','editor','--request-id','rerun-one','--input','Revise editor using new user direction']
    manifest_original=manifest.read_bytes(); manifest.write_text(json.dumps({'schemaVersion':1,'rerunEnabled':False,'input':{'type':'path'}}))
    cli(args+['--dry-run'],ok=False); manifest.write_bytes(manifest_original)
    dry=cli(args+['--dry-run']); assert dry['status']=='DRY_RUN' and show()==before
    first=cli(args); path=pathlib.Path(first['outputPath']); assert path.parent.name=='.dag-node-results'
    duplicate=cli(args); assert duplicate['idempotent'] and duplicate['revisionTaskId']==first['revisionTaskId']
    cli(['project','rerun','--id',jid,'--repo','fixture','--from','editor','--request-id','rerun-while-active','--input','active request'],ok=False)
    cli(args[:-1]+['different input'],ok=False)
    after=settled(path); task=next(t for t in after['tasks'] if t['id']==first['revisionTaskId'])
    assert sum(1 for t in after['tasks'] if t['title']=='Coordinator')==1
    assert next(t for t in after['tasks'] if t['id']==root_coord)['state']=='SUCCEEDED'
    assert task['revision']['originalTaskId']==base_nodes['editor']['taskId']
    result=json.loads(path.read_text()); assert result['output']['request']=='Revise editor using new user direction'
    assert result['output']['rerun']['requestId']=='rerun-one'
    latest_finish=next(t for t in after['tasks'] if t.get('revision',{}).get('originalTaskId')==base_nodes['finish']['taskId'] and t['state']=='SUCCEEDED')
    assert pathlib.Path(latest_finish['output']['path']).name==latest_finish['id']+'.json'
    finish_result=json.loads(pathlib.Path(latest_finish['output']['path']).read_text())
    assert finish_result['output']['rerun']['revisionKind']=='revalidate'
    assert finish_result['output']['rerun']['requestId']=='rerun-one'
    assert latest_finish['revision']['projectRunId']==jid and latest_finish['revision']['requestId']=='rerun-one'
    assert finish_result['output']['predecessors']['editor']['taskId']==first['revisionTaskId']
    task_input=json.loads(task['input'])
    assert task_input['projectRerun']['beforeRunHead']==task['result']['data']['dag_result_proof']['runHead']
    assert original.read_bytes()==original_bytes
    second_args=['project','rerun','--id',jid,'--repo','fixture','--from','editor','--request-id','rerun-two','--input','Second rerun direction']
    second=cli(second_args); path2=pathlib.Path(second['outputPath']); assert path2!=path
    final=settled(path2); assert next(t for t in final['tasks'] if t['id']==root_coord)['state']=='SUCCEEDED'
    assert sum(1 for t in final['tasks'] if t['title']=='Coordinator')==1
    newest_finish=max((t for t in final['tasks'] if t.get('revision',{}).get('originalTaskId')==base_nodes['finish']['taskId'] and t['state']=='SUCCEEDED'),key=lambda t:t['createdAt'])
    newest_finish_result=json.loads(pathlib.Path(newest_finish['output']['path']).read_text())
    assert newest_finish_result['output']['predecessors']['editor']['taskId']==second['revisionTaskId']
    assert original.read_bytes()==original_bytes
    edited=pathlib.Path(second['outputPath']); edited.write_text(edited.read_text()+' ')
    changed=cli(['project','rerun','--id',jid,'--repo','fixture','--from','editor','--request-id','edited','--dry-run'])
    assert changed['status']=='DRY_RUN' and show()==final
    edited.write_text('not json')
    cli(['project','rerun','--id',jid,'--repo','fixture','--from','editor','--request-id','invalid-result','--dry-run'],ok=False)
    print('NATIVE_PROJECT_DAG_RERUN_E2E_PASS',flush=True)
except Exception:
    log.flush()
    print('ISOLATED_DAEMON_LOG', (root/'daemon.log').read_text()[-5000:], flush=True)
    raise
finally:
    p.terminate()
    try: p.wait(timeout=4)
    except subprocess.TimeoutExpired: p.kill(); p.wait()
    log.close()
    if os.environ.get('KEEP_PROJECT_RERUN_E2E')!='1': shutil.rmtree(root)
