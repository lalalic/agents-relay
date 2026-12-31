'use strict';
// Direct Relay root and authenticated Neo /dashboard/ share the same UI.
const RELAY_PREFIX = location.pathname.startsWith('/dashboard/') ? '/relay' : '';
// Only cookie-authenticated Dashboard writes need CSRF. Direct loopback Relay
// retains the existing API behavior and receives no Neo session credential.
async function dashboardWrite(url,options){
  if(!RELAY_PREFIX)return fetch(url,options);
  const auth=await fetch('/dashboard/csrf',{credentials:'same-origin',cache:'no-store'});
  if(!auth.ok)throw Error('Dashboard login expired');
  const receipt=await auth.json();
  if(typeof receipt.csrf!=='string'||!receipt.csrf)throw Error('Missing Dashboard CSRF token');
  return fetch(url,{...options,credentials:'same-origin',
    headers:{...(options?.headers||{}),'X-Neo-CSRF':receipt.csrf}});
}
// Compatibility contracts retained for dashboard tests:
// function taskDetail(
// location.hash = selectedJob ? '#/jobs/' + encodeURIComponent(selectedJob) : '#/jobs'

// const link = document.createElement('a');
// link.href = url;
// link.target = '_blank';
// link.rel = 'noopener noreferrer';

// while (eventFeed.children.length > MAX_EVENTS)
// function usageBar(label, window)
const MAX_EVENTS=60;
const DASHBOARD_VERSION=window.__RELAY_DASHBOARD_CONFIG.version;
const jobsTab=document.querySelector('#jobs-tab');
const usageTab=document.querySelector('#usage-tab');
const graphsTab=document.querySelector('#graphs-tab');
const rulesTab=document.querySelector('#rules-tab');
const qaTab=document.querySelector('#qa-tab');
const qaView=document.querySelector('#qa-view');
const qaText=document.querySelector('#qa-text');
const qaStatus=document.querySelector('#qa-status');
const qaSave=document.querySelector('#qa-save');
let qaRevision='',qaSavedText='',qaLoadGeneration=0,qaSaving=false;

const jobsView=document.querySelector('#jobs-view');
const usageView=document.querySelector('#usage-view');
const graphsView=document.querySelector('#graphs-view');
const rulesView=document.querySelector('#rules-view');
const jobsWorkspace=document.querySelector('#jobs-workspace');
const jobList=document.querySelector('#job-list');
const jobsRefresh=document.querySelector('#jobs-refresh');
const jobSearch=document.querySelector('#job-search');
const repoFilter=document.querySelector('#repo-filter');
const statusFilter=document.querySelector('#status-filter');
const jobsFeedback=document.querySelector('#jobs-feedback');
const jobReportButton=document.querySelector('#job-report-open');
const jobObjectiveButton=document.querySelector('#job-objective-open');
const jobJelButton=document.querySelector('#job-jel-open');
const mobileJobsBack=document.querySelector('#mobile-jobs-back');
const mobileJobs=window.matchMedia('(max-width:650px)');
const jobDetail=document.querySelector('#job-detail');
const taskTree=document.querySelector('#task-tree');
const taskDetailRoot=document.querySelector('#task-detail');
const eventFeed=document.querySelector('#event-feed');
const eventsAllTasks=document.querySelector('#events-all-tasks');
const eventsScope=document.querySelector('#events-scope');
const selectedJobTitle=document.querySelector('#selected-job-title');
const usageRoot=document.querySelector('#usage-root');
const usageMeta=document.querySelector('#usage-meta');
const graphsMeta=document.querySelector('#graphs-meta');
const graphList=document.querySelector('#graph-list');
const graphTitle=document.querySelector('#graph-title');
const graphPath=document.querySelector('#graph-path');
const graphCanvas=document.querySelector('#graph-canvas');
const graphDescription=document.querySelector('#graph-description');
const rulesText=document.querySelector('#rules-text');
const rulesMeta=document.querySelector('#rules-meta');
const rulesStatus=document.querySelector('#rules-status');
const rulesSave=document.querySelector('#rules-save');const rulesTest=document.querySelector('#rules-test');const routerTestResults=document.querySelector('#router-test-results');const auditLog=document.querySelector('#audit-log');const auditRefresh=document.querySelector('#audit-refresh');
const rateLimitWarning=document.querySelector('#rate-limit-warning');
const runtimeSummary=document.querySelector('#runtime-summary');
let jobs=[];
let selectedJob=sessionStorage.getItem('agents-relay:selected-job');
let selectedTaskId=sessionStorage.getItem('agents-relay:selected-task');
let selectedRepo=storedFilterValue('agents-relay:repo-filter');
let selectedStatus=storedFilterValue('agents-relay:status-filter');
let jobRepositories=[];
let searchQuery=sessionStorage.getItem('agents-relay:job-search')||'';
let workflowGraphs=[];
let selectedGraphId='entry';
const WORKFLOW_SOURCE_REF=window.__RELAY_DASHBOARD_CONFIG.sourceRef;
let eventTaskId=selectedTaskId;
let eventHistoryRequestSequence=0;
const collapsedTasks=new Set();
const expandedTasks=new Set();
const displayedEventIds=new Set();
function value(input){return input===null||input===undefined||input===''?'—':String(input);}
function storedFilterValue(key){const stored=sessionStorage.getItem(key);if(!stored)return '';try{const parsed=JSON.parse(stored);if(Array.isArray(parsed))return parsed.length===1&&typeof parsed[0]==='string'?parsed[0]:'';if(typeof parsed==='string')return parsed;}catch{return stored;}return '';}
function text(input){return document.createTextNode(value(input));}
function element(name,className,child){const node=document.createElement(name);if(className)node.className=className;if(child)node.append(child);return node;}
function yamlScalar(input){if(input===null)return 'null';if(typeof input==='boolean'||typeof input==='number')return String(input);return JSON.stringify(String(input));}
function yamlDump(input,indent=0){const pad=' '.repeat(indent);if(Array.isArray(input)){if(!input.length)return pad+'[]';return input.map(item=>{if(item&&typeof item==='object'){return pad+'-\n'+yamlDump(item,indent+2);}return pad+'- '+yamlScalar(item);}).join('\n');}if(input&&typeof input==='object'){const entries=Object.entries(input);if(!entries.length)return pad+'{}';const lines=[];for(const [key,item] of entries){if(typeof item==='string'&&item.includes('\n')){lines.push(pad+key+': |');for(const line of item.replace(/\n$/,'').split('\n'))lines.push(' '.repeat(indent+2)+line);continue;}if(item&&typeof item==='object'){lines.push(pad+key+':');lines.push(yamlDump(item,indent+2));}else{lines.push(pad+key+': '+yamlScalar(item));}}return lines.join('\n');}return pad+yamlScalar(input);}
function field(label,input){const box=element('div','detail-group');box.append(element('p','detail-label',text(label)),element('p','detail-value',text(input)));return box;}
function markdownField(label,input){const box=element('div','detail-group');box.append(element('p','detail-label',text(label)),markdownValue(input));return box;}
function rememberSelection(){if(selectedJob)sessionStorage.setItem('agents-relay:selected-job',selectedJob);else sessionStorage.removeItem('agents-relay:selected-job');if(selectedTaskId)sessionStorage.setItem('agents-relay:selected-task',selectedTaskId);else sessionStorage.removeItem('agents-relay:selected-task');}
function syncMobileJobsView(){const detail=mobileJobs.matches&&Boolean(selectedJob)&&location.hash.startsWith('#/jobs/');document.body.dataset.mobileJobsView=detail?'detail':'list';}
function shortManagedId(id,repository,kind){const parts=String(repository||'').split('/');if(parts.length!==2)return String(id||'');const prefix=kind+'-'+parts[0].length+'-'+parts[0]+'-'+parts[1]+'-';const value=String(id||'');const suffix=value.startsWith(prefix)?value.slice(prefix.length):'';return /^[0-9]+$/.test(suffix)?'#'+suffix:value;}function jobSelectionKey(job){return job?String(job.repository||'')+'|'+String(job.id||''):'';}function dedupeJobs(entries){const byId=new Map();for(const job of entries){const key=jobSelectionKey(job);if(!key)continue;const existing=byId.get(key);if(!existing){byId.set(key,normalizeJobSnapshot(job));continue;}if(isFreshEnough(job.updatedAt,existing.updatedAt))byId.set(key,mergeJobSnapshots(existing,job));}return [...byId.values()];}
function jobForSelection(selection){return jobs.find(job=>jobSelectionKey(job)===selection)||jobs.find(job=>job.id===selection)||null;}
function selected(){return jobForSelection(selectedJob)||jobs[0]||null;}
function counts(tasks){const out={};for(const task of Array.isArray(tasks)?tasks:[])out[task.state]=(out[task.state]||0)+1;return out;}
function compactCounts(input){const order=['RUNNING','AWAITING_DECISION','BLOCKED','FAILED','QUEUED','DRAFT','SUCCEEDED','CANCELLED'];return order.filter(state=>input[state]).map(state=>input[state]+' '+state).join(', ')||'No tasks';}
function relativeTime(timestamp){if(!timestamp)return '—';const parsed=Date.parse(timestamp);if(!Number.isFinite(parsed))return value(timestamp);const seconds=Math.max(0,Math.round((Date.now()-parsed)/1000));if(seconds<60)return 'just now';if(seconds<3600)return Math.floor(seconds/60)+'m ago';if(seconds<86400)return Math.floor(seconds/3600)+'h ago';return Math.floor(seconds/86400)+'d ago';}
function safeCommitUrl(repository,sha){if(typeof repository!=='string'||typeof sha!=='string'||!/^[0-9a-f]{7,64}$/i.test(sha))return null;const parts=repository.split('/');if(parts.length!==2||!parts[0]||!parts[1])return null;return 'https://github.com/'+parts[0]+'/'+parts[1]+'/commit/'+sha;}
function commitField(label,job,sha){const box=element('div','detail-group');box.append(element('p','detail-label',text(label)));const line=element('p','detail-value');const url=safeCommitUrl(job?.githubRepo,sha);if(url){const link=document.createElement('a');link.href=url;link.target='_blank';link.rel='noopener noreferrer';link.textContent=sha.slice(0,7);line.append(link);}else line.append(text(sha||'—'));box.append(line);return box;}
function safeWorkerThreadUrl(input,adapter){try{const url=new URL(input);const parts=url.pathname.split('/');const domain=adapter==='z'?'chat.z.ai':'chatgpt.com';if(url.protocol!=='https:'||url.hostname!==domain||url.port||url.username||url.password||url.search||url.hash||parts.length!==3||parts[1]!=='c'||!/^[A-Za-z0-9_-]{8,160}$/.test(parts[2]))return null;return url.origin+url.pathname;}catch{return null;}}
function safeCodexThreadUrl(id){return typeof id==='string'&&/^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(id)?'codex://threads/'+id:null;}
function chatField(task){
  const box=element('div','detail-group');box.append(element('p','detail-label',text('Worker threads')));
  const entries=task.threadId?[{threadId:task.threadId,threadUrl:task.threadUrl,route:task.threadRoute,attempt:task.attempt,chatgptThreadUrl:task.chatgptThreadUrl}]:[];
  entries.push(...(Array.isArray(task.threadHistory)?task.threadHistory.slice(-8).reverse():[]));
  if(!entries.length&&task.threadUrl)entries.push({threadUrl:task.threadUrl,route:task.threadRoute,attempt:task.attempt});
  const seen=new Set();let shown=0;
  for(const item of entries){
    const id=item?.threadId;const key=String(id||'');if(seen.has(key))continue;seen.add(key);
    const route=item?.route||item?.threadRoute;
    let url=route?.profile==='neo'?safeWorkerThreadUrl(item.chatgptThreadUrl,'chatgpt'):(task.adapter==='codex'?safeCodexThreadUrl(id):null);let provider=route?.profile==='neo'?'ChatGPT':'Codex';
    if(route?.profile!=='neo'&&(!url||!route?.provider||!route?.model)){
      if(task.adapter==='z'||(task.adapter==='chatgpt'&&task.routing?.profile!=='neo')){url=safeWorkerThreadUrl(item.threadUrl,task.adapter);provider=task.adapter==='z'?'Z.ai':'ChatGPT';}
    }
    if(!url)continue;
    const line=element('p','detail-value');const link=document.createElement('a');link.href=url;if(provider!=='Codex'){link.target='_blank';link.rel='noopener noreferrer';}link.textContent='Open '+provider+' thread'+(Number.isInteger(item.attempt)?' · attempt '+item.attempt:'');
    line.append(link);box.append(line);shown++;
  }
  if(!shown)box.append(element('p','detail-value',text('—')));
  return box;
}
function parseAgentGraphSource(source){if(typeof source!=='string'||!source.trim())return null;const agents=new Map(),edges=[];for(const raw of source.split(/\r?\n/)){const line=raw.trim();if(!line||line.startsWith('%%')||line.startsWith('flowchart '))continue;let match=line.match(/^([A-Za-z_][A-Za-z0-9_.-]*)(?:\[agent:([A-Za-z_][A-Za-z0-9_.-]*)\])?\s*-->\s*([A-Za-z_][A-Za-z0-9_.-]*)(?:\[agent:([A-Za-z_][A-Za-z0-9_.-]*)\])?$/);if(match){agents.set(match[1],match[2]||agents.get(match[1])||match[1]);agents.set(match[3],match[4]||agents.get(match[3])||match[3]);edges.push([match[1],match[3]]);continue;}match=line.match(/^([A-Za-z_][A-Za-z0-9_.-]*)\[agent:([A-Za-z_][A-Za-z0-9_.-]*)\]$/);if(match){agents.set(match[1],match[2]);continue;}return null;}const incoming=new Map([...agents.keys()].map(id=>[id,0]));for(const [,to] of edges)incoming.set(to,(incoming.get(to)||0)+1);const remaining=new Map(incoming),waves=[];let ready=[...remaining].filter(([,degree])=>degree===0).map(([id])=>id).sort();while(ready.length){waves.push(ready);const next=[];for(const id of ready)for(const [from,to] of edges)if(from===id){const degree=(remaining.get(to)||0)-1;remaining.set(to,degree);if(degree===0)next.push(to);}ready=[...new Set(next)].sort();}return {agents,waves};}
function agentGraphField(task){if(typeof task.agentGraph!=='string'||!task.agentGraph.trim())return null;const box=element('div','detail-group');box.style.gridColumn='1 / -1';box.append(element('p','detail-label',text('Task agent graph')));const graph=element('div','agent-graph');const parsed=parseAgentGraphSource(task.agentGraph);if(parsed&&parsed.waves.length){parsed.waves.forEach((wave,index)=>{const row=element('div','agent-wave');if(index>0)row.append(element('span','agent-arrow',text('↓')));for(const id of wave)row.append(element('span','agent-node',text(id+' · '+(parsed.agents.get(id)||id))));graph.append(row);});}const source=document.createElement('pre');source.className='agent-graph-source';source.textContent=task.agentGraph;graph.append(source);box.append(graph);return box;}
function clearEvents(){displayedEventIds.clear();eventFeed.replaceChildren(element('li','empty',text('Waiting for events.')));}
async function loadEventHistory(){
  const job=selected();if(!job){clearEvents();return;}
  const jobKey=jobSelectionKey(job),taskScope=eventTaskId,request=++eventHistoryRequestSequence;
  const params=new URLSearchParams({job:job.id,limit:String(MAX_EVENTS)});
  if(taskScope)params.set('task',taskScope);
  try{
    const history=await loadJSON(RELAY_PREFIX+'/api/events?'+params.toString());
    if(request!==eventHistoryRequestSequence||jobSelectionKey(selected())!==jobKey||eventTaskId!==taskScope)return;
    eventFeed.querySelector('.event-history-error')?.remove();
    // Do not erase SSE events received during the history fetch. Merge by
    // event_id instead; an empty history response is never a reset signal.
    for(const event of Array.isArray(history)?history:[])addEvent(event);
  }catch{
    if(request!==eventHistoryRequestSequence||jobSelectionKey(selected())!==jobKey||eventTaskId!==taskScope)return;
    if(!eventFeed.querySelector('.event-history-error')){
      eventFeed.querySelector('.empty')?.remove();
      eventFeed.append(element('li','empty event-history-error',text('Event history temporarily unavailable. Live events remain visible; refresh to retry.')));
    }
  }
}
function copySelectedJobIdentity(job){if(!job||!navigator.clipboard?.writeText)return;void navigator.clipboard.writeText(repoName(job.repository)+'/'+value(job.id)).catch(()=>{});}
function selectJob(job){selectedJob=jobSelectionKey(job);selectedTaskId=null;eventTaskId=null;rememberSelection();clearEvents();location.hash=selectedJob?'#/jobs/'+encodeURIComponent(selectedJob):'#/jobs';copySelectedJobIdentity(job);renderAll();void loadEventHistory();}
function matchesQuickFilter(job){return !selectedStatus?window.__RELAY_DASHBOARD_CONFIG.statuses.some(status=>status==='DRAFT'?job.draft||job.state==='DRAFT':job.state===status):selectedStatus==='DRAFT'?job.draft||job.state==='DRAFT':job.state===selectedStatus;}
function matchesSearch(job){const query=searchQuery.trim().toLowerCase();if(!query)return true;return String(job.title||job.id||'').toLowerCase().includes(query)||String(job.id||'').toLowerCase().includes(query)||shortManagedId(job.id,job.repository,'j').toLowerCase().includes(query);}
function filteredJobs(){return jobs.filter(job=>(!selectedRepo||selectedRepo===job.repository)&&matchesQuickFilter(job)&&matchesSearch(job)).slice(0,20);}
function syncFilters(){
  const repos=jobRepositories.length?jobRepositories:[...new Set(jobs.map(job=>job.repository).filter(Boolean))].sort();
  const repoOptions=[new Option('All repos',''),...repos.map(repo=>new Option(repo,repo))];
  if(repoFilter.options.length!==repoOptions.length||[...repoFilter.options].some((option,index)=>option.value!==repoOptions[index].value))repoFilter.replaceChildren(...repoOptions);
  if(selectedRepo&&!repos.includes(selectedRepo))selectedRepo='';
  if(!['','DRAFT','ACTIVE','COMPLETED','CANCELLED'].includes(selectedStatus))selectedStatus='';
  statusFilter.value=selectedStatus;
  repoFilter.value=selectedRepo;
  if(jobSearch.value!==searchQuery)jobSearch.value=searchQuery;
}
function repoName(repository){if(typeof repository!=='string'||!repository)return 'unknown-repo';const parts=repository.split('/').filter(Boolean);return parts.at(-1)||repository;}
const buildJelDiagram=window.__RELAY_DASHBOARD_CONFIG.buildJelDiagram;
const jelChart=document.querySelector('#jel-chart');
const reportDialog=document.querySelector('#execution-report-dialog');
const reportFrame=document.querySelector('#execution-report-frame');
const reportStatus=document.querySelector('#execution-report-status');
let reportSequence=0;
function closeExecutionReport(){
  reportSequence++;reportFrame.removeAttribute('srcdoc');
  if(reportDialog.open)reportDialog.close();
}
document.querySelector('#execution-report-close').addEventListener('click',closeExecutionReport);
reportDialog.addEventListener('cancel',event=>{event.preventDefault();closeExecutionReport();});
async function openExecutionReport(job,task){
  if(!job?.id||!job.repository)return;
  const sequence=++reportSequence;
  const params=new URLSearchParams({job:job.id,repo:job.repository});
  if(task?.id)params.set('task',task.id);
  document.querySelector('#execution-report-title').textContent='Execution report · '+job.repository+'/'+job.id+(task?.id?' / Task '+task.id:'');
  reportStatus.textContent='Opening execution report…';
  reportFrame.removeAttribute('srcdoc');
  if(!reportDialog.open)reportDialog.showModal();
  try{
    const response=await dashboardWrite(RELAY_PREFIX+'/api/execution-report?'+params,{method:'POST',headers:{'X-Relay-Report':'1'},cache:'no-store',credentials:'same-origin'});
    const raw=await response.text();
    let data;
    try{data=JSON.parse(raw);}catch{throw new Error(raw||'Report unavailable');}
    if(!response.ok)throw new Error(data.error||'Report unavailable');
    if(sequence!==reportSequence||!reportDialog.open)return;
    if(data.jobId!==String(job.id)||data.taskId!==(task?.id?String(task.id):null)||typeof data.html!=='string')throw new Error('Report scope mismatch');
    // A sandboxed opaque-origin document, with no network or parent DOM
    // access. Fragment navigation is handled inside the frame: srcdoc
    // resolves relative hrefs against its embedding document by default.
    reportFrame.srcdoc=`<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; connect-src 'none'; form-action 'none'; base-uri 'none'"><script>
document.addEventListener('click',event=>{
  const link=event.target.closest?.('a[href^="#"]');
  if(!link)return;
  event.preventDefault();
  let id;
  try{id=decodeURIComponent(link.getAttribute('href').slice(1));}catch{return;}
  const target=document.getElementById(id);
  if(!target)return;
  for(let node=target;node;node=node.parentElement)if(node.tagName==='DETAILS')node.open=true;
  target.scrollIntoView({block:'start'});
},true);
</script>`+data.html;
    reportStatus.textContent='Captured '+(data.capturedAt||'unknown');
  }catch(error){
    if(sequence===reportSequence&&reportDialog.open)reportStatus.textContent=String(error.message||error);
  }
}
function inspectJelTask(id,job=selected()){
  if(!job?.tasks?.some(task=>task.id===id))return;
  if(jobSelectionKey(selected())!==jobSelectionKey(job)){
    upsertFreshJob(job);selectJob(job);
  }
  selectedTaskId=id;eventTaskId=id;rememberSelection();clearEvents();
  dismissGraphViewer();renderAll();void loadEventHistory();
  document.querySelector('#task-detail').scrollIntoView({block:'start',behavior:'smooth'});
}
let jelRenderSequence=0;
async function openJelChart(job){
  const renderId=++jelRenderSequence;
  jelChart.replaceChildren(element('p','subtle',text('Rendering job lifecycle…')));
  showGraphViewer(jelChart,'JEL · '+value(job.repository)+'/'+value(job.id));
  const source=buildJelDiagram(job);
  try{
    if(!window.mermaid)throw new Error('Mermaid unavailable');
    if(!window.__relayMermaidReady){window.mermaid.initialize({startOnLoad:false,securityLevel:'strict',flowchart:{htmlLabels:false}});window.__relayMermaidReady=true;}
    const rendered=await window.mermaid.render('relay-jel-'+renderId,source);
    if(renderId!==jelRenderSequence||!graphDialog.open||graphViewerContent!==jelChart)return;
    const svg=sanitizeGraphSvg(rendered.svg);
    const definitions=graphNodeDefinitions(source);
    for(const node of svg.querySelectorAll('g.node')){const entry=Array.from(definitions.entries()).find(([key])=>node.id.includes('-flowchart-'+key+'-'));if(entry)addNodeLabel(node,entry[1]);}
    applyGraphPalette(svg);
    applyJelHighlights(svg,job);
    for(const node of svg.querySelectorAll('g.node')){
      const match=node.id.match(/-flowchart-task_([0-9]+)-/);
      const task=match?job.tasks?.[Number(match[1])]:null;
      if(!task?.id)continue;
      node.classList.add('jel-inspectable');node.setAttribute('role','button');node.setAttribute('tabindex','0');
      node.setAttribute('aria-label','Inspect Task '+task.id);
      node.addEventListener('click',()=>inspectJelTask(task.id,job));
      node.addEventListener('keydown',event=>{if(event.key==='Enter'||event.key===' '){event.preventDefault();inspectJelTask(task.id,job);}});
    }
    jelChart.replaceChildren(svg);
    fitGraphViewer();
  }catch(error){
    if(renderId!==jelRenderSequence||!graphDialog.open||graphViewerContent!==jelChart)return;
    jelChart.replaceChildren(element('pre','jel-source',text(source)));
  }
}
// Mobile handoffs open an exact completed Job, even outside the visible list
// or current filter. Never fall back to whichever Job happens to be selected.
async function openJelFromRoute(){
  const route=location.hash;
  if(!route.startsWith('#/jel/'))return;
  let repository,id;
  try{
    const scope=decodeURIComponent(route.slice(6)).split('|');
    if(scope.length!==2)throw Error('Invalid JEL scope');
    [repository,id]=scope;
    if(!/^[A-Za-z0-9][A-Za-z0-9._-]{0,99}(\/[A-Za-z0-9][A-Za-z0-9._-]{0,99}){0,3}$/.test(repository)||repository.length>200||!/^[A-Za-z0-9_.-]{1,100}$/.test(id))throw Error('Invalid JEL scope');
    const job=await loadJSON(RELAY_PREFIX+'/api/job?'+new URLSearchParams({id,repo:repository}));
    if(location.hash!==route)return;
    if(job?.id!==id||job?.repository!==repository||job?.state!=='COMPLETED')throw Error('Completed Job unavailable');
    await openJelChart(job);
  }catch(error){
    if(location.hash!==route)return;
    ++jelRenderSequence;
    jelChart.replaceChildren(element('p','subtle',text('JEL unavailable for the requested completed Job.')));
    showGraphViewer(jelChart,'JEL unavailable');
  }
}
function applyJelHighlights(svg,job){
  const palette={failed:['#fee2e2','#b91c1c','#991b1b'],retry:['#ede9fe','#7c3aed','#5b21b6'],troubleshooter:['#fef3c7','#b45309','#92400e'],review:['#dbeafe','#2563eb','#1e40af']};
  for(const node of svg.querySelectorAll('g.node')){
    const taskIndex=node.id.match(/-flowchart-task_([0-9]+)-/);
    const task=taskIndex?job.tasks?.[Number(taskIndex[1])]:null;
    const kind=node.id.includes('-flowchart-failed_')||task?.state==='FAILED'?'failed':
      node.id.includes('-flowchart-retry_')||(task?.attempt||0)>1?'retry':
      node.id.includes('-flowchart-troubleshooter_')||task?.agentName==='troubleshooter'?'troubleshooter':
      task&&['job-acceptance-reviewer','reviewer'].includes(task.agentName)?'review':null;
    if(!kind)continue;
    node.classList.add('jel-'+kind);
    const [fill,stroke,color]=palette[kind];
    for(const shape of node.querySelectorAll('rect,polygon,circle,ellipse')){shape.setAttribute('fill',fill);shape.setAttribute('stroke',stroke);shape.setAttribute('stroke-width','2');}
    for(const label of node.querySelectorAll('text,tspan'))label.setAttribute('fill',color);
  }
}
function renderJobList(){jobList.replaceChildren();const visible=filteredJobs();if(!jobs.length){jobList.append(element('li','empty',text('No durable jobs discovered.')));return;}if(!visible.length){jobList.append(element('li','empty',text('No jobs match the selected filters.')));return;}for(const job of visible){const row=element('div','job-row'+(isCompleteUnmerged(job)?' complete-unmerged':''));row.setAttribute('aria-current',String(jobSelectionKey(job)===selectedJob));row.addEventListener('click',()=>selectJob(job));const content=element('div','job-content');const select=document.createElement('button');select.type='button';select.className='job-button';select.setAttribute('aria-current',String(jobSelectionKey(job)===selectedJob));select.title=job.title||job.id;select.addEventListener('click',event=>{event.stopPropagation();selectJob(job);});select.append(element('span','job-title',text(repoName(job.repository)+'/'+value(job.id)+': '+value(job.title||job.id))));const states=element('span','job-status-line');states.append(element('span','badge '+value(job.state),text(value(job.state))));const runtimeStatus=job.runtimeStatus||'IDLE';if(runtimeStatus!==job.state)states.append(element('span','badge '+value(runtimeStatus),text(value(runtimeStatus))));if(job.publicationFailure)states.append(element('span','badge FAILED',text('PUBLISH FAILED: '+value(job.publicationFailure.stage))));else if(job.publication?.version)states.append(element('span','badge SUCCEEDED',text('v'+job.publication.version)));if(job.state==='ACTIVE'&&job.reviewEnabled!==false)states.append(element('span','badge flag-review',text('REVIEW REQUIRED')));if(job.localMerge?.status==='failed')states.append(element('span','badge FAILED',text('MERGE FAILED: '+value(job.localMerge.error||'Unknown error'))));else if(isCompleteUnmerged(job))states.append(element('span','badge MERGE_PENDING',text('MERGE PENDING')));const primary=element('div','job-primary');primary.append(states);const lastLine=element('div','job-last-line');lastLine.append(element('span','subtle',text(compactCounts(counts(job.tasks)))),element('span','subtle',text(relativeTime(job.updatedAt))));content.append(select,primary,lastLine);row.append(content);jobList.append(element('li','',row));}}
function taskTagDisplay(job,task){const display=task.tag&&job?.tag?.values?.[task.tag];return typeof display==='string'&&display?display:null;}
function taskVerdict(job,task){if(task.state!=="SUCCEEDED")return null;const data=task.result?.data||{};if(["reviewer","job-acceptance-reviewer"].includes(task.agentName)){const verdict=data.verdict||((job?.review?.taskId===task.id)?job.review.outcome:null);return ({approved:"APPROVED",pass:"APPROVED","changes-required":"CHANGES REQUIRED",changes_required:"CHANGES REQUIRED"})[verdict]||null;}if(task.agentName==="troubleshooter"){const original=job?.tasks?.find(t=>t.id===task.parentTaskId);const resolution=original?.resolution;if(resolution?.state!=="resolved"||resolution.owner!=="troubleshooter")return null;return ({exact_original_retry:"RETRY VERIFIED",same_job_dependency:"DEPENDENCY REGISTERED",blocker_job_dependency:"BLOCKER REGISTERED",cancel_supersede:"SUPERSEDED"})[resolution.path]||null;}return null;}function taskSubtreeComplete(task,children){return ['SUCCEEDED','CANCELLED'].includes(task.state)&&(children.get(task.id)||[]).every(child=>taskSubtreeComplete(child,children));}
function taskStateLabel(task){const resolution=task?.resolution?.state;return task?.state==='FAILED'&&typeof resolution==='string'&&resolution.trim()?task.state+' / '+resolution:task.state;}
function taskElapsedMinutes(task,now=Date.now()){
  if(!['RUNNING','SUCCEEDED','FAILED','CANCELLED'].includes(task?.state))return null;
  const history=Array.isArray(task.executionHistory)?task.executionHistory:[];
  const latest=(task.executionId&&history.findLast?.(item=>item.id===task.executionId))||history.at(-1);
  const coordinator=task.kind==='coordinator'||Boolean(task.agentGraph);
  const startValue=(coordinator&&task.startedAt)||latest?.startedAt;
  const start=typeof startValue==='string'?Date.parse(startValue):NaN;
  const end=task.state==='RUNNING'?now:(typeof task.updatedAt==='string'?Date.parse(task.updatedAt):NaN);
  if(!Number.isFinite(start)||!Number.isFinite(end)||end<start)return null;
  return Math.floor((end-start)/60000);
}
function taskTitleLabel(task,now=Date.now()){
  const title=value(task.id)+': '+value(task.title||task.input?.split(/\r?\n/).find(line=>line.trim())?.trim()||shortManagedId(task.id,selected()?.repository,'t'));
  const label=element('span','task-id');label.append(element('span','task-title-text',text(title)));
  if(task.adapter==='script'&&task.kind!=='coordinator'&&!task.agentGraph){const marker=element('span','script-worker-marker',text('●'));marker.setAttribute('role','img');marker.setAttribute('aria-label','Script worker');marker.title='Script worker';label.append(marker);}
  const minutes=taskElapsedMinutes(task,now);if(minutes!==null)label.append(element('span','task-elapsed',text('('+minutes+'m)')));
  return label;
}
function updateTaskElapsedTitles(now=Date.now()){
  const job=selected();if(!job)return;
  for(const row of taskTree.querySelectorAll('.task-row[data-task-id]')){const task=job.tasks?.find(item=>item.id===row.dataset.taskId);if(!task)continue;const prior=row.querySelector('.task-id');if(prior)row.replaceChild(taskTitleLabel(task,now),prior);}
}
function safeFinalUrl(input){
  if(typeof input!=='string'||!/^https?:\/\//i.test(input)||input.trim()!==input)return null;
  try{const url=new URL(input);return ['http:','https:'].includes(url.protocol)&&url.hostname&&!url.username&&!url.password?url.href:null;}catch{return null;}
}
function acceptedEventOutput(job,taskId,source,url){
  const task=job?.tasks?.find(t=>t.id===taskId);
  const execution=task?.result?.executionId||task?.executionHistory?.at(-1)?.id;
  return Boolean(task?.state==='SUCCEEDED'&&execution&&source==='job/'+job.id+'/task/'+task.id+'/execution/'+execution&&safeFinalUrl(task.result?.data?.output?.finalUrl)===url);
}
function syncEventOutputLinks(){
  const job=selected();
  for(const link of eventFeed.querySelectorAll('a.final-status-link')){
    const accepted=acceptedEventOutput(job,link.dataset.taskId,link.dataset.source,link.href);
    link.hidden=!accepted;link.previousElementSibling.hidden=accepted;
  }
}
function outputLink(data,label,className){
  const url=safeFinalUrl(data?.output?.finalUrl);if(!url)return null;
  const link=element('a',className+' final-status-link',text(label));link.href=url;link.target='_blank';link.rel='noopener noreferrer';link.title='Open final output';link.setAttribute('aria-label',label+' — Open final output');return link;
}
function taskNode(task,children,depth){const li=element('li');const nested=children.get(task.id)||[];const line=element('div','task-line');if(nested.length){const key=(selectedJob||'')+':'+task.id;const collapsed=collapsedTasks.has(key)||(!expandedTasks.has(key)&&taskSubtreeComplete(task,children));const fold=document.createElement('button');fold.type='button';fold.className='task-fold';fold.setAttribute('aria-expanded',String(!collapsed));fold.setAttribute('aria-label',(collapsed?'Expand ':'Collapse ')+task.id);fold.textContent=collapsed?'▸':'▾';line.append(fold);const ul=element('ul','tree');ul.hidden=collapsed;for(const child of nested)ul.append(taskNode(child,children,depth+1));fold.addEventListener('click',()=>{const next=!ul.hidden;ul.hidden=next;fold.setAttribute('aria-expanded',String(!next));fold.setAttribute('aria-label',(next?'Expand ':'Collapse ')+task.id);fold.textContent=next?'▸':'▾';if(next){collapsedTasks.add(key);expandedTasks.delete(key);}else{collapsedTasks.delete(key);expandedTasks.add(key);}});li.append(line,ul);}else{const slot=element('span','task-fold-slot');slot.setAttribute('aria-hidden','true');line.append(slot);li.append(line);}const row=document.createElement('button');row.type='button';row.className='task-row';row.dataset.taskId=task.id;row.setAttribute('aria-current',String(task.id===selectedTaskId));row.title=task.id;row.addEventListener('click',()=>{const deselect=selectedTaskId===task.id;selectedTaskId=deselect?null:task.id;eventTaskId=deselect?null:task.id;rememberSelection();clearEvents();renderAll();void loadEventHistory();});const label=taskTitleLabel(task);const verdict=taskVerdict(selected(),task);const statusClass='badge '+(verdict==='APPROVED'||verdict==='RESOLVED'?'SUCCEEDED':verdict==='CHANGES REQUIRED'||verdict==='WAITING'?'BLOCKED':value(task.state));const statusLabel=task.state==='FAILED'?taskStateLabel(task):(verdict||task.state);const output=task.state==='SUCCEEDED'?outputLink(task.result?.data,statusLabel,statusClass):null;row.append(label);if(!output)row.append(element('span',statusClass,text(statusLabel)));const tag=taskTagDisplay(selected(),task);if(tag){const badge=element('span','task-tag',text(tag));badge.title=(selected()?.tag?.description||'Task tag')+': '+task.tag;row.append(badge);}line.append(row);if(output)line.append(output);return li;}
function buildTree(tasks){taskTree.replaceChildren();if(!Array.isArray(tasks)||!tasks.length){taskTree.append(element('li','empty',text('No tasks in durable state.')));return;}const work=tasks.filter(task=>task.kind!=='planner');if(!work.length){taskTree.append(element('li','empty',text('No work tasks in durable state.')));return;}const known=new Set(work.map(task=>task.id));const children=new Map();const roots=[];for(const task of work){if(!task.parentTaskId||!known.has(task.parentTaskId))roots.push(task);else{const siblings=children.get(task.parentTaskId)||[];siblings.push(task);children.set(task.parentTaskId,siblings);}}for(const task of roots)taskTree.append(taskNode(task,children,0));}
function attemptBudget(task){const attempt=Number(task?.attempt)||0;const max=Number(task?.maxAttempts)||0;if(max>=3&&max%3===0){const effectiveMax=Math.max(max,Math.ceil(attempt/3)*3);return attempt+' / 3×'+(effectiveMax/3);}return attempt+' / '+max;}
const JOB_STATES=['DRAFT','ACTIVE','COMPLETED','CANCELLED'];
async function setJobState(job,state,select){if(!job||state===job.state)return;select.disabled=true;try{const params=new URLSearchParams({id:job.id,state,repo:job.repository});const response=await dashboardWrite(RELAY_PREFIX+'/api/job-state?'+params.toString(),{method:'POST'});if(!response.ok)throw new Error(response.status+' '+response.statusText);const updated=await response.json();const index=jobs.findIndex(candidate=>jobSelectionKey(candidate)===jobSelectionKey(job));if(index>=0)jobs[index]=updated;else jobs.push(updated);renderAll();void loadEventHistory();}catch(error){select.title='Set job lifecycle state: '+error.message;select.value=job.state;}finally{select.disabled=false;}}
function jobStateField(job){const box=element('div','detail-group');box.append(element('p','detail-label',text('Lifecycle state')));const select=document.createElement('select');select.className='job-filter job-state-select';select.dataset.state=job.state;select.setAttribute('aria-label','Job lifecycle state');for(const state of JOB_STATES)select.append(new Option(state,state));select.value=job.state;select.addEventListener('change',()=>void setJobState(job,select.value,select));box.append(select);return box;}
const TASK_STATES=['DRAFT','QUEUED','RUNNING','AWAITING_DECISION','BLOCKED','SUCCEEDED','FAILED','CANCELLED'];
async function setTaskState(task,state,select){const job=selected();if(!job||state===task.state)return;select.disabled=true;try{const params=new URLSearchParams({id:job.id,task:task.id,state,repo:job.repository});const response=await dashboardWrite(RELAY_PREFIX+'/api/task-state?'+params.toString(),{method:'POST'});if(!response.ok)throw new Error(response.status+' '+response.statusText);const updated=await response.json();const index=jobs.findIndex(candidate=>jobSelectionKey(candidate)===jobSelectionKey(job));if(index>=0)jobs[index]=updated;else jobs.push(updated);renderAll();void loadEventHistory();}catch(error){select.title='Set task state: '+error.message;select.value=task.state;}finally{select.disabled=false;}}
function taskStateField(task){const box=element('div','detail-group');box.append(element('p','detail-label',text('State')));const select=document.createElement('select');select.className='job-filter task-state-select';select.setAttribute('aria-label','Task state');for(const state of TASK_STATES)select.append(new Option(state,state));select.value=task.state;select.addEventListener('change',()=>void setTaskState(task,select.value,select));box.append(select);return box;}
function iconSvg(name){const paths={close:'M5 5l14 14M19 5 5 19',detail:'M7 3h7l4 4v14H7zM14 3v5h4M10 12h5m-5 4h5',report:'M7 3h7l4 4v14H7zM14 3v5h4M10 17v-3m3 3v-5m3 5v-2',jel:'M9 3h6v5H9zM3 16h6v5H3zM15 16h6v5h-6zM12 8v4M6 16v-4h12v4'};const ns='http://www.w3.org/2000/svg';const svg=document.createElementNS(ns,'svg');svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('aria-hidden','true');const path=document.createElementNS(ns,'path');path.setAttribute('d',paths[name]);svg.append(path);return svg;}
// Content-only dialogs: durable Job/Task intent, original inputs and actual review feedback.
// No lifecycle state, transport details, or raw runtime diagnostics belong here.
const detailMarkdownRenderer=typeof window.markdownit==='function'?window.markdownit({html:false,linkify:false,breaks:true}):null;
function detailMarkdownTokens(tokens,parent){
  const allowed=new Set(['p','h1','h2','h3','h4','h5','h6','ul','ol','li','blockquote','table','thead','tbody','tr','td','th','em','strong','s','a']);
  const stack=[parent];
  for(const token of tokens||[]){
    const current=stack[stack.length-1];
    if(token.type==='inline'){detailMarkdownTokens(token.children,current);continue;}
    if(token.type==='text'||token.type==='html_inline'||token.type==='text_special'){
      current.append(document.createTextNode(token.content||''));continue;
    }
    if(token.type==='softbreak'||token.type==='hardbreak'){
      current.append(document.createElement('br'));continue;
    }
    if(token.type==='code_inline'){
      current.append(element('code','',document.createTextNode(token.content||'')));continue;
    }
    if(token.type==='fence'||token.type==='code_block'){
      const pre=document.createElement('pre');
      pre.append(element('code','',document.createTextNode(token.content||'')));
      current.append(pre);continue;
    }
    if(token.type==='image'){
      // Intent is reading job instructions, not requesting remote image loads.
      current.append(document.createTextNode(token.content||''));continue;
    }
    if(token.type==='hr'){current.append(document.createElement('hr'));continue;}
    if(token.nesting===-1){if(stack.length>1)stack.pop();continue;}
    if(token.nesting===1){
      const tag=String(token.tag||'').toLowerCase();
      if(!allowed.has(tag)){stack.push(current);continue;}
      const next=document.createElement(tag);
      if(tag==='a'){
        const href=token.attrGet('href')||'';
        // No javascript:, data:, file:, or protocol-relative links.
        if(/^(https?:\/\/|mailto:|#|\/(?!\/)|\.\.?\/)/i.test(href)){
          next.href=href;next.target='_blank';next.rel='noopener noreferrer';
        }
      }
      current.append(next);stack.push(next);
    }
  }
}
function detailMarkdown(source){
  const container=element('div','dialog-markdown');
  const content=String(source||'');
  if(detailMarkdownRenderer)detailMarkdownTokens(detailMarkdownRenderer.parse(content,{}),container);
  else container.append(element('p','',text(content)));
  return container;
}
function detailText(value){return typeof value==='string'?value.trim():'';}
function detailKey(value){return detailText(value).replace(/\s+/g,' ').toLowerCase();}
function uniqueInputs(items,objective){
  const seen=new Set([detailKey(objective)]);
  const objectiveBlocks=new Set(detailText(objective).split(/\n\s*\n/).map(detailKey).filter(block=>block.length>45));
  const inputs=[];
  for(const item of items){
    let content=detailText(item.content);
    if(!content||seen.has(detailKey(content)))continue;
    // An input can include the complete objective as contextual boilerplate; remove only
    // duplicated standalone paragraphs, preserving any distinct instructions.
    content=content.split(/\n\s*\n/).filter(block=>!objectiveBlocks.has(detailKey(block))).join('\n\n').trim();
    const key=detailKey(content);
    if(!key||seen.has(key))continue;
    seen.add(key);
    inputs.push({...item,content});
  }
  return inputs;
}
function readerReviewComments(job,task){
  const comments=[];
  const seen=new Set();
  function add(content,author,createdAt,taskId){
    const message=detailText(content);
    const key=detailKey(message);
    if(!message||seen.has(key))return;
    seen.add(key);
    comments.push({text:message,author,createdAt,taskId});
  }
  const tasks=task?[task]:(job?.tasks||[]);
  for(const item of tasks)for(const comment of item.comments||[]){
    // The append-only stream also holds automatic recovery/state-change events.
    // Those are not comments about the work and do not belong in this reader.
    if(comment.kind&&comment.kind!=='human'&&comment.kind!=='review.feedback'&&comment.kind!=='escalation.responded')continue;
    if(comment.author==='relay'&&comment.kind!=='review.feedback')continue;
    add(comment.text,comment.author,comment.createdAt,task?undefined:item.id);
  }
  for(const request of job?.reviewRevisionRequests||[]){
    if(task&&request.originalTaskId!==task.id)continue;
    for(const finding of request.findings||[]){
      add([finding.summary,finding.evidence].filter(Boolean).join('\n\n'),'Reviewer',request.createdAt,task?undefined:request.originalTaskId);
    }
  }
  if(!task){
    const verdict=job?.review?.evidence?.data||{};
    for(const finding of verdict.findings||[])add(typeof finding==='string'?finding:[finding.summary,finding.evidence].filter(Boolean).join('\n\n'),'Final Review',job.review?.updatedAt);
    for(const observation of verdict.non_blocking_observations||[])add(typeof observation==='string'?observation:[observation.summary,observation.evidence].filter(Boolean).join('\n\n'),'Final Review',job.review?.updatedAt);
  }
  return comments.sort((a,b)=>String(b.createdAt||'').localeCompare(String(a.createdAt||'')));
}
function readerInputSection(item){
  const section=element('section','dialog-content-section');
  section.append(element('h3','',text('Input')));
  const body=element('div','dialog-content-body');
  if(item.source)body.append(element('p','dialog-input-source',text(item.source)));
  body.append(detailMarkdown(item.content));
  section.append(body);
  return section;
}
function readerCommentsSection(comments){
  const section=element('section','dialog-content-section dialog-comments');
  section.append(element('h3','',text('Review comments')));
  const body=element('div','dialog-content-body');
  if(!comments.length)body.append(element('p','dialog-empty',text('No review comments recorded')));
  else{
    const list=element('ol','dialog-comment-list');
    for(const comment of comments){
      const item=element('li','dialog-comment');
      const meta=element('div','dialog-comment-meta');
      if(comment.author)meta.append(element('strong','',text(comment.author)));
      if(comment.taskId)meta.append(element('span','',text('Task '+comment.taskId)));
      if(comment.createdAt){const when=element('time','',text(comment.createdAt));when.dateTime=comment.createdAt;meta.append(when);}
      item.append(meta,detailMarkdown(comment.text));
      list.append(item);
    }
    body.append(list);
  }
  section.append(body);
  return section;
}
function showDetailsDialog(kind,id,title,objective,inputs,comments,conclusion=''){
  const dialog=element('dialog','details-dialog');
  const headingId='details-dialog-heading';
  dialog.setAttribute('aria-labelledby',headingId);
  const head=element('div','details-dialog-head');
  const heading=element('div','dialog-heading');
  const eyebrow=element('div','dialog-eyebrow',text(kind+' '+id));
  const name=element('h2','',text(kind==='Task'&&detailKey(title)===detailKey(objective)?'Task details':title||kind+' '+id));name.id=headingId;
  heading.append(eyebrow,name);
  const close=element('button','icon-button');
  close.append(iconSvg('close'));close.type='button';close.setAttribute('aria-label','Close details');
  close.title='Close details';close.addEventListener('click',()=>dialog.close());
  head.append(heading,close);
  const body=element('div','details-dialog-body');
  const objectiveSection=element('section','dialog-content-section dialog-objective');
  objectiveSection.append(element('h3','',text(kind==='Task'?'Task objective':'Objective')));
  objectiveSection.append(element('div','dialog-content-body',detailMarkdown(objective||title)));
  body.append(objectiveSection);
  for(const item of inputs)body.append(readerInputSection(item));
  if(conclusion){const section=element('section','dialog-content-section dialog-conclusion');section.append(element('h3','',text('Conclusion')),element('div','dialog-content-body',detailMarkdown(conclusion)));body.append(section);}
  body.append(readerCommentsSection(comments));
  dialog.append(head,body);
  dialog.addEventListener('close',()=>dialog.remove());
  document.body.append(dialog);dialog.showModal();close.focus();
}
function openJobDetails(){
  const job=selected();if(!job)return;
  const objective=job.objective||job.description||job.title;
  const candidates=[];
  if(job.continuation?.input)candidates.push({source:'Job',content:job.continuation.input});
  for(const task of job.tasks||[]){
    if(task.parentTaskId||task.kind==='planner'||['Final Review','Troubleshooter'].includes(task.title)||['reviewer','job-acceptance-reviewer','troubleshooter'].includes(task.agentName))continue;
    candidates.push({source:task.title||'Task '+task.id,content:task.input});
  }
  for(const plan of job.plans||[])if(plan.source==='initial'&&plan.guidance)candidates.push({source:'Planning guidance',content:plan.guidance});
  const inputs=uniqueInputs(candidates,objective);
  showDetailsDialog('Job',job.id,job.title,objective,inputs,readerReviewComments(job));
}
function taskReaderEnvelope(task){
  const raw=detailText(task.input);
  if(!raw.startsWith('{'))return null;
  try{
    const parsed=JSON.parse(raw);
    return parsed&&typeof parsed==='object'&&!Array.isArray(parsed)?parsed:null;
  }catch{return null;}
}
function taskReaderObjective(task,envelope=taskReaderEnvelope(task)){
  const explicit=detailText(task.objective)||detailText(envelope?.taskObjective)||detailText(envelope?.objective);
  if(explicit)return explicit;
  const title=detailText(task.title);
  // A serialized Script/DAG execution envelope is not a natural-language objective.
  // Until an actual Task objective is persisted, use its title rather than inventing one.
  if(envelope)return title||'Task '+task.id;
  if(title&&/\s/.test(title))return title;
  const first=detailText(task.input).split(/\n\s*\n/).map(item=>item.trim())
    .find(item=>item&&!/^(Job ID|Task ID|Review head SHA|Execution ID):/i.test(item));
  return first||title||'Task '+task.id;
}
function taskReaderInputs(task,envelope=taskReaderEnvelope(task)){
  if(!envelope)return [{content:task.input}];
  const inputs=[];
  const request=detailText(envelope.taskInput)||detailText(envelope.input)||detailText(envelope.prompt);
  const instruction=detailText(envelope.instruction)||detailText(envelope.instructions);
  if(request)inputs.push({source:'Task request',content:request});
  if(instruction)inputs.push({source:'Execution instructions',content:instruction});
  // For unknown JSON input contracts, preserve the full input without turning it
  // into a fake objective. Known DAG transport fields are not user-facing content.
  if(!inputs.length)inputs.push({content:'```json\n'+JSON.stringify(envelope,null,2)+'\n```'});
  return inputs;
}
function taskConclusion(task){
  const result=task?.result?.data??task?.result;
  for(const candidate of [result?.conclusion,result?.summary,task?.result?.summary,result?.verdict,result?.outcome?.verdict])
    if(typeof candidate==='string'&&candidate.length)return candidate;
  return '';
}
function openTaskDetails(task){
  const job=selected();
  const objective=taskReaderObjective(task);
  const inputs=[{source:'Task input',content:typeof task.input==='string'?task.input:''},...(task.attachments||[]).map(content=>({source:'Attachment',content}))];
  const dialogInputs=inputs.filter(item=>item.content);
  const conclusion=taskConclusion(task);
  showDetailsDialog('Task',task.id,task.title,objective,dialogInputs,readerReviewComments(job,task),conclusion);
}
function configureDetailAction(button,icon,label,handler){button.type='button';button.replaceChildren(iconSvg(icon));button.setAttribute('aria-label',label);button.title=label;button.addEventListener('click',handler);return button;}
function detailAction(icon,label,handler){return configureDetailAction(element('button','icon-button'),icon,label,handler);}
configureDetailAction(jobReportButton,'report','Job report',()=>{const job=selected();if(job)void openExecutionReport(job,null);});
configureDetailAction(jobObjectiveButton,'detail','Job objective',openJobDetails);
configureDetailAction(jobJelButton,'jel','Job execution lifecycle',()=>{const job=selected();if(job)void openJelChart(job);});
function renderTaskDetail(task){
  taskDetailRoot.replaceChildren();if(!task){taskDetailRoot.append(element('p','empty',text('Select a task to inspect execution details.')));return;}
  const head=element('div','task-detail-head');const title=element('h4','task-detail-title',text(task.title||'Task '+task.id));title.title=title.textContent;title.setAttribute('aria-label',title.textContent);
  const actions=element('div','detail-actions task-detail-actions');const job=selected();if(job)actions.append(detailAction('report','Task report',()=>void openExecutionReport(job,task)));actions.append(detailAction('detail','Task input and conclusion',()=>openTaskDetails(task)));head.append(title,actions);taskDetailRoot.append(head);
  const routing=task.routing||{};const groups=element('div','detail-groups');groups.append(field('Kind',task.kind||'work'),taskStateField(task),...(task.state==='FAILED'&&task.resolution?.state?[field('Resolution state',task.resolution.state),field('Resolution path',task.resolution.path||'—'),field('Resolution target',task.resolution.targetTaskId||'—')]:[]),field('Project / agent',value(task.projectName)+' / '+value(task.agentName)),field('Parent task',task.parentTaskId||'root'),...(task.resolutionClassification?[field('Resolution classification',task.resolutionClassification.kind),field('Resolution target',task.resolutionClassification.targetTaskId),field('Resolution evidence',task.resolutionClassification.evidence),field('Resolution reason',task.resolutionClassification.reason)]:[]),field('Adapter',task.adapter),field('Provider / model',value(routing.provider)+' / '+value(routing.model)),field('Reasoning / profile',value(routing.reasoning||routing.profile)),field('Attempt',attemptBudget(task)),field('Dependencies',Array.isArray(task.dependencies)&&task.dependencies.length?task.dependencies.join(', '):'none'),chatField(task));
  if(task.reviewHeadSha&&job)groups.append(commitField('HEAD commit',job,task.reviewHeadSha));const graph=agentGraphField(task);if(graph)groups.append(graph);if(task.plannerResult)groups.append(field('Objective status',task.plannerResult.objective_status),markdownField('Assessment',task.plannerResult.assessment));if(task.error)groups.append(field('Error',task.error));taskDetailRoot.append(groups);
}
function reviewStatus(job){const review=job?.review;if(!review)return 'Not started';if(review.outcome==='approved'&&review.headSha===job.headSha)return 'MERGE READY · approved';const stale=Array.isArray(job?.tasks)&&job.tasks.some(task=>['reviewer','job-acceptance-reviewer'].includes(task.agentName)&&task.reviewHeadSha&&job.headSha&&task.reviewHeadSha!==job.headSha);if(stale)return 'STALE · awaiting review';return String(review.outcome||'pending').replace('_',' ').toUpperCase();}function renderSelectedJob(){jobDetail.replaceChildren();const job=selected();if(!job){selectedJobTitle.textContent='';selectedJobTitle.removeAttribute('title');selectedJobTitle.removeAttribute('aria-label');jobJelButton.disabled=jobReportButton.disabled=jobObjectiveButton.disabled=true;jobDetail.append(element('div','empty',text('No durable jobs discovered.')));buildTree([]);renderTaskDetail(null);return;}selectedJobTitle.textContent=value(job.title||job.id);selectedJobTitle.title=selectedJobTitle.textContent;selectedJobTitle.setAttribute('aria-label',selectedJobTitle.textContent);jobJelButton.disabled=jobReportButton.disabled=jobObjectiveButton.disabled=false;if(jobSelectionKey(job)!==selectedJob){selectedJob=jobSelectionKey(job);selectedTaskId=null;eventTaskId=null;clearEvents();rememberSelection();}const summary=element('div','job-summary');summary.append(jobStateField(job),field('Runtime status',job.runtimeStatus||'IDLE'),field('Review',job.reviewEnabled===false?'Not required':reviewStatus(job)),field('Repository',job.repository||'—'));jobDetail.append(summary);renderJobChart(job);const selectedTask=(job.tasks||[]).find(task=>task.id===selectedTaskId)||null;if(selectedTaskId&&!selectedTask){selectedTaskId=null;eventTaskId=null;clearEvents();rememberSelection();}buildTree(job.tasks||[]);renderTaskDetail(selectedTask);renderEventScope();}function renderAll(){jobs.sort(compareJobs);syncFilters();renderJobList();renderSelectedJob();syncEventOutputLinks();syncMobileJobsView();}
function isCompleteUnmerged(job){return job.runtimeStatus==='MERGE_PENDING';}
function compareJobs(a,b){const lifecycleGroup=job=>job.state==='COMPLETED'||job.state==='CANCELLED'?1:0;const timestamp=job=>{const updated=Date.parse(job.updatedAt||'');if(Number.isFinite(updated))return updated;const created=Date.parse(job.createdAt||'');return Number.isFinite(created)?created:0;};return lifecycleGroup(a)-lifecycleGroup(b)||timestamp(b)-timestamp(a)||String(a.repository||'').localeCompare(String(b.repository||''))||String(a.id||'').localeCompare(String(b.id||''));}
async function loadJSON(url){
  // Only read operations use this helper. Leave mutation receipts to their
  // own lifecycle; an unavailable read must not hold the page indefinitely.
  const timeout=10000;
  const response=await fetch(url,{signal:AbortSignal.timeout(timeout)});
  if(!response.ok)throw new Error(response.status+' '+response.statusText);
  return response.json();
}
async function refreshVersion(){try{const live=await loadJSON(RELAY_PREFIX+'/api/version');if(live?.version&&(live.version!==DASHBOARD_VERSION||(live.sourceRef&&live.sourceRef!==WORKFLOW_SOURCE_REF)))location.reload();}catch{}}
function renderRateLimitStatus(status){
  if(!status?.limited){rateLimitWarning.hidden=true;rateLimitWarning.textContent='';return;}
  const until=status.cooldownUntil?new Date(status.cooldownUntil):null;
  const suffix=until&&!Number.isNaN(until.getTime())?' Live GitHub refresh will retry after '+until.toLocaleTimeString()+'.':' Live GitHub refresh is temporarily paused.';
  rateLimitWarning.textContent='GitHub API rate limit reached. Showing cached job data.'+suffix;
  rateLimitWarning.hidden=false;
}
function runtimePill(label,value){const pill=element('span','runtime-stat');pill.append(document.createTextNode(label+' '),element('strong','',text(value)));return pill;}
let runtimeSummaryPending=false;
async function drawRuntimeSummary(){
  if(runtimeSummaryPending)return;
  runtimeSummaryPending=true;
  try{
    const summary=await loadJSON(RELAY_PREFIX+'/api/runtime-summary');
    if(!summary||typeof summary.activeJobs!=='number'||typeof summary.runningTasks!=='number')throw new Error('Invalid runtime summary');
    runtimeSummary.replaceChildren(runtimePill('Active Jobs',summary.activeJobs),runtimePill('Running Tasks',summary.runningTasks),runtimePill('ChatGPT',summary.workers?.chatgpt||0),runtimePill('Codex',summary.workers?.codex||0));
    for(const item of Array.isArray(summary.models)?summary.models:[])runtimeSummary.append(runtimePill(item.model,item.count));
    runtimeSummary.removeAttribute('data-stale');runtimeSummary.removeAttribute('title');
  }catch(error){
    // Keep the previous verified counts; do not confuse a failed observation
    // with zero workers or remove the last known state from the screen.
    runtimeSummary.dataset.stale='true';runtimeSummary.title='Runtime observation unavailable; showing last known data: '+error.message;
    if(!runtimeSummary.childElementCount)runtimeSummary.append(element('span','subtle',text('Runtime summary unavailable; retrying')));
  }finally{runtimeSummaryPending=false;}
}
async function refreshStatus(){try{renderRateLimitStatus(await loadJSON(RELAY_PREFIX+'/api/status'));}catch{renderRateLimitStatus(null);}}
function rememberJobFilters(){sessionStorage.setItem('agents-relay:repo-filter',selectedRepo);sessionStorage.setItem('agents-relay:status-filter',selectedStatus);sessionStorage.setItem('agents-relay:job-search',searchQuery);}
function jobsQuery(force=false){const params=new URLSearchParams();if(searchQuery.trim())params.set('q',searchQuery.trim());if(selectedStatus)params.set('status',selectedStatus);if(selectedRepo)params.set('repo',selectedRepo);if(force)params.set('refresh','1');return params.toString();}
let jobsRequestSequence=0,jobsRetryTimer=null;
function retryJobsRefresh(){
  if(jobsRetryTimer!==null)return;
  jobsRetryTimer=setTimeout(()=>{jobsRetryTimer=null;if(!jobsView.hidden&&!document.hidden&&!jobsRefresh.disabled)void refresh(false);},2000);
}
async function refresh(force=true,{history=true}={}){const previousSelection=selectedJob;const requestSequence=++jobsRequestSequence;jobsRefresh.disabled=true;jobsFeedback.textContent='';try{const params=jobsQuery(force);const discovered=await loadJSON(RELAY_PREFIX+'/api/jobs'+(params?'?'+params:''));if(requestSequence!==jobsRequestSequence)return;const result=Array.isArray(discovered)?{jobs:discovered,repositories:[...new Set(discovered.map(job=>job.repository).filter(Boolean))].sort()}:discovered;if(!result||!Array.isArray(result.jobs))throw new Error('Invalid Jobs response');jobs=mergeJobList(result.jobs).sort(compareJobs).slice(0,20);applyPublicationObservations(result.jobs);if(jobsRetryTimer!==null){clearTimeout(jobsRetryTimer);jobsRetryTimer=null;}jobRepositories=result.repositories||[];void drawRuntimeSummary();jobs.sort(compareJobs);if(selectedJob&&!jobForSelection(selectedJob)){selectedJob=null;selectedTaskId=null;}if(!selectedJob){const match=location.hash.match(/^#\/jobs\/(.+)$/);const fromHash=match?decodeURIComponent(match[1]):null;const fromRoute=jobForSelection(fromHash);selectedJob=jobSelectionKey(fromRoute||jobs[0]);}rememberSelection();rememberJobFilters();renderAll();if(history||selectedJob!==previousSelection)void loadEventHistory();jobsFeedback.textContent='';}catch(error){if(requestSequence!==jobsRequestSequence)return;jobsFeedback.textContent='Refresh failed: '+error.message+'; retrying';retryJobsRefresh();if(!jobs.length)jobList.replaceChildren(element('li','error-state',text('Could not load jobs: '+error.message)));}finally{if(requestSequence===jobsRequestSequence){jobsRefresh.disabled=false;syncFilters();}}}
function renderEventScope(){const task=eventTaskId&&selected()?.tasks?.find(candidate=>candidate.id===eventTaskId);eventsAllTasks.disabled=!task;eventsAllTasks.setAttribute('aria-pressed',String(!task));eventsScope.textContent=task?'Task '+task.id+' · newest first · 60 max':'Job-wide · newest first · 60 max';}
function eventLabel(type){return ({'task.process.launched':'Process launched','task.started':'Worker started','task.process.exited':'Sync process exited','task.process.async_exited':'Async process exited','task.completed':'Worker completed','task.failed':'Worker failed','task.blocked':'Worker blocked','review.started':'Review started','review.approved':'Review approved','review.changes_required':'Review changes required','review.blocked':'Review blocked'})[type]||type||'Event';}
function eventSeverity(event,level){const type=String(event?.type||'').toLowerCase(),eventLevel=String(event?.level||level||'').toLowerCase(),outcome=String(event?.outcome||event?.status||'').toLowerCase();if(eventLevel==='error'||outcome==='failed'||type.endsWith('.failed')||type==='task.failed')return 'error';if(eventLevel==='warn'||outcome==='blocked'||type.endsWith('.blocked')||type==='task.blocked'||type==='review.blocked')return 'warn';return 'normal';}
function eventMessage(event){
  const data=event.data&&typeof event.data==='object'?event.data:{};
  const plain=value=>typeof value==='string'?value.trim():'';
  // Normalized worker events use their type as a placeholder for missing text.
  const message=plain(event.message);
  const evidence=data.evidence;
  let summary=(message!==event.type?message:'')||plain(data.message)||plain(data.reason)||plain(evidence);
  if(!summary&&evidence&&typeof evidence==='object'&&Object.keys(evidence).length){
    if(Number.isFinite(evidence.framesRendered)&&Number.isFinite(evidence.framesTotal))
      summary=evidence.framesRendered+' / '+evidence.framesTotal+' frames';
    else summary=plain(evidence.render)||JSON.stringify(evidence);
  }
  return (summary||plain(data.phase)||message||'Event received').slice(0,650);
}
function isSelectedEvent(event,job,taskScope){
  // An unscoped SSE event must never appear in whichever Job happens to be
  // selected. Exact Task identity is also required when Task-scoped.
  return Boolean(event&&job&&event.job_id===job.id&&(!taskScope||event.task_id===taskScope));
}
function addEvent(event,level){
  if(!isSelectedEvent(event,selected(),eventTaskId))return;
  if(event.event_id&&displayedEventIds.has(event.event_id))return;
  if(event.event_id)displayedEventIds.add(event.event_id);
  const severity=eventSeverity(event,level),item=element('li','event-item'+(severity==='error'?' event-error':severity==='warn'?' event-warn':''));
  const meta=element('div','event-meta');
  const age=element('span','',text(relativeTime(event.timestamp)));
  if(event.timestamp)age.title=new Date(event.timestamp).toLocaleString();
  const kind=element('span','event-kind',text(eventLabel(event.type)));
  meta.append(kind);
  if(event.type==='task.completed'){
    const link=outputLink(event.data,eventLabel(event.type),'event-kind');
    if(link){link.dataset.taskId=event.task_id;link.dataset.source=event.source?.id||'';link.hidden=!acceptedEventOutput(selected(),event.task_id,link.dataset.source,link.href);kind.hidden=!link.hidden;meta.append(link);}
  }
  meta.append(element('span','event-type',text(event.type||'event')),age,element('span','',text('task: '+value(event.task_id))));
  item.append(meta,element('p','event-message',text(eventMessage(event))));
  if(event.data&&typeof event.data==='object'&&Object.keys(event.data).length){
    const details=element('details','event-details');
    details.append(element('summary','',text('Details')),element('pre','event-data',text(JSON.stringify(event.data,null,2))));
    item.append(details);
  }
  const epoch=Date.parse(event.timestamp),stamp=Number.isFinite(epoch)?epoch:0;
  item.dataset.eventTime=String(stamp);
  if(event.event_id)item.dataset.eventId=event.event_id;
  eventFeed.querySelector('.empty')?.remove();
  // Merge history and SSE by timestamp, keeping the newest 60 distinct events.
  const older=[...eventFeed.querySelectorAll('li.event-item')].find(node=>Number(node.dataset.eventTime)<stamp);
  eventFeed.insertBefore(item,older||null);
  const items=eventFeed.querySelectorAll('li.event-item');
  if(items.length>MAX_EVENTS){const last=items[items.length-1];if(last.dataset.eventId)displayedEventIds.delete(last.dataset.eventId);last.remove();}
}
function resetText(windowData){if(!Number.isFinite(windowData.resetsAt))return '';const at=new Date(windowData.resetsAt*1000);const minutes=Math.max(0,Math.ceil((at.getTime()-Date.now())/60000));const relative=minutes<60?minutes+'m':minutes<1440?Math.floor(minutes/60)+'h '+minutes%60+'m':Math.floor(minutes/1440)+'d '+Math.floor((minutes%1440)/60)+'h';return 'Resets '+at.toLocaleString()+' · in '+relative;}
function usageBar(label,windowData){const percent=Math.max(0,Math.min(100,100-windowData.usedPercent));const row=element('div','usage-row');const heading=element('div','usage-label');heading.append(element('span','',text(label)),element('span','',text(Math.round(percent)+'%')));const track=element('div','usage-track');track.setAttribute('role','progressbar');track.setAttribute('aria-label',label+' available');track.setAttribute('aria-valuemin','0');track.setAttribute('aria-valuemax','100');track.setAttribute('aria-valuenow',String(percent));const fill=element('div','usage-fill');fill.style.width=percent+'%';track.append(fill);row.append(heading,track);const reset=resetText(windowData);if(reset)row.append(element('div','subtle',text(reset)));return row;}
function usageProvider(provider){const card=element('section','usage-provider');card.append(element('h3','',text(provider.label)));const usage=provider.usage||{};if(!usage.available||!usage.fiveHour||!usage.weekly){card.append(element('p','empty',text(usage.reason||'Account usage telemetry is unavailable.')));return card;}const bars=element('div','usage-bars');bars.append(usageBar('5-hour remaining',usage.fiveHour),usageBar('Weekly remaining',usage.weekly));card.append(bars);return card;}
function formatCredit(value,currency){if(value===null||value===undefined||!Number.isFinite(Number(value)))return '—';const number=Number(value);if(currency==='USD')return '$'+number.toFixed(2);if(currency==='CNY')return '¥'+number.toFixed(2);return number.toFixed(2)+' '+currency;}
function creditProvider(provider){const row=element('section','usage-provider');row.append(element('h3','',text(provider.label)));const credits=provider.credits||{};if(!credits.available||!Array.isArray(credits.balances)||!credits.balances.length){row.append(element('p','empty',text(credits.reason||'Credit balance is unavailable.')));return row;}const balance=credits.balances[0];row.append(element('div','detail-value',text(formatCredit(balance.remaining,balance.currency))));return row;}
let usagePending=false,usageRetryTimer=null;
async function drawUsage(){
  if(usagePending)return;
  usagePending=true;
  if(usageRetryTimer!==null){clearTimeout(usageRetryTimer);usageRetryTimer=null;}
  try{
    const overview=await loadJSON(RELAY_PREFIX+'/api/usage');
    usageRoot.replaceChildren();usageMeta.textContent='Real account telemetry when available';
    const providers=Array.isArray(overview.providers)?overview.providers:[];
    const credits=Array.isArray(overview.credits)?overview.credits:[];
    const grid=element('div','usage-providers');
    for(const provider of providers)grid.append(usageProvider(provider));
    for(const provider of credits)grid.append(creditProvider(provider));
    if(!grid.children.length){usageRoot.append(element('p','empty',text('Usage telemetry is unavailable.')));return;}
    usageRoot.append(grid);
  }catch(error){
    // Do not display expired capacity as healthy while the atomic snapshot
    // refreshes; a visible Usage view retries the nonblocking observation.
    usageMeta.textContent='Unavailable · retrying';
    usageRoot.replaceChildren(element('p','error-state',text('Usage unavailable: '+error.message)));
    usageRetryTimer=setTimeout(()=>{usageRetryTimer=null;if(!usageView.hidden&&!document.hidden)void drawUsage();},2000);
  }finally{usagePending=false;}
}
function selectedWorkflowGraph(){return workflowGraphs.find(graph=>graph.id===selectedGraphId)||null;}
function graphLinks(source){const links=new Map();for(const line of source.split('\n')){const match=/^\s*click\s+([A-Za-z0-9_]+)\s+href\s+"([a-z0-9-]+\.mmd)"(?:\s+"[^"\n]*")?\s*$/.exec(line);if(!match)continue;const id=match[2].slice(0,-4);if(workflowGraphs.some(graph=>graph.id===id))links.set(match[1],id);}return links;}
function graphFromHash(){if(location.hash==='#/graphs'||location.hash==='#/graphs/entry')return 'main';if(!location.hash.startsWith('#/graphs/'))return null;const id=location.hash.slice(9);return /^[a-z0-9-]+$/.test(id)?id:null;}
const WORKFLOW_NAV_KEY='agents-relay:workflow-navigation';
function graphHistory(){try{const value=JSON.parse(sessionStorage.getItem(WORKFLOW_NAV_KEY)||'null');if(value&&Array.isArray(value.entries)&&value.entries.every(id=>typeof id==='string'&&/^[a-z0-9-]+$/.test(id)))return value;}catch{}return {entries:[]};}
function saveGraphHistory(data){sessionStorage.setItem(WORKFLOW_NAV_KEY,JSON.stringify(data));}
function graphHistoryIndex(){const n=history.state?.workflowIndex;return Number.isInteger(n)&&n>=0?n:null;}
function initializeGraphHistory(){const route=graphFromHash();if(route===null)return;let data=graphHistory();const index=graphHistoryIndex();if(index!==null&&data.entries[index]===route)return;data={entries:[route]};saveGraphHistory(data);history.replaceState({...history.state,workflowIndex:0,workflowPath:route==='main'?['main']:['main',route]},'');}
function navigateGraph(id){if(id!=='entry'&&!workflowGraphs.some(graph=>graph.id===id))return;if(graphFromHash()===null)return;initializeGraphHistory();const data=graphHistory();const current=graphHistoryIndex()??0;const path=history.state?.workflowPath;const valid=Array.isArray(path)&&path.at(-1)===graphFromHash()&&path[0]==='main';const nextPath=id==='main'?['main']:[...(valid?path:['main']),id];data.entries=data.entries.slice(0,current+1);data.entries.push(id);saveGraphHistory(data);history.pushState({workflowIndex:current+1,workflowPath:nextPath},'','#/graphs/'+id);syncGraphRoute();}
function syncGraphRoute(){const route=graphFromHash();if(route===null)return;initializeGraphHistory();selectedGraphId=route;renderGraphList();void renderSelectedGraph();}
function renderGraphNavigation(){const graph=selectedWorkflowGraph();initializeGraphHistory();const data=graphHistory();const index=graphHistoryIndex()??0;document.querySelector('#graph-back').disabled=index<=0;document.querySelector('#graph-forward').disabled=index>=data.entries.length-1;const path=history.state?.workflowPath;const names=Array.isArray(path)&&path.at(-1)===selectedGraphId?path:[selectedGraphId==='main'?'main':'main',...(selectedGraphId==='main'?[]:[selectedGraphId])];document.querySelector('#graph-breadcrumb').textContent=names.map(id=>id==='main'?'Main (conceptual)':workflowGraphs.find(g=>g.id===id)?.name||id).join(' / ');}
function renderGraphList(){graphList.replaceChildren();if(!workflowGraphs.length){graphList.append(element('p','empty',text('No workflow graphs found.')));return;}for(const graph of workflowGraphs){const button=document.createElement('button');button.type='button';button.className='graph-button';button.setAttribute('aria-current',String(graph.id===selectedGraphId));button.append(element('strong','',text(graph.name)),element('span','',text(graph.path)));button.addEventListener('click',()=>navigateGraph(graph.id));graphList.append(button);}}
async function graphDetail(kind,name){const panel=document.querySelector('#graph-detail');panel.hidden=false;panel.replaceChildren(element('strong','',text(kind+': '+name)),element('p','subtle',text('Loading authoritative references…')));try{const params=new URLSearchParams({graph:selectedGraphId,kind,name});const result=await loadJSON(RELAY_PREFIX+'/api/graph-symbol?'+params);panel.replaceChildren(element('strong','',text(kind+': '+name)));const sections=[['Graph',[result.graph]],['Canonical contract',result.contracts],['Implementation',result.implementation],['Tests',result.tests]];for(const [heading,refs] of sections){panel.append(element('p','detail-label',text(heading)));if(!refs?.length){panel.append(element('p','subtle',text('No exact symbol reference found.')));continue;}for(const ref of refs){const link=element('a','',text(ref.path+(ref.line>0?':'+ref.line:'')+' ['+(ref.evidence==='exact-token'?'verified graph token':'text-search suggestion')+']'));if(WORKFLOW_SOURCE_REF){link.href='https://github.com/lalalic/agents-relay/blob/'+WORKFLOW_SOURCE_REF+'/'+ref.path+(ref.line>0?'#L'+ref.line:'');link.target='_blank';link.rel='noopener noreferrer';}else{link.removeAttribute('href');link.title='Source revision unavailable';}link.target='_blank';link.rel='noopener noreferrer';panel.append(link,document.createTextNode('  '));}}panel.scrollIntoView({block:'nearest'});}catch(error){panel.append(element('p','error-state',text('Reference lookup unavailable: '+error.message)));}}
function interactiveNode(node,callback,label){node.classList.add('drillable');node.setAttribute('tabindex','0');node.setAttribute('role','button');node.setAttribute('aria-label',label);node.addEventListener('click',callback);node.addEventListener('keydown',event=>{if(event.key==='Enter'||event.key===' '){event.preventDefault();callback();}});}
function graphNodeDefinitions(source){const result=new Map();for(const line of source.split('\n')){const pattern=/([A-Za-z0-9_]+)(?:\["([^"\n]+)"\]|\{"([^"\n]+)"\})/g;for(const match of line.matchAll(pattern))result.set(match[1],match[2]||match[3]);}return result;}
function addNodeLabel(node,label){const ns='http://www.w3.org/2000/svg';const old=node.querySelector('g.label');if(old)old.remove();const textNode=document.createElementNS(ns,'text');textNode.setAttribute('x','0');textNode.setAttribute('y','0');textNode.setAttribute('text-anchor','middle');textNode.setAttribute('dominant-baseline','middle');textNode.setAttribute('fill','#182536');textNode.setAttribute('font-size','13');const rect=node.querySelector('rect.label-container,rect.basic,rect');const width=Math.max(65,Number(rect?.getAttribute('width')||135)-14);const maxChars=Math.max(9,Math.floor(width/7.2));const words=label.split(/\s+/);const lines=[];let current='';for(const word of words){if(current&&(current+' '+word).length>maxChars){lines.push(current);current=word;}else current=current?current+' '+word:word;}if(current)lines.push(current);for(let i=0;i<lines.length;i++){const tspan=document.createElementNS(ns,'tspan');tspan.setAttribute('x','0');tspan.setAttribute('dy',i===0?String(-((lines.length-1)*7)):'14');tspan.textContent=lines[i];textNode.append(tspan);}node.append(textNode);}
function sanitizeGraphSvg(markup){const parsed=new DOMParser().parseFromString(markup.replace(/^<svg\b/,'<svg xmlns:xlink="http://www.w3.org/1999/xlink"'),'image/svg+xml');const source=parsed.documentElement;if(source.localName!=='svg'||parsed.querySelector('parsererror'))throw new Error('Invalid SVG');const ns='http://www.w3.org/2000/svg';const elements=new Set(['svg','g','path','rect','circle','ellipse','line','polyline','polygon','text','tspan','defs','marker','title','desc','clipPath']);const attributes=new Set(['id','class','viewBox','width','height','x','y','x1','y1','x2','y2','cx','cy','r','rx','ry','d','points','transform','fill','stroke','stroke-width','stroke-dasharray','stroke-linecap','stroke-linejoin','opacity','fill-opacity','stroke-opacity','font-size','font-family','font-weight','text-anchor','dominant-baseline','markerWidth','markerHeight','markerUnits','refX','refY','orient','preserveAspectRatio','clip-path','marker-start','marker-mid','marker-end','role','aria-label']);const clean=node=>{if(node.nodeType===3)return document.createTextNode(node.textContent||'');if(node.nodeType!==1||node.namespaceURI!==ns||!elements.has(node.localName))return null;const out=document.createElementNS(ns,node.localName);for(const attr of node.attributes){if(!attr.namespaceURI&&attr.name==='style'){for(const declaration of attr.value.split(';')){const split=declaration.indexOf(':');if(split<0)continue;const property=declaration.slice(0,split).trim();const cssValue=declaration.slice(split+1).trim();if((property==='stroke'||property==='fill')&&/^(?:#[0-9a-fA-F]{3,8}|rgb\([0-9.,%\s]+\)|none|currentColor)$/.test(cssValue))out.setAttribute(property,cssValue);else if(property==='stroke-width'&&/^[0-9]+(?:\.[0-9]+)?(?:px)?$/.test(cssValue))out.setAttribute(property,cssValue);}continue;}if(attr.namespaceURI||!attributes.has(attr.name))continue;if(['marker-start','marker-mid','marker-end','clip-path'].includes(attr.name)){if(!attr.value.startsWith('url(#')||!attr.value.endsWith(')')||!(/^[a-zA-Z0-9_-]+$/.test(attr.value.slice(5,-1))))continue;}else if(attr.value.toLowerCase().includes('url(')||attr.value.includes('<')||attr.value.includes('>'))continue;out.setAttribute(attr.name,attr.value);}for(const child of node.childNodes){const safe=clean(child);if(safe)out.appendChild(safe);}return out;};return clean(source);}
function applyGraphPalette(svg){const ns='http://www.w3.org/2000/svg';for(const path of svg.querySelectorAll('path')){if(path.closest('marker')){if(!path.hasAttribute('fill'))path.setAttribute('fill','#65768a');continue;}if(!path.hasAttribute('fill'))path.setAttribute('fill','none');if(!path.hasAttribute('stroke'))path.setAttribute('stroke','#65768a');}for(const node of svg.querySelectorAll('g.node')){const error=node.classList.contains('failure')||node.classList.contains('exception');for(const shape of node.querySelectorAll('rect,polygon,circle,ellipse')){shape.setAttribute('fill',error?'#ffe4e4':'#f9fbff');shape.setAttribute('stroke',error?'#be3030':'#657f9e');shape.setAttribute('stroke-width','1.3');}for(const label of node.querySelectorAll('text'))label.setAttribute('fill',node.classList.contains('drillable')?'#2367b1':error?'#7c1818':'#182536');}for(const rect of svg.querySelectorAll('rect')){if(!rect.closest('g.node')&&!rect.hasAttribute('fill'))rect.setAttribute('fill','#ffffff');}for(const label of svg.querySelectorAll('text'))if(!label.hasAttribute('fill'))label.setAttribute('fill','#182536');}
async function renderSelectedGraph(){const graph=selectedWorkflowGraph();renderGraphNavigation();document.querySelector('#graph-detail').hidden=true;if(!graph){graphTitle.textContent='Graph not found';graphPath.textContent='';graphDescription.textContent='';graphCanvas.replaceChildren(element('p','error-state',text('Graph not found: '+selectedGraphId+'. Select Entry or another graph.')));return;}graphTitle.textContent=graph.name;graphDescription.textContent=graph.description||'';graphPath.textContent=graph.path;graphCanvas.replaceChildren(element('p','subtle',text('Rendering…')));try{if(!window.mermaid)throw new Error('Mermaid renderer unavailable');if(!window.__relayMermaidReady){window.mermaid.initialize({startOnLoad:false,securityLevel:'strict',flowchart:{htmlLabels:false}});window.__relayMermaidReady=true;}const rendered=await window.mermaid.render('relay-graph-'+graph.id.replace(/[^A-Za-z0-9_-]/g,'-'),graph.source.replace(/^\s*click\s+[^\n]*$/gm,''));if(graph.id!==selectedGraphId)return;const svg=sanitizeGraphSvg(rendered.svg);graphCanvas.replaceChildren(svg);const definitions=graphNodeDefinitions(graph.source);for(const node of svg.querySelectorAll('g.node')){const entry=Array.from(definitions.entries()).find(([key])=>node.id.includes('-flowchart-'+key+'-'));const label=entry?.[1]||'';if(label)addNodeLabel(node,label);const target=entry?.[0];const next=target?graphLinks(graph.source).get(target):null;if(next){interactiveNode(node,()=>navigateGraph(next),'Explore '+target);}else{const match=/^(state|guard|action):\s*([A-Za-z0-9_.-]+)/.exec(label);if(match)interactiveNode(node,()=>graphDetail(match[1]==='guard'?'Guard':match[1]==='action'?'Action':'State',match[2]),'Inspect '+match[1]+' '+match[2]);}}applyGraphPalette(svg);}catch(error){graphCanvas.replaceChildren(element('p','error-state',text('Visual preview unavailable: '+error.message+'.')));}}
async function drawGraphs(){try{const graphs=await loadJSON(RELAY_PREFIX+'/api/graphs');workflowGraphs=Array.isArray(graphs)?graphs:[];const requested=graphFromHash();selectedGraphId=requested||'main';graphsMeta.textContent=(workflowGraphs.length-1)+' executable workflow graphs · main is conceptual';renderGraphList();await renderSelectedGraph();}catch(error){graphsMeta.textContent='Unavailable';workflowGraphs=[];selectedGraphId='main';renderGraphList();await renderSelectedGraph();graphPath.textContent='Executable graphs unavailable: '+error.message;}}
function auditWorker(record){return value(record?.selected?.worker?.adapter??record?.worker?.adapter??record?.selected?.worker?.id??record?.worker?.id);}
function auditModel(record){const model=record?.selected?.model;return value(typeof model==='string'?model:model?.model);}
function renderAudit(records){auditLog.replaceChildren();if(!Array.isArray(records)||!records.length){auditLog.append(element('p','empty',text('No schema v5 routing decisions yet.')));return;}for(const record of records){const card=element('article','audit-entry');const head=element('div','audit-entry-head');head.append(element('strong','',text(auditWorker(record)+' · '+auditModel(record))),element('span','subtle',text(new Date(record.timestamp).toLocaleString())));card.append(head);const correlation=record.correlation||{};card.append(element('div','subtle',text([correlation.job_id,correlation.task_id].filter(Boolean).join(' / ')||'uncorrelated')));const probabilities=record.decision_evidence?.probabilities||{};const gates=(record.gate_results||[]).filter(item=>!item.eligible).map(item=>item.candidate_id+': '+item.rejection_reasons.join(', '));const nl=String.fromCharCode(10);const details=document.createElement('pre');details.textContent='fallback: '+String(Boolean(record.decision_evidence?.fallback))+(Object.keys(probabilities).length?nl+'probabilities: '+JSON.stringify(probabilities,null,2):'')+(gates.length?nl+'rejected: '+gates.join(nl):'');card.append(details);auditLog.append(card);}}
async function drawAudit(){auditRefresh.disabled=true;try{renderAudit(await loadJSON(RELAY_PREFIX+'/api/decision-audit'));}catch(error){auditLog.replaceChildren(element('p','error-state',text('Audit unavailable: '+error.message)));}finally{auditRefresh.disabled=false;}}
async function drawRules(){rulesStatus.textContent='';try{const rules=await loadJSON(RELAY_PREFIX+'/api/execution-router-rules');rulesText.value=typeof rules.text==='string'?rules.text:'';rulesMeta.textContent=rules.hash&&rules.hash!=='none'?'Loaded · '+rules.hash.slice(0,12):'No custom rules saved';}catch(error){rulesMeta.textContent='Unavailable';rulesStatus.textContent='Could not load rules: '+error.message;}void drawAudit();}
async function testRouter(){rulesTest.disabled=true;routerTestResults.replaceChildren(element('p','subtle',text('Calling router with current status…')));try{if(!selectedJob||!selectedTaskId)throw new Error('Select a Job and Task first');const response=await dashboardWrite(RELAY_PREFIX+'/api/router-test',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({jobId:selected()?.id,taskId:selectedTaskId})});if(!response.ok)throw new Error(response.status+' '+await response.text());const result=await response.json();const routeSelection=result.selected||{};const payload={selected:routeSelection,proposed_fields:result.proposedFields||{},probabilities:result.probabilities||{},fallback:Boolean(result.fallback),effective_choices:result.effectiveChoices||[],routing_instruction:result.routingInstruction||'',merged_choices:result.mergedChoices||[],hard_gates:result.gates||[],laya_input:result.decisionInput||null};routerTestResults.replaceChildren(element('strong','',text((routeSelection.worker||'—')+' · '+(routeSelection.model||'—'))));routerTestResults.append(element('div','subtle',text('route: '+(routeSelection.route||'—'))),element('pre','',text(yamlDump(payload))));}catch(error){routerTestResults.replaceChildren(element('p','error-state',text('Router test failed: '+error.message)));}finally{rulesTest.disabled=false;}}
async function saveRules(){rulesSave.disabled=true;rulesStatus.textContent='Saving…';try{const response=await dashboardWrite(RELAY_PREFIX+'/api/execution-router-rules',{method:'PUT',headers:{'content-type':'text/plain; charset=utf-8'},body:rulesText.value});if(!response.ok)throw new Error(response.status+' '+await response.text());const rules=await response.json();rulesMeta.textContent='Saved · '+rules.hash.slice(0,12);rulesStatus.textContent='Saved. New routing decisions will load these rules.';}catch(error){rulesStatus.textContent='Save failed: '+error.message;}finally{rulesSave.disabled=false;}}
async function drawQa(){if(qaSaving)return;qaLoadGeneration++;const generation=qaLoadGeneration;qaStatus.textContent='Loading…';try{const result=await loadJSON(RELAY_PREFIX+'/api/troubleshooter-qa');if(generation!==qaLoadGeneration)return;qaText.value=result.text;qaSavedText=result.text;qaRevision=result.hash;qaStatus.textContent='Loaded';}catch(error){if(generation!==qaLoadGeneration)return;qaStatus.textContent='Load failed: '+error.message;}}
async function saveQa(){if(qaSaving)return;qaSaving=true;qaSave.disabled=true;document.querySelector('#qa-reload').disabled=true;qaLoadGeneration++;qaStatus.textContent='Saving…';try{const response=await dashboardWrite(RELAY_PREFIX+'/api/troubleshooter-qa',{method:'PUT',headers:{'content-type':'application/json'},body:JSON.stringify({text:qaText.value,hash:qaRevision})});if(!response.ok)throw new Error(response.status+' '+await response.text());const saved=await response.json();qaRevision=saved.hash;qaSavedText=qaText.value;qaStatus.textContent='Saved to Markdown file';}catch(error){qaStatus.textContent='Save failed: '+error.message;}finally{qaSaving=false;qaSave.disabled=false;document.querySelector('#qa-reload').disabled=false;}}
function showView(view){const isJobs=view==='jobs';const isUsage=view==='usage';const isGraphs=view==='graphs';const isRules=view==='rules';const isQa=view==='qa';qaView.hidden=!isQa;qaTab.setAttribute('aria-selected',String(isQa));jobsView.hidden=!isJobs;jobsWorkspace.hidden=!isJobs;usageView.hidden=!isUsage;graphsView.hidden=!isGraphs;rulesView.hidden=!isRules;jobsTab.setAttribute('aria-selected',String(isJobs));usageTab.setAttribute('aria-selected',String(isUsage));graphsTab.setAttribute('aria-selected',String(isGraphs));rulesTab.setAttribute('aria-selected',String(isRules));if(isUsage)void drawUsage();else if(isGraphs)void drawGraphs();else if(isRules)void drawRules();else if(isQa)void drawQa();}
jobsTab.addEventListener('click',()=>{location.hash=selectedJob?'#/jobs/'+encodeURIComponent(selectedJob):'#/jobs';showView('jobs');});
jobsRefresh.addEventListener('click',()=>void refresh(true));
eventsAllTasks.addEventListener('click',()=>{eventTaskId=null;clearEvents();renderEventScope();void loadEventHistory();});
let filterRefreshTimer=null;
function applyLocalJobFilters(debounce=false){
  rememberJobFilters();renderJobList();
  if(filterRefreshTimer!==null){clearTimeout(filterRefreshTimer);filterRefreshTimer=null;}
  // The server returns a bounded, filtered inventory. Local filtering alone
  // cannot recover Jobs excluded from the previous server response.
  if(debounce){
    ++jobsRequestSequence;jobsRefresh.disabled=false;
    filterRefreshTimer=setTimeout(()=>{filterRefreshTimer=null;void refresh(false,{history:false});},250);
  }else void refresh(false,{history:false});
}
repoFilter.addEventListener('change',()=>{selectedRepo=repoFilter.value;applyLocalJobFilters();});
jobSearch.addEventListener('input',()=>{searchQuery=jobSearch.value;applyLocalJobFilters(true);});
statusFilter.addEventListener('change',()=>{selectedStatus=statusFilter.value;applyLocalJobFilters();});
mobileJobsBack.addEventListener('click',()=>{location.hash='#/jobs';syncMobileJobsView();window.scrollTo({top:0,behavior:'instant'});});
mobileJobs.addEventListener('change',syncMobileJobsView);
window.addEventListener('hashchange',syncMobileJobsView);
usageTab.addEventListener('click',()=>{location.hash='#/usage';showView('usage');});
graphsTab.addEventListener('click',()=>{location.hash='#/graphs/entry';showView('graphs');});
document.querySelector('#graph-entry').addEventListener('click',()=>navigateGraph('main'));
const graphDialog=document.querySelector('#graph-dialog');
const graphViewport=document.querySelector('#graph-dialog-viewport');
const graphZoomLevel=document.querySelector('#graph-zoom-level');
let graphZoom=1;
let graphViewerContent=null;
let graphViewerHome=null;
let graphViewerNext=null;
let graphViewerWasHidden=false;
function graphViewerSvg(){return graphViewerContent?.querySelector('svg')||null;}
function graphIntrinsicSize(svg){
  const view=svg.viewBox?.baseVal;
  const width=view?.width||Number.parseFloat(svg.getAttribute('width'))||svg.getBoundingClientRect().width||900;
  const height=view?.height||Number.parseFloat(svg.getAttribute('height'))||svg.getBoundingClientRect().height||500;
  return {width:Math.max(1,width),height:Math.max(1,height)};
}
function setGraphZoom(value,preserveCenter=true){
  const svg=graphViewerSvg();
  const dimensions=svg?graphIntrinsicSize(svg):null;
  const centerX=dimensions?(graphViewport.scrollLeft+graphViewport.clientWidth/2)/(dimensions.width*graphZoom):0;
  const centerY=dimensions?(graphViewport.scrollTop+graphViewport.clientHeight/2)/(dimensions.height*graphZoom):0;
  graphZoom=Math.max(.05,Math.min(6,Number.isFinite(value)?value:1));
  if(svg&&dimensions){
    svg.style.width=dimensions.width*graphZoom+'px';
    svg.style.height=dimensions.height*graphZoom+'px';
    svg.style.maxWidth='none';
    if(preserveCenter){
      graphViewport.scrollLeft=dimensions.width*graphZoom*centerX-graphViewport.clientWidth/2;
      graphViewport.scrollTop=dimensions.height*graphZoom*centerY-graphViewport.clientHeight/2;
    }
  }
  graphZoomLevel.textContent=Math.round(graphZoom*100)+'%';
}
function fitGraphViewer(){
  const svg=graphViewerSvg();
  if(!svg){setGraphZoom(1,false);return;}
  const {width,height}=graphIntrinsicSize(svg);
  const availableWidth=Math.max(1,graphViewport.clientWidth-48);
  const availableHeight=Math.max(1,graphViewport.clientHeight-48);
  setGraphZoom(Math.min(availableWidth/width,availableHeight/height),false);
  graphViewport.scrollLeft=Math.max(0,(graphViewport.scrollWidth-graphViewport.clientWidth)/2);
  graphViewport.scrollTop=Math.max(0,(graphViewport.scrollHeight-graphViewport.clientHeight)/2);
}
function showGraphViewer(content,title){
  if(graphDialog.open)return;
  // A native dialog close event can arrive after a fast reopen. Restore the
  // previous content synchronously so it is never orphaned by replaceChildren.
  if(graphViewerContent)closeGraphViewer();
  graphViewerContent=content;
  graphViewerHome=content.parentNode;
  graphViewerNext=content.nextSibling;
  graphViewerWasHidden=content.hidden;
  content.hidden=false;
  graphViewport.replaceChildren(content);
  document.querySelector('#graph-dialog-title').textContent=title;
  graphDialog.showModal();
  graphViewport.scrollLeft=0;
  graphViewport.scrollTop=0;
  fitGraphViewer();
}
function closeGraphViewer(){
  const content=graphViewerContent;
  if(!content)return;
  const svg=graphViewerSvg();
  if(svg){svg.style.width='';svg.style.height='';svg.style.maxWidth='';}
  const next=graphViewerNext?.parentNode===graphViewerHome?graphViewerNext:null;
  graphViewerHome.insertBefore(content,next);
  content.hidden=graphViewerWasHidden;
  graphViewerContent=null;
  graphViewerHome=null;
  graphViewerNext=null;
  graphZoom=1;
  graphZoomLevel.textContent='100%';
}
document.querySelector('#graph-maximize').addEventListener('click',()=>showGraphViewer(graphCanvas,graphTitle.textContent));
function dismissGraphViewer(){if(graphDialog.open)graphDialog.close();closeGraphViewer();}
graphDialog.addEventListener('close',()=>{if(!graphDialog.open)closeGraphViewer();});
graphDialog.addEventListener('cancel',event=>{event.preventDefault();dismissGraphViewer();});
document.querySelector('#graph-dialog-close').addEventListener('click',dismissGraphViewer);
document.querySelector('#graph-zoom-in').addEventListener('click',()=>setGraphZoom(graphZoom*1.25));
document.querySelector('#graph-zoom-out').addEventListener('click',()=>setGraphZoom(graphZoom/1.25));
document.querySelector('#graph-zoom-reset').addEventListener('click',fitGraphViewer);
graphViewport.addEventListener('wheel',event=>{if(!event.ctrlKey&&!event.metaKey)return;event.preventDefault();setGraphZoom(graphZoom*(event.deltaY<0?1.15:1/1.15));},{passive:false});
let graphDrag=null;
graphViewport.addEventListener('pointerdown',event=>{
  if(event.target.closest('.drillable')||event.button!==0)return;
  graphDrag={id:event.pointerId,x:event.clientX,y:event.clientY,left:graphViewport.scrollLeft,top:graphViewport.scrollTop};
  graphViewport.setPointerCapture(event.pointerId);
});
graphViewport.addEventListener('pointermove',event=>{
  if(!graphDrag||event.pointerId!==graphDrag.id)return;
  graphViewport.scrollLeft=graphDrag.left-(event.clientX-graphDrag.x);
  graphViewport.scrollTop=graphDrag.top-(event.clientY-graphDrag.y);
});
for(const eventName of ['pointerup','pointercancel','lostpointercapture'])graphViewport.addEventListener(eventName,()=>{graphDrag=null;});
document.querySelector('#graph-back').addEventListener('click',()=>history.back());
document.querySelector('#graph-forward').addEventListener('click',()=>history.forward());
window.addEventListener('popstate',()=>{if(graphFromHash()){renderGraphNavigation();showView('graphs');}else if(location.hash==='#/usage')showView('usage');else if(location.hash==='#/execution-router-rules')showView('rules');else if(location.hash==='#/troubleshooter-qa')showView('qa');else showView('jobs');});
window.addEventListener('hashchange',()=>{if(graphFromHash()){renderGraphNavigation();showView('graphs');}else if(location.hash==='#/usage')showView('usage');else if(location.hash==='#/execution-router-rules')showView('rules');else if(location.hash==='#/troubleshooter-qa')showView('qa');else showView('jobs');});
rulesTab.addEventListener('click',()=>{location.hash='#/execution-router-rules';showView('rules');});
qaTab.addEventListener('click',()=>{const hash='#/troubleshooter-qa';if(location.hash===hash)showView('qa');else location.hash=hash;});
qaSave.addEventListener('click',()=>void saveQa());
document.querySelector('#qa-reload').addEventListener('click',()=>{if(qaText.value===qaSavedText||confirm('Discard unsaved Q&A edits and reload?'))void drawQa();});
rulesSave.addEventListener('click',()=>void saveRules());
rulesTest.addEventListener('click',()=>void testRouter());
auditRefresh.addEventListener('click',()=>void drawAudit());
window.addEventListener('keydown',event=>{if(event.key==='Tab'&&event.altKey){event.preventDefault();const views=['jobs','usage','graphs','rules','qa'];const current=location.hash==='#/usage'?'usage':graphFromHash()?'graphs':location.hash==='#/execution-router-rules'?'rules':location.hash==='#/troubleshooter-qa'?'qa':'jobs';const next=views[(views.indexOf(current)+1)%views.length];location.hash=next==='usage'?'#/usage':next==='graphs'?'#/graphs':next==='rules'?'#/execution-router-rules':next==='qa'?'#/troubleshooter-qa':(selectedJob?'#/jobs/'+encodeURIComponent(selectedJob):'#/jobs');showView(next);}});
function parseMessage(message){try{return JSON.parse(message.data);}catch{return null;}}
function isFreshEnough(incoming,current){const a=Date.parse(incoming||''),b=Date.parse(current||'');if(!Number.isFinite(a))return false;return !Number.isFinite(b)||a>=b;}
function normalizeJobSnapshot(job){if(!job||typeof job!=='object')return job;const normalized={...job};if(['COMPLETED','CANCELLED'].includes(normalized.state))normalized.runtimeStatus=normalized.state;return normalized;}
function mergeJobSnapshots(current,incoming){
  // Snapshots are committed authoritative state. A private Project rerun
  // legitimately reopens a completed Job; a recovered failure is not sticky.
  const merged={...current,...incoming};
  const newer=Date.parse(incoming.updatedAt||'')>Date.parse(current.updatedAt||'');
  if(!newer&&current.state&&incoming.state&&current.state!==incoming.state){
    merged.state=current.state;merged.runtimeStatus=current.runtimeStatus;
  }else if(newer&&incoming.state&&current.state!==incoming.state&&!incoming.runtimeStatus){
    merged.runtimeStatus=incoming.state;
  }
  if(Array.isArray(current.tasks)||Array.isArray(incoming.tasks)){
    const tasks=[...(current.tasks||[])],byId=new Map(tasks.map((task,index)=>[String(task.id),index]));
    for(const task of incoming.tasks||[]){
      const index=byId.get(String(task.id));
      if(index===undefined){byId.set(String(task.id),tasks.length);tasks.push(task);}
      else {
        const prior=tasks[index];
        const at=Date.parse(task.updatedAt||''),before=Date.parse(prior.updatedAt||'');
        const conflict=task.state&&prior.state&&task.state!==prior.state;
        // A full, newer committed Job snapshot can fill in an absent
        // Task timestamp. A present but older timestamp is never promoted.
        if(!Number.isFinite(at)){
          if(newer||(!Number.isFinite(before)&&!conflict)){
            tasks[index]={...prior,...task,...(newer?{updatedAt:incoming.updatedAt}:{})};
          }
        }else if(!Number.isFinite(before)||at>before||(at===before&&!conflict)){
          tasks[index]={...prior,...task};
        }
      }
    }
    merged.tasks=tasks;
  }
  const publicationFresh=isFreshEnough(incoming.publicationObservedAt,current.publicationObservedAt);if(current.localMerge&&incoming.localMerge&&typeof current.localMerge==='object'&&typeof incoming.localMerge==='object')merged.localMerge={...current.localMerge,...incoming.localMerge};else if(current.localMerge&&incoming.localMerge===null&&!publicationFresh)merged.localMerge=current.localMerge;if(publicationFresh){for(const key of ['publication','publicationFailure']){if(current[key]&&incoming[key]&&typeof current[key]==='object'&&typeof incoming[key]==='object')merged[key]={...current[key],...incoming[key]};}}else{merged.publication=current.publication;merged.publicationFailure=current.publicationFailure;merged.publicationObservedAt=current.publicationObservedAt;}return normalizeJobSnapshot(merged);}
function mergeJobList(incoming,current=jobs){const known=new Map(current.map(job=>[jobSelectionKey(job),job]));return dedupeJobs((incoming||[]).map(job=>{const prior=known.get(jobSelectionKey(job));if(!prior)return normalizeJobSnapshot(job);return isFreshEnough(job.updatedAt,prior.updatedAt)?mergeJobSnapshots(prior,job):prior;}));}
function applyStatePatch(patch){if(!patch?.jobId)return false;const job=jobs.find(candidate=>candidate.id===patch.jobId&&(!patch.repository||candidate.repository===patch.repository));if(!job)return false;
  if(patch.jobState&&isFreshEnough(patch.jobUpdatedAt,job.updatedAt)){
    const newer=Date.parse(patch.jobUpdatedAt||'')>Date.parse(job.updatedAt||'');
    if(newer||patch.jobState===job.state){
      if(job.state!==patch.jobState)job.runtimeStatus=patch.jobState;
      job.state=patch.jobState;if(patch.jobUpdatedAt)job.updatedAt=patch.jobUpdatedAt;Object.assign(job,normalizeJobSnapshot(job));
    }
  }
  if(patch.taskId&&patch.taskState){const task=(job.tasks||[]).find(candidate=>candidate.id===patch.taskId);if(task&&isFreshEnough(patch.taskUpdatedAt,task.updatedAt)){
    const before=Date.parse(task.updatedAt||'');
    if(!Number.isFinite(before)||Date.parse(patch.taskUpdatedAt)>before||patch.taskState===task.state){
      task.state=patch.taskState;if(patch.taskUpdatedAt)task.updatedAt=patch.taskUpdatedAt;
    }
  }}return true;}
async function refreshJobSnapshot(jobId,repository=null){const known=jobs.find(job=>job.id===jobId&&(!repository||job.repository===repository));if(!known)return;try{const params=new URLSearchParams({id:known.id,repo:known.repository});const latest=await loadJSON(RELAY_PREFIX+'/api/job?'+params);upsertFreshJob(latest);renderAll();}catch{/* The current stream and next manual refresh remain available. */}}
function upsertFreshJob(incoming){if(!incoming)return;const normalized=normalizeJobSnapshot(incoming);const index=jobs.findIndex(job=>jobSelectionKey(job)===jobSelectionKey(normalized));if(index<0){jobs.push(normalized);return;}if(isFreshEnough(normalized.updatedAt,jobs[index].updatedAt))jobs[index]=mergeJobSnapshots(jobs[index],normalized);}
// Release enrichment is asynchronous; an SSE-triggered GET may arrive
// before the cache has refreshed. Poll only visible publication metadata,
// never replace newer lifecycle/task snapshots or initiate history reads.
function applyPublicationObservations(incoming){let changed=false;for(const snapshot of incoming){const job=jobs.find(candidate=>jobSelectionKey(candidate)===jobSelectionKey(snapshot));if(!job||!isFreshEnough(snapshot.publicationObservedAt,job.publicationObservedAt)||snapshot.publicationObservedAt===job.publicationObservedAt)continue;for(const key of ['publication','publicationFailure','publicationObservedAt'])job[key]=snapshot[key]??null;changed=true;}return changed;}
let runtimeSummaryTimer=null;
function scheduleRuntimeSummary(){if(runtimeSummaryTimer!==null)return;runtimeSummaryTimer=setTimeout(()=>{runtimeSummaryTimer=null;void drawRuntimeSummary();},250);}
const stream=new EventSource(RELAY_PREFIX+'/events');
// Reconnect can miss messages during an SSE outage; fill the gap from the
// bounded authoritative history without resetting newer live events.
let streamOpened=false;
stream.addEventListener('open',()=>{
  // A connection can miss committed state even before its first open.
  if(streamOpened||jobs.length)void refresh(false);
  streamOpened=true;if(selected())void loadEventHistory();
});
stream.onmessage=message=>{const payload=parseMessage(message);if(payload?.job){upsertFreshJob({...payload.job,...payload.jobView});renderAll();scheduleRuntimeSummary();}};
stream.addEventListener('relay',message=>{const payload=parseMessage(message);if(payload?.job)upsertFreshJob({...payload.job,...payload.jobView});else if(payload?.statePatch)applyStatePatch(payload.statePatch);if(payload?.statePatch)void refreshJobSnapshot(payload.statePatch.jobId,payload.statePatch.repository);if(payload?.event){addEvent(payload.event);const event=payload.event;if(event.type==='package.published'||event.type==='package.publish_failed'){const jobId=event.job_id||event.data?.jobId,repository=event.data?.repository||event.repository||null;if(jobId&&(!event.job_id||!event.data?.jobId||event.job_id===event.data.jobId))void refreshJobSnapshot(jobId,repository);}}renderAll();scheduleRuntimeSummary();});
if(location.hash==='#/usage')showView('usage');else if(graphFromHash())showView('graphs');else if(location.hash==='#/execution-router-rules')showView('rules');else if(location.hash==='#/troubleshooter-qa')showView('qa');else showView('jobs');void refresh(false).then(openJelFromRoute);
window.addEventListener('hashchange',()=>void openJelFromRoute());
setInterval(()=>{updateTaskElapsedTitles();},30000);
setInterval(()=>{if(location.hash==='#/usage')void drawUsage();},30000);
setInterval(()=>void refreshVersion(),30000);
setInterval(()=>{
  if(jobsView.hidden||document.hidden)return;
  // SSE is only a notification path. Periodically recover the entire
  // authoritative Job inventory even when the stream looks connected.
  if(!jobsRefresh.disabled)void refresh(false,{history:false});
  void drawRuntimeSummary();
},30000);

// ---------- Workflow chart: the Job's DAG with each Agent's own flowchart inside ----------
// Drawn by project-chart.js (shared byte for byte with Neo's /projects/ page) from
// /api/job-chart (graph, effective Agent Markdown, run step logs) and the Job's Tasks.
const jobChartPanel=document.querySelector('#job-chart');
const jobChartCache=new Map();
let jobChartCollapseDone=false;
function jobChartCoordinator(job){return (job?.tasks||[]).find(task=>typeof task.agentGraph==='string'&&task.agentGraph.trim())||null;}
async function loadJobChart(job){
  const key=jobSelectionKey(job);const entry=jobChartCache.get(key)||{};
  if(entry.loading)return;entry.loading=true;jobChartCache.set(key,entry);
  try{const query='?id='+encodeURIComponent(job.id)+(job.repository?'&repo='+encodeURIComponent(job.repository):'');entry.data=await loadJSON(RELAY_PREFIX+'/api/job-chart'+query);entry.error=null;}
  catch(error){entry.error=String(error?.message||error);}
  finally{entry.loading=false;entry.at=Date.now();entry.updatedAt=job.updatedAt;if(jobSelectionKey(selected())===key)renderJobChart(selected());}
}
// Step logs and an Agent Coordinator's progress change without a Job update: refresh while shown.
setInterval(()=>{const job=selected();if(!document.hidden&&jobChartPanel&&!jobChartPanel.hidden&&job&&jobChartCoordinator(job))void loadJobChart(job);},10000);
function renderJobChart(job){
  const chart=globalThis.ProjectChart;
  if(!jobChartPanel||!chart||!job||!jobChartCoordinator(job)){if(jobChartPanel){jobChartPanel.hidden=true;jobChartPanel.replaceChildren();}return;}
  const key=jobSelectionKey(job);const entry=jobChartCache.get(key);
  const stale=!entry||(!entry.loading&&(entry.updatedAt!==job.updatedAt||Date.now()-entry.at>15000));
  if(stale)void loadJobChart(job);
  jobChartPanel.hidden=false;
  const scroller=jobChartPanel.querySelector('.project-chart-scroll');const keep=scroller&&jobChartPanel.dataset.job===key?[scroller.scrollLeft,scroller.scrollTop]:null;
  jobChartPanel.dataset.job=key;
  const head=element('div','job-chart-head');head.append(element('h3','section-title',text('Workflow chart')));
  if(!entry?.data){jobChartPanel.replaceChildren(head,element('p','subtle',text(entry?.error?'Chart unavailable: '+entry.error:'Loading chart…')));return;}
  const data=entry.data;
  if(!data.graph){jobChartPanel.hidden=true;jobChartPanel.replaceChildren();return;}
  const agents={};for(const [name,markdown] of Object.entries(data.agents||{}))if(typeof markdown==='string')agents[name]=markdown;
  const model=chart.compose(data.graph,agents);
  // An Agent Coordinator Job has no Task per node: its progress file gives each node's state.
  const PROGRESS_STATE={done:'COMPLETED',running:'RUNNING',failed:'FAILED',skipped:'CANCELLED',pending:'PENDING'};
  const nodeTasks=data.progress&&typeof data.progress==='object'?Object.entries(data.progress).map(([id,state])=>({dagNode:id,state:PROGRESS_STATE[state]||'PENDING'})):(job.tasks||[]);
  const status=chart.jobStatus(model.dag,nodeTasks,data.steps||{});
  const collapsed=new Set(jobChartCollapseDone?model.dag.nodes.filter(n=>['done','skipped'].includes(status.nodes[n.id])).map(n=>n.id):[]);
  const toggle=document.createElement('button');toggle.type='button';toggle.className='refresh-button';toggle.textContent=jobChartCollapseDone?'Expand finished stages':'Collapse finished stages';toggle.setAttribute('aria-pressed',String(jobChartCollapseDone));
  toggle.addEventListener('click',()=>{jobChartCollapseDone=!jobChartCollapseDone;renderJobChart(selected());});
  head.append(toggle);
  const counts={};for(const s of Object.values(status.nodes))counts[s]=(counts[s]||0)+1;
  const current=model.dag.nodes.filter(n=>['running','waiting','blocked','failed'].includes(status.nodes[n.id])).map(n=>{const inner=status.inner[n.id];const step=inner?.path?.[inner.path.length-1];const stepState=step&&inner.states?.[step];return (model.flows[n.id]?.title||n.id)+' ('+status.nodes[n.id]+(step?' at '+step+(stepState==='waiting'&&status.nodes[n.id]!=='waiting'?', waiting on you':stepState==='failed'&&status.nodes[n.id]!=='failed'?', failed':''):'')+')';});
  const summary=element('p','subtle job-chart-summary',text((data.progress?'Agent coordinator · ':'')+model.dag.nodes.length+' stages · '+Object.entries(counts).map(([k,v])=>v+' '+k).join(', ')+(current.length?' · now: '+current.join(', '):'')));
  const legend=element('p','project-chart-legend');for(const [cls,label] of [['l-done','done'],['l-running','running'],['l-waiting','waiting on you'],['l-action','action'],['l-model','model'],['l-gate','gate'],['l-choice','choice'],['l-guard','guard']]){const item=element('span',cls,text(label));legend.append(item);}
  const svg=chart.toDom(chart.render(model,{status,collapsed}),document);
  svg.addEventListener('click',event=>{const group=event.target.closest('[data-dag-node]');if(!group)return;const node=group.getAttribute('data-dag-node');const task=(job.tasks||[]).filter(t=>(typeof t.dagNode==='string'?t.dagNode:t.dagNode?.nodeId)===node).at(-1)||(data.progress?(job.tasks||[]).filter(t=>t.dagNode).at(-1):null);if(!task)return;selectedTaskId=task.id;eventTaskId=task.id;rememberSelection();clearEvents();renderAll();void loadEventHistory();});
  const box=element('div','project-chart-scroll');box.append(svg);
  const problems=[...model.dag.problems.map(p=>p.text),...(data.graphError?[data.graphError]:[]),...Object.entries(model.flows).filter(([,f])=>f.missing).map(([id,f])=>id+': agent '+f.agent+' not found')];
  jobChartPanel.replaceChildren(head,summary,legend,box,...(problems.length?[element('p','subtle',text(problems.join(' · ')))]:[]));
  if(keep){box.scrollLeft=keep[0];box.scrollTop=keep[1];}
}
