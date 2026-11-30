//! Genuine trusted JS Shortcut module invoked as an owned process group from
//! Rust, not a Node daemon. All fixtures live under caller-owned temp roots.
use agents_relay_rust2::native_script_worker::{invoke_trusted_script,invoke_trusted_script_with_progress};
use serde_json::json;
use std::{env,fs,path::{Path,PathBuf},sync::{Arc,atomic::{AtomicBool,Ordering}},thread,time::{Duration,SystemTime,UNIX_EPOCH}};
fn node()->PathBuf {
    let path=env::var("AGENTS_RELAY_SCRIPT_NODE")
        .expect("Set AGENTS_RELAY_SCRIPT_NODE to an absolute test-owned Node interpreter");
    let path=PathBuf::from(path);
    assert!(path.is_absolute()&&path.is_file());path
}
fn fixture(script:&str)->(PathBuf,PathBuf){
    let root=env::temp_dir().join(format!("native-script-worker-{}-{}",std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    let dir=root.join("agents/.shortcut");fs::create_dir_all(&dir).unwrap();
    let file=dir.join("fixture.agent.mjs");fs::write(&file,script).unwrap();
    (root,file)
}
#[test]
fn executes_trusted_js_shortcut_and_receives_single_json_output(){
    let (root,script)=fixture(r#"export async function run({input,runCommand}) {
        console.log('do not pollute stdout');
        return {status:'COMPLETED',output:{message:input.message,execution:input.executionId},artifacts:{}};
    }"#);
    let cancelled=AtomicBool::new(false);
    let value=invoke_trusted_script(&node(),&script,
        &json!({"message":"hello", "executionId":"run-2"}),&cancelled).unwrap();
    assert_eq!(value["output"],json!({"message":"hello","execution":"run-2"}));
    assert_eq!(value["status"],"COMPLETED");
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn reports_untrusted_module_failures_and_rejects_nonabsolute_paths(){
    let (root,script)=fixture("export const notRun = () => 'bad';\n");
    let cancelled=AtomicBool::new(false);
    let err=invoke_trusted_script(&node(),&script,&json!({}),&cancelled).unwrap_err();
    assert!(err.contains("Agent Shortcut must export run(context)"),"{err}");
    assert!(invoke_trusted_script(Path::new("node"),&script,&json!({}),&cancelled)
        .unwrap_err().contains("absolute interpreter"));
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn script_runs_until_process_exits_without_a_time_limit(){
    let (root,script)=fixture(r#"export async function run({input}) {
        await new Promise(resolve => setTimeout(resolve,300));
        return {status:'COMPLETED',output:{duration:input.expected},artifacts:{}};
    }"#);
    let cancelled=AtomicBool::new(false);
    let result=invoke_trusted_script(&node(),&script,
        &json!({"expected":"process-lived"}),&cancelled).unwrap();
    assert_eq!(result["output"]["duration"],"process-lived");
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn script_cancellation_has_no_delayed_effect(){
    let (root,script)=fixture(r#"import {writeFile} from 'node:fs/promises';
        export async function run({input}) {
            await new Promise(resolve => setTimeout(resolve,1200));
            await writeFile(input.late, 'should-not-exist');
            return {status:'COMPLETED',output:{},artifacts:{}};
        }"#);
    let late=root.join("cancelled-output.txt");
    let cancelled=Arc::new(AtomicBool::new(false));
    let marker=Arc::clone(&cancelled);
    thread::spawn(move||{thread::sleep(Duration::from_millis(50));marker.store(true,Ordering::Release);});
    let err=invoke_trusted_script(&node(),&script,&json!({"late":late}),&cancelled).unwrap_err();
    assert!(err.contains("cancelled"),"{err}");
    thread::sleep(Duration::from_millis(260));
    assert!(!late.exists(),"Owned subprocess kept executing after cancellation");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn script_progress_and_chunked_cli_progress_arrive_before_result(){
    let (root,script)=fixture(r#"import {existsSync} from 'node:fs';
        export async function run({input,progress,runCommand}) {
            progress({phase:'prepare',message:'Preparing'});
            progress({phase:'prepare',message:'Preparing'});
            progress({phase:'invalid',message:'Invalid count',completed:2,total:1});
            const command=await runCommand([process.execPath,'-e',
                String.raw`process.stderr.write('ordinary log\n');process.stderr.write('{"type":"progress","phase":"render",');setTimeout(()=>process.stderr.write('"message":"渲染","completed":1,"total":2}\n'),60)`],
                input.root,{onProgress:progress});
            if(command.code!==0 || !command.stderr.includes('ordinary log'))throw Error('command failed');
            for(let n=0;n<100&&!existsSync(input.release);n++)await new Promise(r=>setTimeout(r,50));
            if(!existsSync(input.release))throw Error('progress not delivered live');
            return {status:'COMPLETED',output:{},artifacts:{}};
        }"#);
    let release=root.join("release");
    let mut seen=Vec::new();
    let result=invoke_trusted_script_with_progress(&node(),&script,
        &json!({"root":root,"release":release}),&AtomicBool::new(false),|_|Ok(()),|data|{
            seen.push(data.clone());
            if seen.len()==2 {fs::write(&release,"live").unwrap();}
            Ok(())
        }).unwrap();
    assert_eq!(result["status"],"COMPLETED");
    assert_eq!(seen,vec![json!({"phase":"prepare","message":"Preparing"}),
        json!({"phase":"render","message":"渲染","completed":1,"total":2})]);
    fs::remove_dir_all(root).unwrap();
}
