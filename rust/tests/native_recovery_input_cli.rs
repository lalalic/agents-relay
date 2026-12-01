use agents_relay_rust2::cli::{run_cli,CliRuntimePort};
use serde_json::{json,Value};

struct Capture { request:Option<Value> }
impl CliRuntimePort for Capture {
    fn execute(&mut self,_:&str,_:&str,_:&[String])->Result<Value,String>{
        Err("unexpected auxiliary command".into())
    }
    fn load(&mut self,_:&str,_:&[String])->Result<Value,String>{
        Ok(json!({"id":"15","repository":"fixture","tasks":[
            {"id":"7","state":"FAILED","input":"original"}]}))
    }
    fn task_command(&mut self,_:&[String],request:&Value)->Result<Value,String>{
        self.request=Some(request.clone());Ok(json!({"accepted":true}))
    }
    fn control(&mut self,_:&[String],request:&Value)->Result<Value,String>{
        self.request=Some(request.clone());Ok(json!({"accepted":true}))
    }
}
fn args(values:&[&str])->Vec<String>{values.iter().map(|v|v.to_string()).collect()}

#[test]
fn retry_cli_transmits_optional_continuation_without_mutating_task_input(){
    let mut port=Capture{request:None};
    run_cli(&mut port,&args(&["task","retry","--id","15","--task-id","7",
        "--input","Continue existing work"]),None).unwrap();
    assert_eq!(port.request,Some(json!({"jobId":"15","taskId":"7","action":"retry",
        "continuationInput":"Continue existing work"})));
    run_cli(&mut port,&args(&["task","retry","--id","15","--task-id","7"]),None).unwrap();
    assert_eq!(port.request,Some(json!({"jobId":"15","taskId":"7","action":"retry"})));
}
#[test]
fn recovery_cli_supports_stdin_and_rejects_ambiguous_inputs(){
    let mut port=Capture{request:None};
    run_cli(&mut port,&args(&["task","recover","--id","15","--task-id","7",
        "--recovery-task-id","8","--input-file","-"]),Some("Continue from verified fix")).unwrap();
    let request=port.request.take().unwrap();
    assert_eq!(request["continuationInput"],"Continue from verified fix");
    assert_eq!(request["recoveryTaskId"],"8");
    assert_eq!(request["command"],"task.recover");
    assert!(run_cli(&mut port,&args(&["task","retry","--id","15","--task-id","7",
        "--input","a","--input-file","-"]),Some("b")).is_err());
    assert!(port.request.is_none());
}
