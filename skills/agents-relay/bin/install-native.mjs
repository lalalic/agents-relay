#!/usr/bin/env node
/** Independently owned, Apple-notarized Relay native distribution. */
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const version = 'v2.0.288';
const universalDigest = 'b98579d7d05d218b8ff5bad6d54332b50ff30aa01a122e71881aae882fed64d6';
export function nativeAsset(platform=process.platform, arch=process.arch) {
  if (platform!=='darwin' || !['x64','arm64'].includes(arch)) {
    throw new Error(`Unsupported Relay native target ${platform}/${arch}`);
  }
  const file=`agents-relay-${version}-macos-universal.dmg`;
  return {file,sha256:universalDigest,
    url:`https://github.com/lalalic/agents-relay/releases/download/${version}/${file}`};
}
export function sha256(buffer) {return createHash('sha256').update(buffer).digest('hex');}
function run(bin,args,opts={}) {
  const result=spawnSync(bin,args,{encoding:'utf8',timeout:110000,...opts});
  if(result.error || result.status!==0) throw new Error(`${path.basename(bin)} failed: ${(result.stderr||result.error?.message||'').slice(0,250)}`);
  return result.stdout;
}
function isValid(bin) {
  if(!bin || !fs.existsSync(bin))return false;
  try{return fs.statSync(bin).isFile()&&spawnSync(bin,['--help'],{timeout:10000,stdio:'ignore'}).status===0;}
  catch{return false;}
}
function which(bin,env=process.env) {
  const found=spawnSync('/usr/bin/which',[bin],{encoding:'utf8',env,timeout:3000});
  return found.status===0?found.stdout.trim():null;
}
function exists(file){try{fs.lstatSync(file);return true;}catch{return false;}}

/** Download once to a user-local versioned prefix; never replace custom launchers. */
export function ensureNativeRelay({home=os.homedir(),env=process.env,platform=process.platform,arch=process.arch}={}) {
  const daemonExisting=which('agents-relayd',env), cliExisting=which('agents-relay',env);
  const versions=path.join(home,'.local/share/agents-relay/native');
  const target=path.join(versions,`${version}-macos-universal`);
  const validOld=isValid(daemonExisting)&&isValid(cliExisting);
  const expectedPrefix=target+path.sep;
  const existingInCurrent=validOld && [daemonExisting,cliExisting].every(p=>
    fs.realpathSync(p).startsWith(expectedPrefix));
  if(existingInCurrent) return {daemon:daemonExisting,cli:cliExisting,reused:true};
  const external=validOld && [daemonExisting,cliExisting].every(p=>
    !fs.realpathSync(p).startsWith(versions+path.sep));
  if(external) return {daemon:daemonExisting,cli:cliExisting,reused:true};
  const asset=nativeAsset(platform,arch);
  const binDir=path.join(home,'.local/bin');
  for(const name of ['agents-relay','agents-relayd']) {
    const launcher=path.join(binDir,name);
    if(!exists(launcher))continue;
    const stat=fs.lstatSync(launcher);
    if(!stat.isSymbolicLink())throw new Error(`Custom ${name} launcher exists; preserving ${launcher}`);
    const resolved=path.resolve(binDir,fs.readlinkSync(launcher));
    if(!resolved.startsWith(versions+path.sep))throw new Error(`Custom ${name} launcher exists; preserving ${launcher}`);
  }
  const daemon=path.join(target,'bin/agents-relayd-rust'),cli=path.join(target,'bin/agents-relay-rust');
  fs.mkdirSync(versions,{recursive:true,mode:0o700});
  if(!isValid(daemon)||!isValid(cli)){
    const stage=fs.mkdtempSync(path.join(versions,'.relay-stage-'));
    const mount=path.join(stage,'mount');
    let mounted=false;
    try{
      const file=path.join(stage,asset.file);
      run('/usr/bin/curl',['--fail','--location','--silent','--show-error','--retry','2','--max-time','90',asset.url,'--output',file]);
      if(sha256(fs.readFileSync(file))!==asset.sha256)throw new Error('Relay native release SHA256 mismatch');
      fs.mkdirSync(mount);
      run('/usr/bin/hdiutil',['attach',file,'-mountpoint',mount,'-readonly','-nobrowse','-quiet']);
      mounted=true;
      const output=path.join(stage,'package');
      fs.mkdirSync(output);
      for(const directory of ['agents','workflow','skills','dashboard']) {
        if(!fs.statSync(path.join(mount,directory)).isDirectory())throw new Error(`Relay asset directory ${directory} missing`);
        fs.cpSync(path.join(mount,directory),path.join(output,directory),{recursive:true});
      }
      fs.mkdirSync(path.join(output,'bin'));
      for(const name of ['agents-relay-rust','agents-relayd-rust']){
        const origin=path.join(mount,'bin',name),destination=path.join(output,'bin',name);
        if(!fs.statSync(origin).isFile())throw new Error('Relay native release contains non-regular binary');
        run('/usr/bin/codesign',['--verify','--strict',origin]);
        fs.copyFileSync(origin,destination);
        fs.chmodSync(destination,0o755);
        if(!isValid(destination))throw new Error(`Relay ${name} cannot execute on this Mac`);
      }
      const resources=path.join(output,'skills/agents-relay');
      if(!fs.statSync(path.join(resources,'contracts')).isDirectory()||
         !fs.statSync(path.join(resources,'agents')).isDirectory())throw new Error('Relay contracts/agents missing');
      run('/usr/bin/hdiutil',['detach',mount,'-quiet']);
      mounted=false;
      if(fs.existsSync(target))fs.rmSync(target,{recursive:true,force:true});
      fs.renameSync(output,target);
    }finally{
      if(mounted){try{run('/usr/bin/hdiutil',['detach',mount,'-force','-quiet']);}catch{}}
      fs.rmSync(stage,{recursive:true,force:true});
    }
  }
  fs.mkdirSync(binDir,{recursive:true});
  for(const name of ['agents-relay','agents-relayd']){
    const launcher=path.join(binDir,name),binary=path.join(target,'bin',name==='agents-relay'?'agents-relay-rust':'agents-relayd-rust');
    const pending=path.join(binDir,`.${name}-${process.pid}-${Math.random().toString(16).slice(2)}`);
    try{fs.symlinkSync(binary,pending);fs.renameSync(pending,launcher);}
    finally{if(exists(pending))fs.unlinkSync(pending);}
  }
  return {daemon:path.join(binDir,'agents-relayd'),cli:path.join(binDir,'agents-relay'),reused:false};
}
if(process.argv[1]&&path.resolve(process.argv[1])===path.resolve(new URL(import.meta.url).pathname)){
  try{process.stdout.write(`${JSON.stringify(ensureNativeRelay())}\n`);}
  catch(error){console.error(error.message);process.exitCode=1;}
}
