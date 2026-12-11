#!/usr/bin/env node
// One-time consolidation of legacy Relay configuration into ~/.agents-relay.
// Never print credentials; preserve backwards compatibility for older clients.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {pathToFileURL} from 'node:url';

const secrets=['github-app.env','github-app.json','github-app.pem'];

function secureDirectory(dir) {
  fs.mkdirSync(dir,{recursive:true,mode:0o700});
  if (fs.lstatSync(dir).isSymbolicLink()) throw Error('Refusing symlinked configuration directory');
  fs.chmodSync(dir,0o700);
}

function migrateSecret(source,destination) {
  const existing=fs.existsSync(source)||fs.lstatSync(source,{throwIfNoEntry:false});
  if (!existing) return 'absent';
  const stat=fs.lstatSync(source);
  if (stat.isSymbolicLink()) {
    if (fs.realpathSync(source)!==fs.realpathSync(destination)) throw Error('Conflicting legacy link: '+path.basename(source));
    return 'linked';
  }
  if(!stat.isFile() || (stat.mode&0o077)!==0) throw Error('Legacy credential is not private: '+path.basename(source));
  const target=fs.lstatSync(destination,{throwIfNoEntry:false});
  if (target) {
    if (!target.isFile() || (target.mode&0o077)!==0 ||
        !fs.readFileSync(source).equals(fs.readFileSync(destination)))
      throw Error('Conflicting destination credential: '+path.basename(source));
    fs.rmSync(source);
  } else {
    fs.renameSync(source,destination);
    fs.chmodSync(destination,0o600);
  }
  fs.symlinkSync(destination,source);
  return 'moved';
}

export function migrateRelayConfiguration(home=os.homedir()) {
  const root=path.join(home,'.agents-relay');
  const legacy=path.join(home,'.config/agents-relay');
  secureDirectory(root);
  const result={root,credentials:{},legacyDecision:'absent'};
  if (!fs.existsSync(legacy)) return result;
  if (!fs.lstatSync(legacy).isDirectory()) throw Error('Legacy configuration root is not a directory');
  const secretDir=path.join(root,'secrets');
  secureDirectory(secretDir);
  for(const name of secrets){
    result.credentials[name]=migrateSecret(path.join(legacy,name),path.join(secretDir,name));
  }
  const oldDecision=path.join(legacy,'neo-managed-decision.json');
  const old=fs.lstatSync(oldDecision,{throwIfNoEntry:false});
  if(old){
    if (!old.isFile() || (old.mode&0o077)!==0)throw Error('Unsafe legacy Decision configuration');
    const destination=path.join(root,'managed-decision.json');
    if(fs.existsSync(destination)){
      const archive=path.join(root,'backups','config-migration');
      secureDirectory(archive);
      const oldArchive=path.join(archive,'neo-managed-decision.json');
      const previous=fs.lstatSync(oldArchive,{throwIfNoEntry:false});
      if(previous){
        if(!previous.isFile()||!fs.readFileSync(oldArchive).equals(fs.readFileSync(oldDecision)))
          throw Error('Conflicting archived Decision config');
        fs.rmSync(oldDecision);
      }else fs.renameSync(oldDecision,oldArchive);
      result.legacyDecision='archived';
    }else{
      fs.renameSync(oldDecision,destination);
      fs.chmodSync(destination,0o600);
      result.legacyDecision='moved';
    }
  }
  return result;
}
if(process.argv[1]&&import.meta.url===pathToFileURL(fs.realpathSync(process.argv[1])).href){
  try{console.log(JSON.stringify(migrateRelayConfiguration(),null,2))}
  catch(error){console.error(error.message);process.exitCode=1}
}
