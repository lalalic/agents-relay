// Trusted native Rust Script Worker subprocess bridge. This is a Worker,
// NOT a second Relay daemon or workflow authority. Rust owns the process
// group, leases, Graph events and SQLite terminal state.
import {pathToFileURL} from 'node:url';
import {spawn} from 'node:child_process';
import {isAbsolute} from 'node:path';
import {StringDecoder} from 'node:string_decoder';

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
    if (Buffer.byteLength(JSON.stringify(frame)) > 4096) return;
    process.stdout.write(JSON.stringify({progress:frame})+'\n');
  };
  const runCommand = async (argv, cwd, {onProgress} = {}) => {
    if (!Array.isArray(argv) || argv.length === 0
        || argv.some(value => typeof value !== 'string' || value.length === 0)
        || typeof cwd !== 'string' || !isAbsolute(cwd)) {
      throw Error('Script command requires an argv vector and an absolute cwd');
    }
    if (abort.signal.aborted) throw abort.signal.reason;
    const child = spawn(argv[0], argv.slice(1), {cwd, stdio:['ignore','pipe','pipe'],signal:abort.signal});
    const chunks = [[], []];
    const sizes = [0, 0];
    const decoder = new StringDecoder('utf8');
    let pending = '', oversized = false;
    const readProgress = chunk => {
      for (const part of chunk.split(/(?<=\n)/)) {
        if (!oversized) {
          pending += part;
          if (pending.length > 8192) { pending = ''; oversized = true; }
        }
        if (!part.endsWith('\n')) continue;
        if (!oversized) {
          let record;
          try { record = JSON.parse(pending); } catch {}
          if (record?.type === 'progress') onProgress(record);
        }
        pending = ''; oversized = false;
      }
    };
    for (const [i, stream] of [child.stdout, child.stderr].entries()) {
      stream.on('data', value => {
        if (i === 1 && typeof onProgress === 'function') readProgress(decoder.write(value));
        sizes[i] += value.length;
        if (sizes[i] <= 1024*1024) chunks[i].push(value);
        else child.kill('SIGTERM');
      });
    }
    const code = await new Promise((resolve, reject) => {
      child.once('error', reject);
      child.once('close', (status, signal) => resolve(signal ? -1 : (status ?? -1)));
    });
    return {stdout:Buffer.concat(chunks[0]).toString('utf8'),
      stderr:Buffer.concat(chunks[1]).toString('utf8'),code};
  };
  const output = await module.run({input:request.input,signal:abort.signal,runCommand,progress});
  if (abort.signal.aborted) throw abort.signal.reason;
  if (output === undefined) throw Error('Script Worker returned undefined');
  return {ok:true,result:output};
};
try {
  process.stdout.write(JSON.stringify(await result())+'\n');
} catch (error) {
  process.stdout.write(JSON.stringify({ok:false,error:error instanceof Error?error.message:String(error)})+'\n');
  process.exitCode=1;
}
