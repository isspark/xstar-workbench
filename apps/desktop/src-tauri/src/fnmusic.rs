use md5::compute as md5;
use reqwest::Client;
use futures_util::StreamExt;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{Emitter, Manager, State};
use crate::store::{Host, R};

const API_KEY: &str = "NDzZTVxnRKP8Z0jXg1VAMonaG8akvh";
const OPTIONAL_KEY: &str = "6D5602D4-A342-4799-A0F0-BB795E7167D0";

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct FnMusicConfig { pub address: String, pub username: String, pub configured: bool, pub connected: bool, pub synced_at: Option<i64>, pub track_count: usize }

#[derive(Clone, Serialize, Deserialize)]
pub struct FnMusicTrack { pub guid: String, pub title: String, pub artist: String, pub album: String, pub quality: String, pub duration_ms: i64, pub cover_id: Option<String> }

#[derive(Serialize)]
pub struct FnMusicSyncResult { pub tracks: Vec<FnMusicTrack>, pub synced_at: i64 }
#[derive(Clone, Serialize)]
pub struct FnMusicSyncProgress { pub phase: String, pub page: u32, pub discovered: usize, pub message: String }
#[derive(Serialize)]
pub struct FnMusicLyrics { pub content: String }

fn now() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64 }
fn digest_sha256(value: &str) -> String { hex(&Sha256::digest(value.as_bytes())) }
fn hex(bytes: &[u8]) -> String { bytes.iter().map(|v| format!("{v:02x}")).collect() }
fn digest_md5(value: &str) -> String { format!("{:x}", md5(value.as_bytes())) }
fn clean_address(value: &str) -> R<String> {
    let value = value.trim().trim_end_matches('/');
    if !(value.starts_with("http://") || value.starts_with("https://")) { return Err("飞牛音乐地址必须以 http:// 或 https:// 开头".into()); }
    Ok(value.to_string())
}
fn read_config(conn: &Connection) -> R<(String,String,String,Option<String>)> {
    conn.query_row("SELECT address,username,password,token FROM fnmusic_settings WHERE id=1", [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)))
        .optional().map_err(|_| "读取飞牛音乐设置失败".to_string())?
        .ok_or_else(|| "尚未配置飞牛音乐账号".into())
}
fn public_config(conn: &Connection) -> R<FnMusicConfig> {
    let row: Option<(String,String,i64,usize)> = conn.query_row("SELECT address,username,updated_at,(SELECT count(*) FROM fnmusic_tracks) FROM fnmusic_settings WHERE id=1", [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional().map_err(|_| "读取飞牛音乐设置失败".to_string())?;
    Ok(row.map(|(address,username,synced_at,count)| FnMusicConfig {address, username, configured:true, connected:false, synced_at:(synced_at>0).then_some(synced_at), track_count:count}).unwrap_or_default())
}
fn request_headers(method: &str, path: &str, query: &[(String,String)], body: &str) -> Vec<(String,String)> {
    let nonce = (100000 + (now().unsigned_abs() % 900000)).to_string();
    let timestamp = (now() * 1000).to_string();
    let payload = if method == "GET" { query.iter().map(|(k,v)| format!("{}={}",urlencoding::encode(k),urlencoding::encode(v))).collect::<Vec<_>>().join("&") } else { body.to_string() };
    let payload_hash = digest_md5(&payload);
    let sign = digest_md5(&format!("{API_KEY}_{path}_{nonce}_{timestamp}_{payload_hash}_{OPTIONAL_KEY}"));
    vec![("Authx".into(),format!("nonce={nonce}&timestamp={timestamp}&sign={sign}")),("Accept".into(),"application/json".into())]
}
fn api_url(address: &str, path: &str, query: &[(String,String)]) -> String {
    let mut url = format!("{}/api/v1{}", address.trim_end_matches('/'), path);
    if !query.is_empty() { url.push('?'); url.push_str(&query.iter().map(|(k,v)| format!("{}={}",urlencoding::encode(k),urlencoding::encode(v))).collect::<Vec<_>>().join("&")); }
    url
}
async fn login(client: &Client, address: &str, username: &str, password: &str) -> R<String> {
    let path = "/user/password-login";
    let body = json!({"username":username,"password":digest_sha256(password),"deviceId":"xstar-desktop"}).to_string();
    let mut request = client.post(api_url(address,path,&[])).body(body.clone());
    for (key,value) in request_headers("POST",path,&[],&body) { request=request.header(key,value); }
    let root: Value=request.send().await.map_err(|e| if e.is_timeout() { "连接飞牛音乐超时，请检查地址或网络" } else { "无法连接飞牛音乐服务" })?.json().await.map_err(|_| "飞牛音乐返回数据格式无效")?;
    if root.get("code").and_then(Value::as_i64).unwrap_or(-1) != 0 { return Err(root.get("msg").and_then(Value::as_str).unwrap_or("飞牛音乐登录失败").into()); }
    root.pointer("/data/userToken").and_then(Value::as_str).filter(|v|!v.is_empty()).map(ToString::to_string).ok_or_else(|| "飞牛音乐登录响应缺少 token".into())
}
async fn api_get(client: &Client, address: &str, token: &str, path: &str, query: &[(String,String)]) -> R<Value> {
    let mut request=client.get(api_url(address,path,query)).header("Cookie",format!("music-token={token}"));
    for (key,value) in request_headers("GET",path,query,"") { request=request.header(key,value); }
    let root: Value=request.send().await.map_err(|e| if e.is_timeout() { "读取飞牛音乐曲库超时，请稍后重试" } else { "飞牛音乐接口请求失败" })?.json().await.map_err(|_| "飞牛音乐返回数据格式无效")?;
    if root.get("code").and_then(Value::as_i64).unwrap_or(-1) != 0 { return Err(root.get("msg").and_then(Value::as_str).unwrap_or("飞牛音乐接口失败").into()); }
    Ok(root)
}
fn find_array(value: &Value, keys: &[&str]) -> Option<Vec<Value>> {
    if let Some(object)=value.as_object() { for key in keys { if let Some(array)=object.get(*key).and_then(Value::as_array) { return Some(array.clone()); } } for child in object.values() { if let Some(found)=find_array(child,keys) { return Some(found); } } }
    None
}
fn parse_track(item: &Value) -> Option<FnMusicTrack> {
    let guid=item.get("guid").or_else(||item.get("id"))?.as_str()?.to_string();
    let album=item.get("album"); let artists=item.get("artists").and_then(Value::as_array);
    let artist=artists.map(|v|v.iter().filter_map(|x|x.get("name").and_then(Value::as_str)).collect::<Vec<_>>().join(" / ")).filter(|v|!v.is_empty()).unwrap_or_else(||item.get("artist").and_then(Value::as_str).unwrap_or("未知艺术家").into());
    let audio=item.get("audioSpec"); let duration=item.get("duration").and_then(Value::as_i64).or_else(||audio.and_then(|v|v.get("duration")).and_then(Value::as_i64)).unwrap_or(0);
    let sample=audio.and_then(|v|v.get("sampleRate")).and_then(Value::as_i64).unwrap_or(0); let depth=audio.and_then(|v|v.get("bitDepth")).and_then(Value::as_i64).unwrap_or(0);
    Some(FnMusicTrack{guid,title:item.get("title").and_then(Value::as_str).unwrap_or("未知歌曲").into(),artist,album:album.and_then(|v|v.get("name")).and_then(Value::as_str).or_else(||item.get("album").and_then(Value::as_str)).unwrap_or("未知专辑").into(),quality:if depth>=24 {"Hi-Res"} else if sample>=44100 {"高品质"} else {"标准"}.into(),duration_ms:duration,cover_id:album.and_then(|v|v.get("coverId")).and_then(Value::as_str).or_else(||item.get("coverId").and_then(Value::as_str)).map(ToString::to_string)})
}

#[tauri::command]
pub fn fnmusic_get_config(host: State<'_,Host>) -> R<FnMusicConfig> { let state=host.0.lock().map_err(|_| "状态锁定失败")?; public_config(&state.db) }
#[tauri::command]
pub fn fnmusic_library(host: State<'_,Host>) -> R<Vec<FnMusicTrack>> {
    let state=host.0.lock().map_err(|_| "状态锁定失败")?;
    let mut statement=state.db.prepare("SELECT guid,title,artist,album,quality,duration_ms,cover_id FROM fnmusic_tracks ORDER BY rowid DESC").map_err(|_| "读取飞牛音乐曲库失败")?;
    let rows=statement.query_map([], |row| Ok(FnMusicTrack{guid:row.get(0)?,title:row.get(1)?,artist:row.get(2)?,album:row.get(3)?,quality:row.get(4)?,duration_ms:row.get(5)?,cover_id:row.get(6)?})).map_err(|_| "读取飞牛音乐曲库失败")?;
    rows.collect::<Result<Vec<_>,_>>().map_err(|_| "读取飞牛音乐曲库失败".into())
}
#[tauri::command]
pub fn fnmusic_save_config(host: State<'_,Host>, address:String, username:String, password:String) -> R<FnMusicConfig> {
    let address=clean_address(&address)?; if username.trim().is_empty(){return Err("请输入飞牛音乐用户名".into())}; let state=host.0.lock().map_err(|_| "状态锁定失败")?;
    state.db.execute("INSERT OR REPLACE INTO fnmusic_settings(id,address,username,password,token,updated_at) VALUES(1,?,?,?,?,0)",params![address,username.trim(),password,"" ]).map_err(|_| "保存飞牛音乐设置失败")?;
    public_config(&state.db)
}
#[tauri::command]
pub async fn fnmusic_test_connection(_host: State<'_,Host>, address: String, username: String, password: String) -> R<String> {
    let address=clean_address(&address)?;
    if username.trim().is_empty() { return Err("请输入飞牛音乐用户名".into()); }
    if password.is_empty() { return Err("请输入飞牛音乐密码".into()); }
    let client=Client::builder().connect_timeout(std::time::Duration::from_secs(8)).timeout(std::time::Duration::from_secs(20)).build().map_err(|_| "无法初始化网络连接")?;
    let _token=login(&client,&address,username.trim(),&password).await?;
    Ok("连接成功".into())
}
#[tauri::command]
pub async fn fnmusic_sync_library(app: tauri::AppHandle, host: State<'_,Host>) -> R<FnMusicSyncResult> {
    let (address,username,password,_old_token)= {let state=host.0.lock().map_err(|_| "状态锁定失败")?; read_config(&state.db)?};
    if password.is_empty() { return Err("飞牛音乐密码为空，请重新保存连接设置".into()); }
    let client=Client::builder().connect_timeout(std::time::Duration::from_secs(8)).timeout(std::time::Duration::from_secs(45)).build().map_err(|_| "无法初始化网络连接")?;
    let _=app.emit("fnmusic-sync-progress",FnMusicSyncProgress{phase:"login".into(),page:0,discovered:0,message:"正在登录飞牛音乐…".into()});
    // Always obtain a fresh token. A stale persisted token can make a library
    // sync appear stuck while the remote service waits or rejects the request.
    let token=login(&client,&address,&username,&password).await?;
    let mut all_tracks=Vec::new();
    let page_size=100u32;
    for page in 1..=2000u32 {
        let _=app.emit("fnmusic-sync-progress",FnMusicSyncProgress{phase:"loading".into(),page,discovered:all_tracks.len(),message:format!("正在读取第 {page} 页…")});
        let root=api_get(&client,&address,&token,"/track/list",&[("page".into(),page.to_string()),("size".into(),page_size.to_string()),("sort".into(),"createdAt,desc".into())]).await?;
        let rows=find_array(&root,&["content","records","items","list","data"]).unwrap_or_default();
        let row_count=rows.len();
        let page_tracks=rows.iter().filter_map(parse_track).collect::<Vec<_>>();
        all_tracks.extend(page_tracks);
        let _=app.emit("fnmusic-sync-progress",FnMusicSyncProgress{phase:"loading".into(),page,discovered:all_tracks.len(),message:format!("已读取 {} 首歌曲",all_tracks.len())});
        if row_count < page_size as usize { break; }
    }
    if all_tracks.is_empty() { return Err("飞牛音乐返回空曲库，请检查账号权限或服务地址".into()); }
    let timestamp=now();
    let _=app.emit("fnmusic-sync-progress",FnMusicSyncProgress{phase:"saving".into(),page:0,discovered:all_tracks.len(),message:format!("正在整理 {} 首歌曲…",all_tracks.len())});
    {
        // Publish the newly downloaded library and token as one transaction so
        // a failed or interrupted sync never destroys the previous collection.
        let mut state=host.0.lock().map_err(|_| "状态锁定失败")?;
        let tx=state.db.transaction().map_err(|_| "保存飞牛音乐曲库失败")?;
        tx.execute("DELETE FROM fnmusic_tracks",[]).map_err(|_| "保存飞牛音乐曲库失败")?;
        for track in &all_tracks {
            tx.execute("INSERT OR REPLACE INTO fnmusic_tracks(guid,title,artist,album,quality,duration_ms,cover_id) VALUES(?,?,?,?,?,?,?)",params![track.guid,track.title,track.artist,track.album,track.quality,track.duration_ms,track.cover_id]).map_err(|_| "保存飞牛音乐曲库失败")?;
        }
        tx.execute("UPDATE fnmusic_settings SET token=?,updated_at=? WHERE id=1",params![token,timestamp]).map_err(|_| "保存飞牛音乐设置失败")?;
        tx.commit().map_err(|_| "保存飞牛音乐曲库失败")?;
    }
    let _=app.emit("fnmusic-library-changed",());
    Ok(FnMusicSyncResult{tracks:all_tracks,synced_at:timestamp})
}

#[tauri::command]
pub async fn fnmusic_lyrics(host: State<'_,Host>, guid: String) -> R<FnMusicLyrics> {
    let (address,username,password,old_token)={let state=host.0.lock().map_err(|_| "状态锁定失败")?;read_config(&state.db)?};
    let client=Client::builder().connect_timeout(std::time::Duration::from_secs(8)).timeout(std::time::Duration::from_secs(20)).build().map_err(|_| "无法初始化网络连接")?;
    let token=if old_token.as_deref().unwrap_or("").is_empty(){login(&client,&address,&username,&password).await?}else{old_token.unwrap()};
    let root=api_get(&client,&address,&token,"/lyric/list",&[("trackGUID".into(),guid)]).await?;
    let list=root.pointer("/data/list").and_then(Value::as_array).cloned().unwrap_or_default();
    let content=list.iter().filter_map(|item|item.get("content").and_then(Value::as_str)).find(|v|!v.is_empty()&&*v!="null").unwrap_or("").to_string();
    Ok(FnMusicLyrics{content})
}

static PROXY: OnceLock<R<u16>> = OnceLock::new();
static STREAMING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
const MAX_PROXY_CONNECTIONS: usize = 16;
static ACTIVE_CONNECTIONS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
struct ConnectionGuard;
impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        ACTIVE_CONNECTIONS.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

pub fn music_is_playing() -> bool {
    STREAMING.load(std::sync::atomic::Ordering::Relaxed) > 0
}

struct StreamGuard;
impl Drop for StreamGuard {
    fn drop(&mut self) {
        STREAMING.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}

async fn read_request_head(stream: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 2048];
    loop {
        if buf.windows(4).any(|window| window == b"\r\n\r\n") || buf.len() > 32768 { break; }
        let size = stream.read(&mut chunk).await.ok()?;
        if size == 0 { break; }
        buf.extend_from_slice(&chunk[..size]);
    }
    if buf.is_empty() { return None; }
    Some(String::from_utf8_lossy(&buf).into_owned())
}

async fn write_http_status(stream: &mut TcpStream, status: u16, reason: &str, body: &str) {
    let head = format!("HTTP/1.1 {status} {reason}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n{body}", body.len());
    let _ = stream.write_all(head.as_bytes()).await;
}

fn update_token(app: &tauri::AppHandle, token: &str) {
    let host = app.state::<Host>();
    if let Ok(state) = host.0.lock() {
        let _ = state.db.execute("UPDATE fnmusic_settings SET token=? WHERE id=1", params![token]);
    };
}

async fn proxy_stream(mut stream: TcpStream, method: String, range: Option<String>, guid: String, app: tauri::AppHandle, client: Client) -> Option<()> {
    if STREAMING.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0 {
        let _ = std::thread::spawn(crate::power::disable_process_tree_power_throttling);
    }
    let _stream_guard = StreamGuard;
    let (address, username, password, stored_token) = {
        let host = app.state::<Host>();
        let state = host.0.lock().ok()?;
        read_config(&state.db).ok()?
    };
    let mut auth = match stored_token.filter(|value| !value.is_empty()) {
        Some(value) => value,
        None => match tokio::time::timeout(Duration::from_secs(20), login(&client, &address, &username, &password)).await.ok().and_then(Result::ok) {
            Some(value) => { update_token(&app, &value); value }
            None => { write_http_status(&mut stream, 502, "Bad Gateway", "无法登录飞牛音乐").await; return None; }
        }
    };
    let path = "/track/stream";
    let query = vec![("guid".to_string(), guid.clone())];
    for attempt in 0..2 {
        let mut request = client.get(api_url(&address, path, &query)).header("Cookie", format!("music-token={auth}"));
        for (key, value) in request_headers("GET", path, &query, "") { request = request.header(key, value); }
        if let Some(range) = &range { request = request.header("Range", range); }
        let response = match tokio::time::timeout(Duration::from_secs(20), request.send()).await {
            Ok(Ok(response)) => response,
            _ => { write_http_status(&mut stream, 502, "Bad Gateway", "音频请求失败").await; return None; }
        };
        let status = response.status();
        if (status.as_u16() == 401 || status.as_u16() == 403) && attempt == 0 && !password.is_empty() {
            if let Ok(Ok(fresh)) = tokio::time::timeout(Duration::from_secs(20), login(&client, &address, &username, &password)).await {
                update_token(&app, &fresh);
                auth = fresh;
                continue;
            }
        }
        let mut head = format!("HTTP/1.1 {} {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Range\r\nConnection: close\r\n", status.as_u16(), status.canonical_reason().unwrap_or("OK"));
        for key in ["content-type", "content-length", "content-range", "accept-ranges", "cache-control", "etag", "last-modified"] {
            if let Some(value) = response.headers().get(key).and_then(|value| value.to_str().ok()) {
                head.push_str(&format!("{key}: {value}\r\n"));
            }
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes()).await.ok()?;
        if method.eq_ignore_ascii_case("HEAD") { return Some(()); }
        let mut body = response.bytes_stream();
        loop {
            match tokio::time::timeout(Duration::from_secs(30), body.next()).await {
                Ok(Some(Ok(chunk))) => {
                    // Media elements deliberately stop reading once their
                    // look-ahead buffer is full (Chromium's audio buffer keeps
                    // roughly 1 MB of cushion, which is >20 s for lower-bitrate
                    // tracks). Do not treat that normal backpressure as a dead
                    // connection: the write simply waits here until playback
                    // drains the buffer. If the client really cancels the
                    // request, writing to its closed socket errors immediately.
                    if stream.write_all(&chunk).await.is_err() { return Some(()); }
                }
                _ => break,
            }
        }
        return Some(());
    }
    None
}

fn start_proxy(app: tauri::AppHandle) -> R<u16> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|_| "无法启动音频代理")?;
    let port = listener.local_addr().map_err(|_| "无法读取音频代理地址")?.port();
    listener.set_nonblocking(true).map_err(|_| "无法启动音频代理")?;
    // A single shared client keeps TLS connections warm across Range requests
    // and track changes; streaming requests must not use a total timeout or
    // long tracks get cut off by the proxy.
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .pool_idle_timeout(Duration::from_secs(90))
        .pool_max_idle_per_host(8)
        .tcp_nodelay(true)
        .build()
        .map_err(|_| "无法初始化音频网络连接")?;
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().map_err(|_| "无法启动音频代理运行时")?;
    std::thread::spawn(move || {
        runtime.block_on(async move {
            let Ok(listener) = TcpListener::from_std(listener) else { return; };
            loop {
                let Ok((mut stream, _)) = listener.accept().await else { continue; };
                let _ = stream.set_nodelay(true);
                if ACTIVE_CONNECTIONS.fetch_add(1, std::sync::atomic::Ordering::AcqRel) >= MAX_PROXY_CONNECTIONS {
                    ACTIVE_CONNECTIONS.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
                    let _ = tokio::time::timeout(Duration::from_secs(1), write_http_status(&mut stream, 503, "Service Unavailable", "音频代理连接过多")).await;
                    continue;
                }
                let app = app.clone();
                let client = client.clone();
                tokio::spawn(async move {
                    let _connection_guard = ConnectionGuard;
                    // Bound the request-head read so preconnected or half-open
                    // sockets cannot pin a task forever.
                    let Some(text) = tokio::time::timeout(Duration::from_secs(5), read_request_head(&mut stream)).await.ok().flatten() else { return; };
                    let first = text.lines().next().unwrap_or("");
                    let mut parts = first.split_whitespace();
                    let method = parts.next().unwrap_or("GET").to_string();
                    let target = parts.next().unwrap_or("");
                    let Some(raw_guid) = target.split_once("?guid=").and_then(|(_, value)| value.split('&').next()).filter(|value| !value.is_empty()) else {
                        let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").await;
                        return;
                    };
                    let guid = urlencoding::decode(raw_guid).map(|value| value.into_owned()).unwrap_or_else(|_| raw_guid.to_string());
                    let range = text.lines().find(|line| line.to_ascii_lowercase().starts_with("range:")).and_then(|value| value.split_once(':').map(|(_, value)| value.trim().to_string()));
                    let _ = proxy_stream(stream, method, range, guid, app, client).await;
                });
            }
        });
    });
    Ok(port)
}

#[tauri::command]
pub async fn fnmusic_stream_url(app: tauri::AppHandle, _host: State<'_,Host>, guid: String) -> R<String> {
    let port = match PROXY.get_or_init(|| start_proxy(app)) {
        Ok(port) => *port,
        Err(error) => return Err(error.clone()),
    };
    Ok(format!("http://127.0.0.1:{port}/stream?guid={}", urlencoding::encode(&guid)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_track_and_quality() {
        let item=json!({"guid":"g1","title":"Song","duration":123000,"artists":[{"name":"A"},{"name":"B"}],"album":{"name":"Album","coverId":"c1"},"audioSpec":{"sampleRate":96000,"bitDepth":24}});
        let track=parse_track(&item).unwrap();
        assert_eq!(track.guid,"g1");
        assert_eq!(track.artist,"A / B");
        assert_eq!(track.album,"Album");
        assert_eq!(track.quality,"Hi-Res");
        assert_eq!(track.duration_ms,123000);
    }
    #[test]
    fn builds_signed_api_url() {
        let url=api_url("https://nas.example/music/","/track/list",&[("page".into(),"1".into()),("q".into(),"a b".into())]);
        assert_eq!(url,"https://nas.example/music/api/v1/track/list?page=1&q=a%20b");
    }
    #[test]
    fn finds_nested_track_array() {
        let root=json!({"data":{"list":[{"guid":"1"},{"guid":"2"}]}});
        assert_eq!(find_array(&root,&["list"]).unwrap().len(),2);
    }
    #[test]
    fn rejects_invalid_address() {
        assert!(clean_address("ftp://nas").is_err());
        assert_eq!(clean_address("https://nas.example/music/").unwrap(),"https://nas.example/music");
    }
}
