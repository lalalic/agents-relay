import test from 'node:test';
import assert from 'node:assert/strict';
import {nativeAsset,sha256,ensureNativeRelay} from './install-native.mjs';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

test('verify universal notarized distribution pin',()=>{
  const intel=nativeAsset('darwin','x64'),arm=nativeAsset('darwin','arm64');
  assert.equal(intel.sha256,'b98579d7d05d218b8ff5bad6d54332b50ff30aa01a122e71881aae882fed64d6');
  assert.equal(arm.sha256,intel.sha256);
  assert.equal(intel.file,'agents-relay-v2.0.288-macos-universal.dmg');
  assert.ok(intel.url.endsWith(intel.file));
  assert.throws(()=>nativeAsset('win32','x64'),/Unsupported/);
});
test('digest mismatch fails integrity proof',()=>{
  assert.equal(sha256(Buffer.from('abc')),'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad');
  assert.notEqual(sha256(Buffer.from('abd')),'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad');
});
test('unknown launcher preserved before any download',()=>{
  const home=fs.mkdtempSync(path.join(os.tmpdir(),'relay-native-test-'));
  try{
    fs.mkdirSync(path.join(home,'.local/bin'),{recursive:true});
    fs.writeFileSync(path.join(home,'.local/bin/agents-relayd'),'personal binary');
    assert.throws(()=>ensureNativeRelay({home,env:{PATH:'/usr/bin:/bin'},platform:'darwin',arch:'x64'}),/Custom agents-relayd launcher/);
    assert.equal(fs.readFileSync(path.join(home,'.local/bin/agents-relayd'),'utf8'),'personal binary');
  }finally{fs.rmSync(home,{recursive:true,force:true});}
});
