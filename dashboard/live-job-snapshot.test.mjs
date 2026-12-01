import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';

const source=readFileSync(new URL('./dashboard.js',import.meta.url),'utf8');
const start=source.indexOf('function isFreshEnough(');
const end=source.indexOf('\nconst stream=',start);
const helpers=source.slice(start,end);

function harness(initial=[]){
  const context={jobs:initial.map(job=>({...job})),jobSelectionKey:job=>String(job.repository||'')+'|'+String(job.id||''),dedupeJobs:entries=>entries};
  vm.runInNewContext(helpers+';globalThis.api={jobs,isFreshEnough,normalizeJobSnapshot,mergeJobSnapshots,mergeJobList,applyStatePatch,upsertFreshJob,applyPublicationObservations};',context);
  return context.api;
}

test('incomplete, duplicate and stale SSE snapshots preserve the latest durable metadata and status',()=>{
  const api=harness([{id:'7',repository:'relay',state:'COMPLETED',runtimeStatus:'COMPLETED',updatedAt:'2026-11-25T10:00:00Z',tasks:[{id:'1',state:'SUCCEEDED',result:{summary:'kept'}}],publication:{version:'2.0.259',sha:'a'.repeat(40)}}]);
  api.upsertFreshJob({id:'7',repository:'relay',state:'COMPLETED',updatedAt:'2026-11-25T10:01:00Z',tasks:[],publication:null,publicationFailure:null,publicationObservedAt:null});
  assert.equal(api.jobs[0].runtimeStatus,'COMPLETED');
  assert.equal(api.jobs[0].publication.version,'2.0.259');
  assert.equal(api.jobs[0].tasks[0].result.summary,'kept');
  api.upsertFreshJob({id:'7',repository:'relay',state:'ACTIVE',runtimeStatus:'RUNNING',updatedAt:'2026-11-25T09:59:00Z'});
  assert.equal(api.jobs[0].state,'COMPLETED');
  api.upsertFreshJob({id:'7',repository:'relay',state:'ACTIVE',runtimeStatus:'RUNNING',updatedAt:'2026-11-25T10:01:00Z'});
  assert.equal(api.jobs[0].state,'COMPLETED');
  api.upsertFreshJob({id:'7',repository:'relay',state:'COMPLETED',updatedAt:'2026-11-25T10:01:00Z'});
  assert.equal(api.jobs[0].runtimeStatus,'COMPLETED');
  api.upsertFreshJob({id:'7',repository:'relay',state:'ACTIVE',runtimeStatus:'RUNNING',updatedAt:'2026-11-25T10:02:00Z'});
  assert.equal(api.jobs[0].state,'ACTIVE');
  assert.equal(api.jobs[0].runtimeStatus,'RUNNING');
  assert.equal(api.jobs[0].updatedAt,'2026-11-25T10:02:00Z');
});

test('publication and merge metadata clear only with a newer authoritative observation',()=>{
  const api=harness([{id:'17',repository:'relay',state:'COMPLETED',runtimeStatus:'COMPLETED',updatedAt:'2026-11-25T10:00:00Z',publication:{version:'2.0.259'},publicationFailure:{stage:'push'},publicationObservedAt:'2026-11-25T09:00:00Z'}]);
  api.upsertFreshJob({id:'17',repository:'relay',state:'COMPLETED',runtimeStatus:'COMPLETED',updatedAt:'2026-11-25T10:01:00Z',publication:null,publicationFailure:null,publicationObservedAt:'2026-11-25T08:00:00Z'});
  assert.equal(api.jobs[0].publication.version,'2.0.259');
  assert.equal(api.jobs[0].publicationFailure.stage,'push');
  api.upsertFreshJob({id:'17',repository:'relay',state:'COMPLETED',runtimeStatus:'COMPLETED',updatedAt:'2026-11-25T10:02:00Z',publication:{version:'2.0.260'},publicationFailure:null,publicationObservedAt:'2026-11-25T11:00:00Z'});
  assert.equal(api.jobs[0].publication.version,'2.0.260');
  assert.equal(api.jobs[0].publicationFailure,null);
});

test('older publication observation cannot replace metadata during a newer Job refresh',()=>{
  const api=harness([{id:'18',repository:'relay',state:'COMPLETED',runtimeStatus:'COMPLETED',updatedAt:'2026-11-25T10:00:00Z',publication:{version:'2.0.260',sha:'b'.repeat(40)},publicationFailure:null,publicationObservedAt:'2026-11-25T11:00:00Z'}]);
  api.upsertFreshJob({id:'18',repository:'relay',state:'COMPLETED',runtimeStatus:'COMPLETED',updatedAt:'2026-11-25T12:00:00Z',publication:{version:'2.0.259',sha:'a'.repeat(40)},publicationFailure:{stage:'old-push'},publicationObservedAt:'2026-11-25T10:30:00Z'});
  assert.equal(api.jobs[0].updatedAt,'2026-11-25T12:00:00Z');
  assert.equal(api.jobs[0].publication.version,'2.0.260');
  assert.equal(api.jobs[0].publicationFailure,null);
  assert.equal(api.jobs[0].publicationObservedAt,'2026-11-25T11:00:00Z');
  api.upsertFreshJob({id:'18',repository:'relay',state:'COMPLETED',updatedAt:'2026-11-25T13:00:00Z',publication:{version:'2.0.261',sha:'c'.repeat(40)},publicationFailure:null,publicationObservedAt:'2026-11-25T12:30:00Z'});
  assert.equal(api.jobs[0].publication.version,'2.0.261');
});

test('publication without an observation timestamp cannot overwrite verified metadata',()=>{
  const api=harness([{id:'19',repository:'relay',state:'COMPLETED',updatedAt:'2026-11-25T10:00:00Z',publication:{version:'2.0.260'},publicationFailure:null,publicationObservedAt:'2026-11-25T11:00:00Z'}]);
  api.upsertFreshJob({id:'19',repository:'relay',state:'COMPLETED',updatedAt:'2026-11-25T12:00:00Z',publication:{version:'2.0.259'},publicationFailure:{stage:'push'}});
  assert.equal(api.jobs[0].publication.version,'2.0.260');
  assert.equal(api.jobs[0].publicationFailure,null);
  assert.equal(api.jobs[0].publicationObservedAt,'2026-11-25T11:00:00Z');
});

test('terminal snapshots normalize stale runtime status; publication failure is separate',()=>{
  const api=harness();
  for(const runtimeStatus of [undefined,'IDLE','RUNNING','PLANNING','QUEUED','WAITING','REVIEWING','BLOCKED']){
    api.upsertFreshJob({id:String(api.jobs.length+1),repository:'relay',state:'COMPLETED',runtimeStatus,updatedAt:'2026-11-25T10:00:00Z'});
    assert.equal(api.jobs.at(-1).runtimeStatus,'COMPLETED');
  }
  api.upsertFreshJob({id:'failure',repository:'relay',state:'COMPLETED',runtimeStatus:'FAILED',updatedAt:'2026-11-25T10:00:00Z'});
  assert.equal(api.jobs.at(-1).runtimeStatus,'COMPLETED');
  api.upsertFreshJob({id:'merge',repository:'relay',state:'COMPLETED',runtimeStatus:'MERGE_PENDING',updatedAt:'2026-11-25T10:00:00Z'});
  assert.equal(api.jobs.at(-1).runtimeStatus,'COMPLETED');
  api.upsertFreshJob({id:'exceptional',repository:'relay',state:'COMPLETED',runtimeStatus:'IDLE',updatedAt:'2026-11-25T10:00:00Z'});
  api.upsertFreshJob({id:'exceptional',repository:'relay',state:'COMPLETED',runtimeStatus:'MERGE_PENDING',updatedAt:'2026-11-25T10:01:00Z'});
  assert.equal(api.jobs.at(-1).runtimeStatus,'COMPLETED');
  const merged=api.mergeJobSnapshots({id:'stale-planning',repository:'relay',state:'COMPLETED',runtimeStatus:'PLANNING',updatedAt:'2026-11-25T10:00:00Z'},{id:'stale-planning',repository:'relay',state:'COMPLETED',updatedAt:'2026-11-25T10:01:00Z'});
  assert.equal(merged.runtimeStatus,'COMPLETED');
});

test('refresh race rejects snapshots without timestamps and older timestamped responses',()=>{
  const api=harness([{id:'9',repository:'relay',state:'ACTIVE',runtimeStatus:'RUNNING',updatedAt:'2026-11-25T10:00:00Z'}]);
  api.upsertFreshJob({id:'9',repository:'relay',state:'COMPLETED',runtimeStatus:'COMPLETED',updatedAt:'2026-11-25T10:02:00Z'});
  api.upsertFreshJob({id:'9',repository:'relay',state:'ACTIVE',runtimeStatus:'IDLE'});
  api.upsertFreshJob({id:'9',repository:'relay',state:'ACTIVE',runtimeStatus:'RUNNING',updatedAt:'2026-11-25T10:01:00Z'});
  assert.equal(api.jobs[0].state,'COMPLETED');
  assert.equal(api.jobs[0].runtimeStatus,'COMPLETED');
  const refreshed=api.mergeJobList([{id:'9',repository:'relay',state:'ACTIVE',runtimeStatus:'RUNNING',updatedAt:'2026-11-25T10:01:00Z'}],api.jobs);
  assert.equal(refreshed[0].state,'COMPLETED');
});

test('SSE state patches retain repository and cannot mutate another Job',()=>{
  const api=harness([{id:'12',repository:'relay',state:'ACTIVE',runtimeStatus:'RUNNING',updatedAt:'2026-11-25T10:00:00Z'}]);
  assert.equal(api.applyStatePatch({jobId:'12',repository:'other',jobState:'COMPLETED',jobUpdatedAt:'2026-11-25T10:01:00Z'}),false);
  assert.equal(api.applyStatePatch({jobId:'12',repository:'relay',jobState:'COMPLETED',jobUpdatedAt:'2026-11-25T10:01:00Z'}),true);
  assert.equal(api.jobs[0].runtimeStatus,'COMPLETED');
  api.applyStatePatch({jobId:'12',repository:'relay',jobState:'ACTIVE',jobUpdatedAt:'2026-11-25T10:02:00Z'});
  assert.equal(api.jobs[0].state,'ACTIVE');
});

test('asynchronous publication refresh never rolls back lifecycle or task facts',()=>{
  const api=harness([{id:'42',repository:'relay',state:'COMPLETED',updatedAt:'2026-11-25T10:02:00Z',tasks:[{id:'1',state:'SUCCEEDED'}],publication:{version:'2.0.262'},publicationObservedAt:'2026-11-25T10:01:00Z'}]);
  assert.equal(api.applyPublicationObservations([{id:'42',repository:'relay',state:'ACTIVE',tasks:[{id:'1',state:'RUNNING'}],publication:{version:'2.0.263'},publicationFailure:null,publicationObservedAt:'2026-11-25T10:03:00Z'}]),true);
  assert.equal(api.jobs[0].publication.version,'2.0.263');
  assert.equal(api.jobs[0].state,'COMPLETED');
  assert.equal(api.jobs[0].tasks[0].state,'SUCCEEDED');
  assert.equal(api.applyPublicationObservations([{id:'42',repository:'relay',publication:null,publicationObservedAt:null},{id:'42',repository:'other',publication:{version:'9.0.0'},publicationObservedAt:'2026-11-25T10:04:00Z'},{id:'42',repository:'relay',publication:{version:'2.0.261'},publicationObservedAt:'2026-11-25T10:00:00Z'}]),false);
  assert.equal(api.jobs[0].publication.version,'2.0.263');
});

test('reopened Project Job recovers from a failed revision and rejects stale failure',()=>{
  const base={id:'781',repository:'vlog'};
  const snapshot=(state,runtimeStatus,at,tasks)=>({...base,state,runtimeStatus,updatedAt:'2026-12-01T22:'+at+'Z',tasks});
  const editor=(state,at,attempt)=>({id:'2535',state,attempt,updatedAt:'2026-12-01T22:'+at+'Z'});
  const api=harness([snapshot('COMPLETED','COMPLETED','28:10',[])]);
  api.upsertFreshJob(snapshot('ACTIVE','QUEUED','29:35',[]));
  assert.equal(api.jobs[0].state,'ACTIVE');
  const failure=snapshot('ACTIVE','FAILED','32:13',[editor('FAILED','32:13',1)]);
  api.upsertFreshJob(failure);
  assert.equal(api.jobs[0].runtimeStatus,'FAILED');
  api.upsertFreshJob(snapshot('ACTIVE','RUNNING','35:06',[editor('RUNNING','35:06',2)]));
  api.upsertFreshJob(snapshot('ACTIVE','RUNNING','39:09',[editor('SUCCEEDED','39:09',2)]));
  api.upsertFreshJob(snapshot('COMPLETED','COMPLETED','40:16',[editor('SUCCEEDED','39:09',2)]));
  api.upsertFreshJob(failure);
  api.applyStatePatch({jobId:'781',repository:'vlog',jobState:'ACTIVE',jobUpdatedAt:failure.updatedAt,taskId:'2535',taskState:'FAILED',taskUpdatedAt:failure.updatedAt});
  assert.equal(api.jobs[0].state,'COMPLETED');
  assert.equal(api.jobs[0].runtimeStatus,'COMPLETED');
  assert.equal(api.jobs[0].tasks[0].state,'SUCCEEDED');
  assert.equal(api.jobs[0].tasks[0].attempt,2);
  const refreshed=api.mergeJobList([snapshot('COMPLETED','FAILED','40:17',[editor('FAILED','32:13',1)])],api.jobs);
  assert.equal(refreshed[0].runtimeStatus,'COMPLETED');
  assert.equal(refreshed[0].tasks[0].state,'SUCCEEDED');
});

test('equal timestamp conflicting task patches and snapshots cannot overwrite successful state',()=>{
  const at='2026-12-01T22:39:09Z',base={id:'781',repository:'vlog',state:'ACTIVE',updatedAt:at};
  const task={id:'2535',state:'SUCCEEDED',attempt:2,updatedAt:at};
  const api=harness([{...base,tasks:[task]}]);
  api.applyStatePatch({jobId:'781',repository:'vlog',taskId:'2535',taskState:'FAILED',taskUpdatedAt:at});
  api.upsertFreshJob({...base,tasks:[{...task,state:'FAILED',attempt:1}]});
  assert.equal(api.jobs[0].tasks[0].state,'SUCCEEDED');
  assert.equal(api.jobs[0].tasks[0].attempt,2);
});

test('newer committed snapshot without task timestamp settles state and fences older patches',()=>{
  const base={id:'781',repository:'vlog',state:'ACTIVE',runtimeStatus:'FAILED',updatedAt:'2026-12-01T22:32:13Z'};
  const task={id:'2535',state:'FAILED',attempt:1,updatedAt:base.updatedAt};
  const api=harness([{...base,tasks:[task]}]);
  api.upsertFreshJob({...base,tasks:[{id:'2535',state:'SUCCEEDED'}]});
  assert.equal(api.jobs[0].tasks[0].state,'FAILED');
  const at='2026-12-01T22:40:16Z';
  api.upsertFreshJob({...base,state:'COMPLETED',runtimeStatus:'COMPLETED',updatedAt:at,tasks:[{id:'2535',state:'SUCCEEDED',attempt:2}]});
  assert.equal(api.jobs[0].tasks[0].state,'SUCCEEDED');
  assert.equal(api.jobs[0].tasks[0].updatedAt,at);
  api.applyStatePatch({jobId:'781',taskId:'2535',taskState:'FAILED',taskUpdatedAt:task.updatedAt});
  assert.equal(api.jobs[0].tasks[0].state,'SUCCEEDED');
});
