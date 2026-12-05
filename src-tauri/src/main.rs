use serde::Serialize;
#[cfg(target_os="macos")]
unsafe extern "C" {
    fn superflow_permission_status(kind:i32)->i32;
    fn superflow_request_permission(kind:i32,settings:i32);
}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
struct Permissions {microphone:&'static str,accessibility:&'static str,input_monitoring:&'static str}
#[derive(Serialize)]
struct AppError {code:&'static str,message:&'static str,request_id:String}
fn error(code:&'static str,message:&'static str)->AppError{AppError{code,message,request_id:format!("{:?}",std::time::SystemTime::now())}}
fn state(kind:i32)->&'static str{
    #[cfg(target_os="macos")]
    {match unsafe{superflow_permission_status(kind)}{0=>"notDetermined",1=>"granted",2=>"denied",_=>"unknown"}}
    #[cfg(not(target_os="macos"))]
    {let _=kind;"unknown"}
}
#[tauri::command]
fn permission_status()->Permissions{Permissions{microphone:state(0),accessibility:state(1),input_monitoring:state(2)}}
#[tauri::command]
fn request_permission(permission:String,settings:bool)->Result<(),AppError>{
    let kind=match permission.as_str(){"microphone"=>0,"accessibility"=>1,"inputMonitoring"=>2,_=>return Err(error("invalid_permission","Unknown permission."))};
    #[cfg(target_os="macos")]
    {unsafe{superflow_request_permission(kind,if settings { 1 } else { 0 });} Ok(())}
    #[cfg(not(target_os="macos"))]
    {let _=(kind,settings);Err(error("unsupported_platform","Permission setup requires macOS."))}
}
fn main(){tauri::Builder::default().invoke_handler(tauri::generate_handler![permission_status,request_permission]).run(tauri::generate_context!()).expect("Superflow runtime failed");}
