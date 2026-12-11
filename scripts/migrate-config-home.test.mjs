import {test} from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {migrateRelayConfiguration} from './migrate-config-home.mjs';

function fixture(callback){
  const home=fs.mkdtempSync(path.join(os.tmpdir(),'relay-config-migrate-'));
  try{return callback(home)}finally{fs.rmSync(home,{recursive:true,force:true})}
}
const secretFiles=['github-app.env','github-app.json','github-app.pem'];
test('consolidates secrets, archives stale decision, preserves compatibility links, idempotent',()=>{
 fixture(home=>{
  const old=path.join(home,'.config/agents-relay');
  const root=path.join(home,'.agents-relay');
  fs.mkdirSync(old,{recursive:true,mode:0o700});
  fs.mkdirSync(root,{recursive:true});
  for(const file of secretFiles)fs.writeFileSync(path.join(old,file),'dummy-'+file,{mode:0o600});
  fs.writeFileSync(path.join(old,'neo-managed-decision.json'),'{"tokenFile":"old"}',{mode:0o600});
  fs.writeFileSync(path.join(root,'managed-decision.json'),'{"tokenFile":"new"}',{mode:0o600});
  const result=migrateRelayConfiguration(home);
  assert.equal(result.legacyDecision,'archived');
  for(const file of secretFiles){
   const dest=path.join(root,'secrets',file);
   assert.equal(fs.readFileSync(dest,'utf8'),'dummy-'+file);
   assert.equal(fs.realpathSync(path.join(old,file)),fs.realpathSync(dest));
   assert.equal(fs.statSync(dest).mode&0o777,0o600);
  }
  assert.equal(fs.statSync(path.join(root,'secrets')).mode&0o777,0o700);
  assert.equal(fs.readFileSync(path.join(root,'managed-decision.json'),'utf8'),'{"tokenFile":"new"}');
  assert.equal(fs.readFileSync(path.join(root,'backups/config-migration/neo-managed-decision.json'),'utf8'),'{"tokenFile":"old"}');
  assert.equal(migrateRelayConfiguration(home).legacyDecision,'absent');
 });
});
test('refuses conflicts without overwriting credentials',()=>{
 fixture(home=>{
  const old=path.join(home,'.config/agents-relay');
  const root=path.join(home,'.agents-relay/secrets');
  fs.mkdirSync(old,{recursive:true,mode:0o700});
  fs.mkdirSync(root,{recursive:true,mode:0o700});
  fs.writeFileSync(path.join(old,'github-app.pem'),'old',{mode:0o600});
  fs.writeFileSync(path.join(root,'github-app.pem'),'new',{mode:0o600});
  assert.throws(()=>migrateRelayConfiguration(home),/Conflicting destination credential/);
  assert.equal(fs.readFileSync(path.join(old,'github-app.pem'),'utf8'),'old');
 });
});
test('rejects overexposed credential',()=>{
 fixture(home=>{
  const old=path.join(home,'.config/agents-relay');
  fs.mkdirSync(old,{recursive:true,mode:0o700});
  fs.writeFileSync(path.join(old,'github-app.pem'),'unsafe',{mode:0o644});
  assert.throws(()=>migrateRelayConfiguration(home),/not private/);
 });
});
