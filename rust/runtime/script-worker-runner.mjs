// Trusted native Rust Script Worker subprocess bridge. This is a Worker,
// NOT a second Relay daemon or workflow authority. Rust owns the process
// group, leases, Graph events and SQLite terminal state.
import {pathToFileURL} from 'node:url';
import {spawn} from 'node:child_process';
import {isAbsolute} from 'node:path';
import {createSocket} from 'node:dgram';
import {randomBytes} from 'node:crypto';

const abort = new AbortController();
process.on('SIGTERM', () => abort.abort(Error('Script Worker cancelled')));
process.on('SIGINT', () => abort.abort(Error('Script Worker interrupted')));
const result = async () => {
  let raw = '';
  for await (const part of process.stdin) {
    raw += part.toString('utf8');
    if (raw.length > 8*1024*1024) throw Error('Script input exceeded 8MB');
  }
  const request = JSON.parse(raw);
  if (!request || typeof request !== 'object' || !isAbsolute(request.script)
      || !request.input || typeof request.input !== 'object'
      || Array.isArray(request.input)) throw Error('Invalid trusted Script Worker request');
  // Top-level module logs also remain outside the stdout JSON protocol.
  console.log = (...values) => console.error(...values);
  const module = await import(pathToFileURL(request.script).href);
  if (typeof module.run !== 'function') throw Error('Agent Shortcut must export run(context)');
  // Only explicit progress records are forwarded; diagnostic logs are not heartbeats.
  const progress = data => {
    if (abort.signal.aborted) return;
    if (!data || typeof data.phase !== 'string' || !data.phase.trim()
        || typeof data.message !== 'string' || !data.message.trim()) return;
    const {phase,message,completed,total} = data;
    const frame = {phase,message};
    if (completed !== undefined || total !== undefined) {
      if (!Number.isSafeInteger(completed) || !Number.isSafeInteger(total)
          || completed < 0 || total <= 0 || completed > total) return;
      Object.assign(frame,{completed,total});
    }
    if (Buffer.byteLength(JSON.stringify(frame)) > 4096 || process.stdout.writableNeedDrain) return;
    process.stdout.write(JSON.stringify({progress:frame})+'\n');
  };
  // Private, execution-local callback endpoint. A command invokes the argv
  // template once per milestone; no child progress stdout/stderr is captured.
  const token = randomBytes(24).toString('hex');
  const receiver = createSocket('udp4');
  receiver.on('message', bytes => {
    if (bytes.length > 4608) return;
    try {
      const {key,phase,message,completed,total} = JSON.parse(bytes.toString('utf8'));
      if (key !== token) return;
      const data = {phase,message};
      if ((completed === '') !== (total === '')) return;
      if (completed !== '' && total !== '') Object.assign(data,{completed:Number(completed),total:Number(total)});
      progress(data);
    } catch {}
  });
  await new Promise((resolve,reject) => {
    receiver.once('error',reject);
    receiver.bind(0,'127.0.0.1',resolve);
  });
  receiver.on('error',() => {});
  receiver.unref();
  const callback = `const [port,key,phase,message,completed,total]=process.argv.slice(1);
    const s=require('node:dgram').createSocket('udp4');
    s.on('error',()=>s.close());
    s.send(JSON.stringify({key,phase,message,completed,total}),Number(port),'127.0.0.1',()=>s.close());`;
  const progressCommand = JSON.stringify([process.execPath,'-e',callback,
    String(receiver.address().port),token,'{phase}','{message}','{completed}','{total}']);
  const runCommand = async (argv, cwd) => {
    if (!Array.isArray(argv) || argv.length === 0
        || argv.some(value => typeof value !== 'string' || value.length === 0)
        || typeof cwd !== 'string' || !isAbsolute(cwd)) {
      throw Error('Script command requires an argv vector and an absolute cwd');
    }
    if (abort.signal.aborted) throw abort.signal.reason;
    const child = spawn(argv[0], argv.slice(1), {cwd, stdio:['ignore','pipe','pipe'],signal:abort.signal});
    const chunks = [];
    let size = 0, tail = Buffer.alloc(0), overflow = false;
    child.stdout.on('data', value => {
      size += value.length;
      if (size <= 1024*1024) chunks.push(value);
      else { overflow = true; child.kill('SIGTERM'); }
    });
    // A verbose stderr stream is not a result. Keep only a bounded tail.
    child.stderr.on('data', value => {
      tail = value.length >= 8192 ? Buffer.from(value.subarray(-8192)) :
        Buffer.concat([tail,value]).subarray(-8192);
    });
    const code = await new Promise((resolve, reject) => {
      child.once('error', reject);
      child.once('close', (status, signal) => resolve(signal ? -1 : (status ?? -1)));
    });
    if (overflow) throw Error('Script command stdout exceeded 1MB');
    const stdout = Buffer.concat(chunks).toString('utf8');
    const stderr = code === 0 ? '' : tail.toString('utf8');
    const lines = (stderr || (code !== 0 ? stdout.slice(-8192) : '')).split(/[\r\n]+/)
      .map(line=>line.replace(/\x1b\[[0-?]*[ -/]*[@-~]/g,'').trim()).filter(Boolean);
    const error = code === 0 ? undefined : (lines.findLast(line=>/^(?:[A-Za-z]*Error)[: ]+\S/i.test(line))
      || lines.findLast(line=>!/^at\s/.test(line)) || `exit code ${code}`).slice(0,600);
    return {stdout,stderr,code,error};
  };
  let output;
  try { output = await module.run({input:request.input,signal:abort.signal,runCommand,progress,progressCommand}); }
  finally { receiver.close(); }
  if (abort.signal.aborted) throw abort.signal.reason;
  if (output === undefined) throw Error('Script Worker returned undefined');
  return {ok:true,result:output};
};
try {
  process.stdout.write(JSON.stringify(await result())+'\n');
} catch (error) {
  process.stdout.write(JSON.stringify({ok:false,error:(error instanceof Error?error.message:String(error)).replace(/\s+/g," ").slice(0,800)})+'\n');
  process.exitCode=1;
}
