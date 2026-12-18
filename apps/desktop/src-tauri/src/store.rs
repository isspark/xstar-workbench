use rusqlite::Connection;
use serde::{Serialize,Deserialize};
use serde_json::Value;
use std::{collections::BTreeMap,io::{Cursor,Write},path::Path,sync::Mutex,time::Instant};
use sha2::{Sha256,Digest};
pub type R<T=()> = Result<T,String>;
pub const WIDGETS:[&str;5]=["dock","apps","clock","monitor","ai"];
pub const TOOLS:[&str;2]=["opencode","codex"];
pub const CATALOG:[(&str,&str,&str);7]=[
 ("dock","Dock 任务栏","显示快捷栏、启动已固定的程序"),
 ("apps","应用分组","显示和启动已添加的应用"),
 ("clock","桌面时钟","读取本机时间"),
 ("monitor","系统资源","读取 CPU、物理内存使用量"),
 ("ai","AI 工作空间","保存所选目录和最近启动记录"),
 ("opencode","OpenCode","依赖 AI 工作空间，启动已授权的 opencode.exe"),
 ("codex","Codex","依赖 AI 工作空间，启动已授权的 codex.exe")];
pub fn package(id:&str)->R<Vec<u8>>{
 let (_,name,permission)=CATALOG.iter().find(|x|x.0==id).ok_or("未知插件")?;
 let manifest=serde_json::json!({"schemaVersion":1,"id":format!("xstar.{id}"),"name":name,"version":"0.1.0","platforms":["windows-x64"],"permissions":[permission],"requires":if TOOLS.contains(&id){vec!["xstar.ai"]}else{vec![]},"renderer":id});
 let mut zip=zip::ZipWriter::new(Cursor::new(Vec::new()));
 zip.start_file("manifest.json",zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).last_modified_time(zip::DateTime::default())).map_err(|_|"无法打包")?;
 zip.write_all(manifest.to_string().as_bytes()).map_err(|_|"无法写入清单")?;
 Ok(zip.finish().map_err(|_|"打包失败")?.into_inner())
}
pub fn identify(bytes:&[u8])->R<String>{
 let sum=Sha256::digest(bytes);
 for (id,_,_) in CATALOG {if Sha256::digest(package(id)?)==sum{return Ok(id.into())}}
 Err("插件来源未知、内容损坏或不兼容，请使用当前版本的官方包".into())
}
#[derive(Clone,Default,Serialize,Deserialize)]
#[serde(default)]
pub struct Config{
 pub enabled:BTreeMap<String,bool>,pub hidden:Vec<String>,pub locked:bool,pub positions:BTreeMap<String,(String,f64,f64)>,pub interval:u64,
 pub apps:Vec<String>,pub pins:Vec<String>,pub groups:BTreeMap<String,String>,pub projects:Vec<String>,pub tools:BTreeMap<String,String>,pub recent:Vec<(String,String)>,pub theme:Value,
 #[serde(skip)]pub blocked:Vec<String>,
}
impl Config {
 pub fn active(&self,id:&str)->bool{self.enabled.get(id)==Some(&true)&&!self.blocked.iter().any(|v|v==id)&&(!TOOLS.contains(&id)||self.active("ai"))}
 pub fn plugin(&mut self,id:&str,op:&str)->R{
 if !CATALOG.iter().any(|v|v.0==id){return Err("未知插件".into())}
 if id=="ai"&&op=="remove"&&TOOLS.iter().any(|v|self.enabled.contains_key(*v)){return Err("请先卸载 OpenCode / Codex 适配器".into())}
 if id=="ai"&&op=="disable"&&TOOLS.iter().any(|v|self.active(v)){return Err("请先停用已启用的 AI 适配器".into())}
 if TOOLS.contains(&id)&&matches!(op,"install"|"enable")&&!self.active("ai"){return Err("请先安装并启用 AI 工作空间".into())}
 if op!="install"&&!self.enabled.contains_key(id){return Err("插件尚未安装".into())}
 match op{
 "install"=>{if self.enabled.contains_key(id)&&!self.blocked.iter().any(|x|x==id){return Err("已安装相同版本".into())}self.blocked.retain(|v|v!=id);self.enabled.insert(id.into(),true);},
 "enable"|"disable"=>{self.enabled.insert(id.into(),op=="enable");},
 "remove"=>{self.enabled.remove(id);self.blocked.retain(|v|v!=id);self.hidden.retain(|v|v!=id);self.positions.remove(id);
 match id{"monitor"=>self.interval=2,"dock"=>self.pins.clear(),"apps"=>self.groups.clear(),"ai"=>{self.projects.clear();self.recent.clear()},_=>{self.tools.remove(id);self.recent.retain(|(_,t)|t!=id)}}},
 _=>return Err("不支持的操作".into())} Ok(())
 }
}
pub struct Store{pub db:Connection,pub cfg:Config,pub quiet:bool,pub safe:bool,pub last:Option<(String,Instant)>}
pub struct Host(pub Mutex<Store>);
impl Store{
 pub fn open(path:&Path,safe:bool)->R<Self>{
 let db=Connection::open(path).map_err(|_|"数据库打开失败")?;
 db.execute_batch("CREATE TABLE IF NOT EXISTS settings(id INTEGER PRIMARY KEY,value TEXT NOT NULL);CREATE TABLE IF NOT EXISTS packages(id TEXT PRIMARY KEY,body BLOB NOT NULL);CREATE TABLE IF NOT EXISTS startup(attempts INTEGER);INSERT INTO startup SELECT 0 WHERE NOT EXISTS(SELECT 1 FROM startup);").map_err(|_|"数据库初始化失败")?;
 let failures:i32=db.query_row("SELECT attempts FROM startup",[],|r|r.get(0)).map_err(|_|"启动记录损坏")?;
 db.execute("UPDATE startup SET attempts=attempts+1",[]).map_err(|_|"无法写入启动记录")?;
 use rusqlite::OptionalExtension;
 let text:Option<String>=db.query_row("SELECT value FROM settings WHERE id=1",[],|r|r.get(0)).optional().map_err(|_|"读取失败")?;
 let mut cfg:Config=serde_json::from_str(text.as_deref().unwrap_or("{\"interval\":2}")).map_err(|_|"配置损坏，已保留原文件")?;
 for id in cfg.enabled.keys(){let bytes:Vec<u8>=db.query_row("SELECT body FROM packages WHERE id=?",[id],|r|r.get(0)).unwrap_or_default();if identify(&bytes).ok().as_ref()!=Some(id){cfg.blocked.push(id.clone())}}
 Ok(Self{db,cfg,quiet:false,safe:safe||failures>=2,last:None})
 }
 pub fn commit(&mut self,next:Config,op:Option<(&str,&str)>)->R{
 let err="保存失败，已保留上一次配置";
 let tx=self.db.transaction().map_err(|_|err)?;
 match op{Some((id,"install"))=>{tx.execute("INSERT OR REPLACE INTO packages VALUES(?,?)",rusqlite::params![id,package(id)?]).map_err(|_|err)?;},Some((id,"remove"))=>{tx.execute("DELETE FROM packages WHERE id=?",[id]).map_err(|_|err)?;},_=>()}
 tx.execute("INSERT OR REPLACE INTO settings VALUES(1,?)",[serde_json::to_string(&next).map_err(|_|err)?]).map_err(|_|err)?;
 tx.commit().map_err(|_|err)?;self.cfg=next;Ok(())
 }
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn tamper(){let mut b=package("monitor").unwrap();assert_eq!(identify(&b).unwrap(),"monitor");b.push(0);assert!(identify(&b).is_err());}
 #[test]fn dependencies(){let mut c=Config::default();assert!(c.plugin("codex","install").is_err());c.plugin("ai","install").unwrap();c.plugin("codex","install").unwrap();assert!(c.plugin("ai","disable").is_err());c.plugin("codex","disable").unwrap();assert!(c.plugin("ai","remove").is_err());}
 #[test]fn rollback(){let mut db=Store::open(Path::new(":memory:"),false).unwrap();let mut next=db.cfg.clone();next.plugin("clock","install").unwrap();db.db.execute_batch("DROP TABLE settings").unwrap();assert!(db.commit(next,Some(("clock","install"))).is_err());assert!(db.cfg.enabled.is_empty());assert_eq!(db.db.query_row("SELECT count(*) FROM packages",[],|r|r.get::<_,i64>(0)).unwrap(),0);}
}
