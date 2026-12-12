#!/usr/bin/env node
// Opt-in, bounded live ingress smoke. Never creates a Relay Job or touches
// the production audit/SQLite store; real inference is separately authorized.
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {mkdtempSync, mkdirSync, readFileSync, writeFileSync, existsSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';

const execute=process.argv.includes('--infer');
const cli=process.env.AGENTS_RELAY_CLI_BIN || 'agents-relay';
const scratch=mkdtempSync(join(tmpdir(),'relay-route-cli-e2e-'));
const store=join(scratch,'stores');
const audit=join(scratch,'decision-audit.jsonl');
mkdirSync(store,{recursive:true});
const env={...process.env,AGENTS_RELAY_STORE_DIR:store};
function call(args,input,timeout=45_000){
  const result=spawnSync(cli,args,{
    input,encoding:'utf8',env,timeout,maxBuffer:32*1024*1024,
  });
  if(result.error)throw result.error;
  return result;
}
function route(input,expectSuccess=true){
  const result=call(['route','--input-file','-'],JSON.stringify(input));
  if(!expectSuccess){
    assert.notEqual(result.status,0,'invalid route accepted');
    return result.stderr.trim();
  }
  assert.equal(result.status,0,'routing failed: '+result.stderr.trim().slice(0,200));
  const response=JSON.parse(result.stdout);
  assert.equal(response.selection.workerId,'codex');
  assert.match(response.routing.decidedBy,/^execution-router:/);
  assert.ok(response.model.model,'selected configured model must exist');
  return response;
}
function jobCount(){
  const result=call(['job','list']);
  assert.equal(result.status,0,'cannot inspect job count');
  const records=JSON.parse(result.stdout);
  assert.ok(Array.isArray(records),'expected native job list');
  return records.length;
}
try{
  const before=jobCount();
  const defaultRoute=route({});
  const neo=route({eligibleProfiles:['neo']});
  assert.equal(neo.model.profile,'neo');
  assert.equal(neo.routing.decidedBy,'execution-router:single-choice');
  const preferred=route({routingPreferences:{profile:'zai'}});
  assert.equal(preferred.model.profile,'zai');
  const hard=route({routingPreferences:{profile:'zai'},
    routingConstraints:{profile:'neo'}});
  assert.equal(hard.model.profile,'neo');
  const excluded=route({routingPreferences:{profile:'zai'},
    excludedRoutes:[{profile:'zai'}]});
  assert.notEqual(excluded.model.profile,'zai');
  assert.match(route({routingConstraints:{model:'nonexistent-route-e2e'}},false),
    /No executable worker\+model route/);
  assert.match(route({routingConstraints:{unexpected:'no'}},false),
    /invalid identifier/);
  const inputFile=join(scratch,'route.json');
  writeFileSync(inputFile,JSON.stringify({eligibleProfiles:['zai']}));
  const fromFile=call(['route','--input-file',inputFile]);
  assert.equal(fromFile.status,0,'file input failed');
  assert.equal(JSON.parse(fromFile.stdout).model.profile,'zai');
  assert.equal(existsSync(audit),false,'route inspection must not append audit');
  assert.equal(jobCount(),before,'route inspection must not create Jobs');
  const output={
    status:'PASS',routeCases:8,defaultProfile:defaultRoute.model.profile??'default',
    hardProfile:hard.model.profile,preferredProfile:preferred.model.profile,
    fileInput:'PASS',routeReadOnly:'PASS',jobsBefore:before,jobsAfter:before,
  };
  if(execute){
    const marker='RELAY_ROUTE_CLI_LIVE_E2E_PASS';
    const inference=call(['infer','--capability','text','--eligible-profiles','zai',
      '--prompt','Respond exactly '+marker+' with no punctuation.','--format','text'],
      undefined,180_000);
    assert.equal(inference.status,0,
      'detached inference failed: '+inference.stderr.trim().slice(0,200));
    assert.equal(inference.stdout.trim(),marker);
    assert.ok(existsSync(audit),'inference must record audit in isolated store');
    const receipts=readFileSync(audit,'utf8').trim().split('\n').map(JSON.parse);
    const routeReceipt=receipts.find(r=>r.correlation?.inference_id
      && r.selected?.model?.profile==='zai');
    assert.ok(routeReceipt?.decision_id,'missing routed inference decision receipt');
    assert.ok(receipts.some(r=>r.decision_id===routeReceipt.decision_id
      && r.correlation?.inference_id===routeReceipt.correlation.inference_id
      && r!==routeReceipt),'missing correlated terminal outcome receipt');
    assert.equal(readFileSync(audit,'utf8').includes(marker),false,
      'audit must not contain model prompt/output');
    assert.equal(jobCount(),before,'detached inference must not create Jobs');
    output.inference='PASS';
    output.inferenceModel='zai/glm-5.3-flash';
    output.auditReceipts=receipts.length;
    output.decisionId=routeReceipt.decision_id;
    output.jobsAfter=before;
  }
  console.log(JSON.stringify(output));
}finally{
  rmSync(scratch,{recursive:true,force:true});
}
