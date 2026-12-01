import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import vm from 'node:vm';

// Exercise the exact pure helpers shipped in the classic dashboard script.
const script=readFileSync(fileURLToPath(new URL('./dashboard.js',import.meta.url)),'utf8');
function helper(name){
  const start=script.indexOf(`function ${name}(`);
  assert.ok(start>=0,`${name} is present in shipped dashboard`);
  const body=script.slice(start).match(/^[\s\S]*?\n}/);
  assert.ok(body,`${name} has a complete body`);
  return vm.runInNewContext(`(${body[0]})`,{URL});
}
const isSelectedEvent=helper('isSelectedEvent');
const eventMessage=helper('eventMessage');

test('unscoped and cross-Job SSE events never enter selected feed',()=>{
  const job={id:'721'};
  assert.equal(isSelectedEvent({task_id:'2259'},job,null),false);
  assert.equal(isSelectedEvent({job_id:'720',task_id:'2259'},job,null),false);
  assert.equal(isSelectedEvent({job_id:'721',task_id:'2259'},null,null),false);
  assert.equal(isSelectedEvent({job_id:'721',task_id:'2259'},job,null),true);
  assert.equal(isSelectedEvent({job_id:'721',task_id:'2259'},job,'2259'),true);
  assert.equal(isSelectedEvent({job_id:'721',task_id:'2258'},job,'2259'),false);
});

test('event summary prefers real message, reason, evidence, then phase',()=>{
  const event={type:'task.failed',message:'task.failed',data:{phase:'editor.review.hook',reason:'Mandatory Hook music audition remains UNVERIFIED',evidence:'Opening verified'}};
  assert.equal(eventMessage(event),event.data.reason);
  assert.equal(eventMessage({...event,message:'Worker reported a failure'}),'Worker reported a failure');
  assert.equal(eventMessage({...event,data:{...event.data,message:'Worker message'}}),'Worker message');
  assert.equal(eventMessage({...event,data:{...event.data,reason:'  '}}),'Opening verified');
  assert.equal(eventMessage({...event,data:{phase:event.data.phase}}),event.data.phase);
  assert.equal(eventMessage({...event,data:{}}),'task.failed');
  assert.equal(eventMessage({}),'Event received');
});

test('structured evidence is readable and summaries are bounded',()=>{
  const event={type:'task.progress',message:'task.progress',data:{phase:'editor-rough-render'}};
  assert.equal(eventMessage({...event,data:{...event.data,evidence:{framesRendered:704,framesTotal:2464}}}),'704 / 2464 frames');
  assert.equal(eventMessage({...event,data:{...event.data,evidence:{render:'Rendered draft'}}}),'Rendered draft');
  assert.equal(eventMessage({...event,data:{...event.data,evidence:{verified:true}}}),'{"verified":true}');
  assert.equal(eventMessage({...event,data:{...event.data,evidence:{}}}),'editor-rough-render');
  assert.equal(eventMessage({...event,message:'x'.repeat(700)}).length,650);
});

test('final output links allow only absolute HTTP(S) without credentials',()=>{
  const safe=helper('safeFinalUrl');
  assert.equal(safe('https://example.test/video.mp4?revision=1'),'https://example.test/video.mp4?revision=1');
  assert.equal(safe('http://localhost:8787/view'),'http://localhost:8787/view');
  for(const invalid of [null,{},'', 'javascript:alert(1)','data:text/html,foo','file:///tmp/video.mp4','//example.test/video','https://user:secret@example.test/','https:example.test',' https://example.test/'])assert.equal(safe(invalid),null,String(invalid));
});
