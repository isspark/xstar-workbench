//! Two-way GitHub sync for the Todo plugin.
//!
//! The remote state is a single JSON file (same envelope as the export file)
//! stored through the GitHub Contents API. Only projects and tasks are synced;
//! desktop card layout stays local to each device.

use crate::store::{validate_todo, Host, R, Store, TODO_LIMIT};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use reqwest::{Client, StatusCode};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::State;

const API: &str = "https://api.github.com";
const DEFAULT_BRANCH: &str = "main";
const DEFAULT_PATH: &str = "xstar-todos.json";
// GitHub's Contents API returns file contents inline only up to 1 MB.
const MAX_REMOTE_FILE: usize = 1024 * 1024;

#[derive(Clone, Serialize, Default)]
pub struct TodoSyncConfig {
    pub repo: String,
    pub branch: String,
    pub path: String,
    pub configured: bool,
    pub has_token: bool,
    pub last_sync_at: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub last_sha: String,
}

#[derive(Clone, Serialize)]
pub struct TodoSyncOutcome {
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_exported_at: Option<String>,
}

#[derive(Clone)]
struct SyncSettings {
    token: String,
    repo: String,
    branch: String,
    path: String,
    last_sha: String,
    last_local_hash: String,
    last_sync_at: i64,
}

impl Default for SyncSettings {
    fn default() -> Self {
        Self {
            token: String::new(),
            repo: String::new(),
            branch: DEFAULT_BRANCH.into(),
            path: DEFAULT_PATH.into(),
            last_sha: String::new(),
            last_local_hash: String::new(),
            last_sync_at: 0,
        }
    }
}

struct RemoteFile {
    sha: String,
    bytes: Vec<u8>,
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn iso_utc(secs: i64) -> String {
    let secs = secs.max(0) as u64;
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let mut month = mp + if mp < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    if month < 1 {
        month += 12;
    }
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn check_allowed(s: &Store) -> R<()> {
    if !s.cfg.enabled.contains_key("todo") {
        return Err("待办插件尚未安装".into());
    }
    if !s.cfg.active("todo") {
        return Err("待办插件已停用".into());
    }
    if s.safe {
        return Err("安全模式下无法使用待办同步".into());
    }
    Ok(())
}

fn normalize_token(value: &str) -> R<String> {
    let token = value.trim();
    if token.is_empty() {
        return Err("请输入 GitHub 令牌".into());
    }
    if token.len() > 512 || token.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("GitHub 令牌格式无效".into());
    }
    Ok(token.to_string())
}

fn valid_name_part(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 100
        && value != "."
        && value != ".."
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn normalize_repo(value: &str) -> R<String> {
    let value = value.trim();
    let mut parts = value.split('/');
    let owner = parts.next().unwrap_or("");
    let repo = parts.next().unwrap_or("");
    if parts.next().is_some() || !valid_name_part(owner) || !valid_name_part(repo) {
        return Err("仓库格式无效，应类似 owner/repo".into());
    }
    Ok(format!("{owner}/{repo}"))
}

fn normalize_branch(value: &str) -> R<String> {
    let value = value.trim();
    let value = if value.is_empty() { DEFAULT_BRANCH } else { value };
    if value.len() > 120
        || value.chars().any(|c| c.is_whitespace() || c.is_control())
        || value.starts_with('/')
        || value.ends_with('/')
        || value.contains("..")
        || value.contains("//")
        || value.contains('\\')
    {
        return Err("分支名称无效".into());
    }
    Ok(value.to_string())
}

fn normalize_path(value: &str) -> R<String> {
    let raw = value.trim().replace('\\', "/");
    let raw = raw.trim_matches('/');
    if raw.is_empty() {
        return Err("请输入同步文件路径".into());
    }
    if raw.len() > 200 || raw.chars().any(|c| c.is_control()) {
        return Err("同步文件路径无效".into());
    }
    let parts: Vec<&str> = raw.split('/').collect();
    if parts
        .iter()
        .any(|part| part.is_empty() || *part == "." || *part == ".." || part.len() > 80)
    {
        return Err("同步文件路径无效，不能包含空段或 ..".into());
    }
    if !raw.to_ascii_lowercase().ends_with(".json") {
        return Err("同步文件路径需以 .json 结尾".into());
    }
    Ok(raw.to_string())
}

fn encode_path(path: &str) -> String {
    path.split('/')
        .map(|segment| urlencoding::encode(segment).into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn read_settings(conn: &Connection) -> R<Option<SyncSettings>> {
    let row: Option<(String, String, String, String, String, String, i64)> = conn
        .query_row(
            "SELECT token,repo,branch,path,last_sha,last_local_hash,last_sync_at FROM todo_sync WHERE id=1",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                ))
            },
        )
        .optional()
        .map_err(|_| "读取待办同步设置失败".to_string())?;
    Ok(row.map(
        |(token, repo, branch, path, last_sha, last_local_hash, last_sync_at)| SyncSettings {
            token,
            repo,
            branch: if branch.is_empty() {
                DEFAULT_BRANCH.into()
            } else {
                branch
            },
            path: if path.is_empty() {
                DEFAULT_PATH.into()
            } else {
                path
            },
            last_sha,
            last_local_hash,
            last_sync_at,
        },
    ))
}

fn public_config(conn: &Connection) -> R<TodoSyncConfig> {
    Ok(match read_settings(conn)? {
        Some(settings) => TodoSyncConfig {
            configured: !settings.token.is_empty()
                && !settings.repo.is_empty()
                && !settings.branch.is_empty()
                && !settings.path.is_empty(),
            has_token: !settings.token.is_empty(),
            repo: settings.repo,
            branch: settings.branch,
            path: settings.path,
            last_sync_at: settings.last_sync_at,
            last_sha: settings.last_sha,
        },
        None => TodoSyncConfig {
            branch: DEFAULT_BRANCH.into(),
            path: DEFAULT_PATH.into(),
            ..Default::default()
        },
    })
}

fn save_sync_meta(conn: &Connection, sha: &str, local_hash: &str, synced_at: i64) -> R<()> {
    conn.execute(
        "UPDATE todo_sync SET last_sha=?,last_local_hash=?,last_sync_at=? WHERE id=1",
        params![sha, local_hash, synced_at],
    )
    .map_err(|_| "保存待办同步状态失败".to_string())?;
    Ok(())
}

fn normalize_state(state: &Value) -> R<Value> {
    let obj = state
        .as_object()
        .ok_or_else(|| "待办同步数据格式无效".to_string())?;
    let projects = obj
        .get("projects")
        .cloned()
        .ok_or_else(|| "待办同步数据缺少项目".to_string())?;
    let todos = obj
        .get("todos")
        .cloned()
        .ok_or_else(|| "待办同步数据缺少任务".to_string())?;
    if !projects.is_array() || !todos.is_array() {
        return Err("待办同步数据格式无效".into());
    }
    let inner = json!({"projects": projects, "todos": todos, "widgets": []});
    validate_todo(&inner)?;
    Ok(json!({"projects": projects, "todos": todos}))
}

fn fingerprint(state: &Value) -> String {
    let bytes = serde_json::to_vec(state).unwrap_or_default();
    Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn parse_sync_file(value: &Value) -> R<(Value, Option<String>)> {
    if value.get("format").and_then(Value::as_str) != Some("xstar.todo") {
        return Err("云端文件不是 XStar 待办同步文件".into());
    }
    if value.get("version").and_then(Value::as_u64) != Some(1) {
        return Err("云端同步文件版本不受支持".into());
    }
    let data = normalize_state(value)?;
    let exported_at = value
        .get("exportedAt")
        .and_then(Value::as_str)
        .map(ToString::to_string);
    Ok((data, exported_at))
}

fn build_sync_file(state: &Value, now: i64) -> Value {
    json!({
        "format": "xstar.todo",
        "version": 1,
        "exportedAt": iso_utc(now),
        "projects": state.get("projects").cloned().unwrap_or_else(|| json!([])),
        "todos": state.get("todos").cloned().unwrap_or_else(|| json!([])),
    })
}

fn client() -> R<Client> {
    Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| "无法初始化网络连接".into())
}

fn auth_get(client: &Client, url: &str, token: &str) -> reqwest::RequestBuilder {
    client
        .get(url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .header("User-Agent", "XStar-Todo-Sync")
}

fn request_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "连接 GitHub 超时，请检查网络后重试".into()
    } else if error.is_connect() {
        "无法连接 GitHub，请检查网络".into()
    } else {
        "GitHub 网络请求失败".into()
    }
}

fn github_error(status: StatusCode, body: &Value) -> String {
    let message = body.get("message").and_then(Value::as_str).unwrap_or("");
    match status {
        StatusCode::UNAUTHORIZED => "GitHub 令牌无效或已过期，请检查同步设置".into(),
        StatusCode::FORBIDDEN => {
            if message.to_ascii_lowercase().contains("rate limit") {
                "GitHub API 请求过于频繁，请稍后重试".into()
            } else {
                "GitHub 拒绝访问，请确认令牌拥有该仓库的 Contents 读写权限".into()
            }
        }
        StatusCode::NOT_FOUND => "GitHub 仓库或分支不存在，或令牌无权访问".into(),
        StatusCode::CONFLICT => "云端同步文件已被更新，请重新同步".into(),
        _ => {
            if message.is_empty() {
                format!("GitHub 请求失败（{}）", status.as_u16())
            } else {
                format!("GitHub 请求失败（{}）：{message}", status.as_u16())
            }
        }
    }
}

async fn ensure_repo(client: &Client, token: &str, repo: &str) -> R<String> {
    let response = auth_get(client, &format!("{API}/repos/{repo}"), token)
        .send()
        .await
        .map_err(request_error)?;
    let status = response.status();
    let body: Value = response.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        return Err(github_error(status, &body));
    }
    Ok(body
        .get("full_name")
        .and_then(Value::as_str)
        .unwrap_or(repo)
        .to_string())
}

async fn ensure_branch(client: &Client, token: &str, repo: &str, branch: &str) -> R<()> {
    let url = format!(
        "{API}/repos/{repo}/branches/{}",
        urlencoding::encode(branch)
    );
    let response = auth_get(client, &url, token)
        .send()
        .await
        .map_err(request_error)?;
    let status = response.status();
    let body: Value = response.json().await.unwrap_or_else(|_| json!({}));
    if status == StatusCode::NOT_FOUND {
        return Err(format!("GitHub 分支「{branch}」不存在，请检查分支名称"));
    }
    if !status.is_success() {
        return Err(github_error(status, &body));
    }
    Ok(())
}

async fn fetch_remote(
    client: &Client,
    token: &str,
    repo: &str,
    branch: &str,
    path: &str,
) -> R<Option<RemoteFile>> {
    let url = format!("{API}/repos/{repo}/contents/{}", encode_path(path));
    let response = auth_get(client, &url, token)
        .query(&[("ref", branch)])
        .send()
        .await
        .map_err(request_error)?;
    let status = response.status();
    let body: Value = response
        .json()
        .await
        .map_err(|_| "GitHub 返回数据格式无效".to_string())?;
    if status == StatusCode::NOT_FOUND {
        let branch_response = auth_get(
            client,
            &format!(
                "{API}/repos/{repo}/branches/{}",
                urlencoding::encode(branch)
            ),
            token,
        )
        .send()
        .await
        .map_err(request_error)?;
        let branch_status = branch_response.status();
        let branch_body: Value = branch_response.json().await.unwrap_or_else(|_| json!({}));
        if branch_status == StatusCode::NOT_FOUND {
            return Err(format!("GitHub 分支「{branch}」不存在，请检查分支名称"));
        }
        if !branch_status.is_success() {
            return Err(github_error(branch_status, &branch_body));
        }
        return Ok(None);
    }
    if !status.is_success() {
        return Err(github_error(status, &body));
    }
    if body.get("type").and_then(Value::as_str) == Some("dir") {
        return Err("同步路径指向文件夹，请填写 JSON 文件路径".into());
    }
    let size = body.get("size").and_then(Value::as_u64).unwrap_or(0) as usize;
    if size > MAX_REMOTE_FILE || size > TODO_LIMIT {
        return Err("云端同步文件超过 1 MB，请减小数据后再同步".into());
    }
    let sha = body
        .get("sha")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "GitHub 返回的同步文件缺少校验信息".to_string())?
        .to_string();
    let content = body.get("content").and_then(Value::as_str).unwrap_or("");
    let encoding = body.get("encoding").and_then(Value::as_str).unwrap_or("");
    if encoding != "base64" || content.is_empty() {
        if size == 0 {
            return Err("云端同步文件为空".into());
        }
        return Err("云端同步文件过大或响应格式异常，请保持在 1 MB 以内".into());
    }
    let cleaned: String = content.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = STANDARD
        .decode(cleaned.as_bytes())
        .map_err(|_| "云端同步文件解码失败".to_string())?;
    if bytes.len() > MAX_REMOTE_FILE || bytes.len() > TODO_LIMIT {
        return Err("云端同步文件超过 1 MB，请减小数据后再同步".into());
    }
    Ok(Some(RemoteFile { sha, bytes }))
}

fn parse_remote_file(remote: &RemoteFile) -> R<(Value, Option<String>)> {
    let raw: Value =
        serde_json::from_slice(&remote.bytes).map_err(|_| "云端同步文件不是有效的 JSON".to_string())?;
    parse_sync_file(&raw).map_err(|error| format!("云端同步文件格式无效：{error}"))
}

async fn put_file(
    client: &Client,
    token: &str,
    repo: &str,
    branch: &str,
    path: &str,
    sha: Option<&str>,
    file: &Value,
    message: &str,
) -> R<String> {
    let bytes = serde_json::to_vec_pretty(file).map_err(|_| "待办同步文件无法序列化".to_string())?;
    if bytes.len() > MAX_REMOTE_FILE {
        return Err("待办同步文件超过 GitHub Contents API 的 1 MB 限制，请减少数据后再同步".into());
    }
    let mut payload = json!({
        "message": message,
        "content": STANDARD.encode(&bytes),
        "branch": branch,
    });
    if let Some(sha) = sha {
        payload["sha"] = Value::String(sha.to_string());
    }
    let url = format!("{API}/repos/{repo}/contents/{}", encode_path(path));
    let response = client
        .put(url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .header("User-Agent", "XStar-Todo-Sync")
        .json(&payload)
        .send()
        .await
        .map_err(request_error)?;
    let status = response.status();
    let body: Value = response.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        return Err(github_error(status, &body));
    }
    body.pointer("/content/sha")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
        .ok_or_else(|| "GitHub 未返回文件校验信息".into())
}

fn configured_settings(host: &State<'_, Host>) -> R<SyncSettings> {
    let s = host.0.lock().map_err(|_| "状态锁定失败")?;
    check_allowed(&s)?;
    let settings = read_settings(&s.db)?.unwrap_or_default();
    if settings.token.is_empty()
        || settings.repo.is_empty()
        || settings.branch.is_empty()
        || settings.path.is_empty()
    {
        return Err("尚未配置 GitHub 同步，请先打开同步设置".into());
    }
    Ok(settings)
}

#[tauri::command]
pub fn todo_sync_get_config(host: State<'_, Host>) -> R<TodoSyncConfig> {
    let s = host.0.lock().map_err(|_| "状态锁定失败")?;
    check_allowed(&s)?;
    public_config(&s.db)
}

#[tauri::command]
pub fn todo_sync_save_config(
    host: State<'_, Host>,
    token: Option<String>,
    repo: String,
    branch: String,
    path: String,
) -> R<TodoSyncConfig> {
    let repo = normalize_repo(&repo)?;
    let branch = normalize_branch(&branch)?;
    let path = normalize_path(&path)?;
    let token_input = token.unwrap_or_default();
    let s = host.0.lock().map_err(|_| "状态锁定失败")?;
    check_allowed(&s)?;
    let existing = read_settings(&s.db)?.unwrap_or_default();
    let token = if token_input.trim().is_empty() {
        if existing.token.is_empty() {
            return Err("请输入 GitHub 令牌".into());
        }
        existing.token.clone()
    } else {
        normalize_token(&token_input)?
    };
    let target_changed = existing.repo != repo || existing.branch != branch || existing.path != path;
    let (last_sha, last_local_hash, last_sync_at) = if target_changed {
        (String::new(), String::new(), 0)
    } else {
        (existing.last_sha, existing.last_local_hash, existing.last_sync_at)
    };
    s.db.execute(
        "INSERT OR REPLACE INTO todo_sync(id,token,repo,branch,path,last_sha,last_local_hash,last_sync_at) VALUES(1,?,?,?,?,?,?,?)",
        params![token, repo, branch, path, last_sha, last_local_hash, last_sync_at],
    )
    .map_err(|_| "保存待办同步设置失败")?;
    public_config(&s.db)
}

#[tauri::command]
pub async fn todo_sync_test_connection(
    host: State<'_, Host>,
    token: Option<String>,
    repo: String,
    branch: String,
    path: String,
) -> R<String> {
    let repo = normalize_repo(&repo)?;
    let branch = normalize_branch(&branch)?;
    let _path = normalize_path(&path)?;
    let stored_token = {
        let s = host.0.lock().map_err(|_| "状态锁定失败")?;
        check_allowed(&s)?;
        read_settings(&s.db)?.unwrap_or_default().token
    };
    let token = if token.as_deref().unwrap_or("").trim().is_empty() {
        if stored_token.is_empty() {
            return Err("请输入 GitHub 令牌".into());
        }
        stored_token
    } else {
        normalize_token(token.as_deref().unwrap_or(""))?
    };
    let client = client()?;
    let full_name = ensure_repo(&client, &token, &repo).await?;
    ensure_branch(&client, &token, &repo, &branch).await?;
    Ok(format!("连接成功：{full_name} · 分支 {branch}"))
}

#[tauri::command]
pub async fn todo_sync_run(host: State<'_, Host>, state: Value) -> R<TodoSyncOutcome> {
    let state = normalize_state(&state)?;
    let local_hash = fingerprint(&state);
    let settings = configured_settings(&host)?;
    let client = client()?;
    let remote = fetch_remote(
        &client,
        &settings.token,
        &settings.repo,
        &settings.branch,
        &settings.path,
    )
    .await?;
    let now = now_secs();
    match remote {
        None => {
            let file = build_sync_file(&state, now);
            let sha = put_file(
                &client,
                &settings.token,
                &settings.repo,
                &settings.branch,
                &settings.path,
                None,
                &file,
                "XStar 待办同步",
            )
            .await?;
            {
                let s = host.0.lock().map_err(|_| "状态锁定失败")?;
                save_sync_meta(&s.db, &sha, &local_hash, now)?;
            }
            Ok(TodoSyncOutcome {
                action: "uploaded".into(),
                data: None,
                sha: Some(sha),
                remote_exported_at: None,
            })
        }
        Some(remote) => {
            let (remote_data, exported_at) = parse_remote_file(&remote)?;
            let remote_hash = fingerprint(&remote_data);
            let local_unchanged =
                !settings.last_local_hash.is_empty() && settings.last_local_hash == local_hash;
            let remote_unchanged =
                !settings.last_sha.is_empty() && settings.last_sha == remote.sha;
            if remote_hash == local_hash || (local_unchanged && remote_unchanged) {
                let s = host.0.lock().map_err(|_| "状态锁定失败")?;
                save_sync_meta(&s.db, &remote.sha, &local_hash, now)?;
                Ok(TodoSyncOutcome {
                    action: "up_to_date".into(),
                    data: None,
                    sha: Some(remote.sha),
                    remote_exported_at: exported_at,
                })
            } else if local_unchanged {
                Ok(TodoSyncOutcome {
                    action: "downloaded".into(),
                    data: Some(remote_data),
                    sha: Some(remote.sha),
                    remote_exported_at: exported_at,
                })
            } else if remote_unchanged {
                let file = build_sync_file(&state, now);
                let sha = put_file(
                    &client,
                    &settings.token,
                    &settings.repo,
                    &settings.branch,
                    &settings.path,
                    Some(&remote.sha),
                    &file,
                    "XStar 待办同步",
                )
                .await?;
                {
                    let s = host.0.lock().map_err(|_| "状态锁定失败")?;
                    save_sync_meta(&s.db, &sha, &local_hash, now)?;
                }
                Ok(TodoSyncOutcome {
                    action: "uploaded".into(),
                    data: None,
                    sha: Some(sha),
                    remote_exported_at: None,
                })
            } else {
                Ok(TodoSyncOutcome {
                    action: "conflict".into(),
                    data: None,
                    sha: Some(remote.sha),
                    remote_exported_at: exported_at,
                })
            }
        }
    }
}

#[tauri::command]
pub async fn todo_sync_upload(host: State<'_, Host>, state: Value) -> R<TodoSyncOutcome> {
    let state = normalize_state(&state)?;
    let local_hash = fingerprint(&state);
    let settings = configured_settings(&host)?;
    let client = client()?;
    let remote = fetch_remote(
        &client,
        &settings.token,
        &settings.repo,
        &settings.branch,
        &settings.path,
    )
    .await?;
    let existing_sha = remote.as_ref().map(|file| file.sha.clone());
    let now = now_secs();
    let file = build_sync_file(&state, now);
    let sha = put_file(
        &client,
        &settings.token,
        &settings.repo,
        &settings.branch,
        &settings.path,
        existing_sha.as_deref(),
        &file,
        "XStar 待办同步（覆盖云端）",
    )
    .await?;
    {
        let s = host.0.lock().map_err(|_| "状态锁定失败")?;
        save_sync_meta(&s.db, &sha, &local_hash, now)?;
    }
    Ok(TodoSyncOutcome {
        action: "uploaded".into(),
        data: None,
        sha: Some(sha),
        remote_exported_at: None,
    })
}

#[tauri::command]
pub async fn todo_sync_download(host: State<'_, Host>) -> R<TodoSyncOutcome> {
    let settings = configured_settings(&host)?;
    let client = client()?;
    let remote = fetch_remote(
        &client,
        &settings.token,
        &settings.repo,
        &settings.branch,
        &settings.path,
    )
    .await?
    .ok_or_else(|| "云端还没有同步文件，请先上传本地数据".to_string())?;
    let (data, exported_at) = parse_remote_file(&remote)?;
    Ok(TodoSyncOutcome {
        action: "downloaded".into(),
        data: Some(data),
        sha: Some(remote.sha),
        remote_exported_at: exported_at,
    })
}

#[tauri::command]
pub fn todo_sync_mark_synced(host: State<'_, Host>, state: Value, sha: String) -> R<TodoSyncConfig> {
    let state = normalize_state(&state)?;
    let sha = sha.trim();
    if sha.is_empty() || sha.len() > 128 {
        return Err("缺少云端文件校验信息".into());
    }
    let local_hash = fingerprint(&state);
    let s = host.0.lock().map_err(|_| "状态锁定失败")?;
    check_allowed(&s)?;
    let settings = read_settings(&s.db)?.unwrap_or_default();
    if settings.token.is_empty() || settings.repo.is_empty() {
        return Err("尚未配置 GitHub 同步".into());
    }
    let now = now_secs();
    save_sync_meta(&s.db, sha, &local_hash, now)?;
    public_config(&s.db)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_sync_target_fields() {
        assert_eq!(normalize_repo(" owner/repo ").unwrap(), "owner/repo");
        assert!(normalize_repo("owner").is_err());
        assert!(normalize_repo("owner/repo/extra").is_err());
        assert!(normalize_repo("owner/../repo").is_err());
        assert_eq!(normalize_branch("").unwrap(), "main");
        assert_eq!(normalize_branch(" feature/todo ").unwrap(), "feature/todo");
        assert!(normalize_branch("../bad").is_err());
        assert_eq!(
            normalize_path("/data\\todo-sync.json").unwrap(),
            "data/todo-sync.json"
        );
        assert!(normalize_path("../todo.json").is_err());
        assert!(normalize_path("todo.txt").is_err());
        assert!(normalize_token(" ghp_test ").is_ok());
        assert!(normalize_token("two words").is_err());
        assert!(normalize_token("").is_err());
    }

    #[test]
    fn parses_only_task_state_and_ignores_widgets_in_fingerprint() {
        let fixture = json!({
            "format": "xstar.todo",
            "version": 1,
            "exportedAt": "2026-01-01T00:00:00Z",
            "projects": [{
                "id": "inbox", "name": "收件箱", "color": "#38bdf8",
                "statuses": [
                    {"id": "s1", "name": "待办", "color": "#60a5fa", "isDone": false},
                    {"id": "s2", "name": "已完成", "color": "#34d399", "isDone": true}
                ]
            }],
            "todos": [{
                "id": "t1", "title": "任务", "notes": "", "projectId": "inbox", "statusId": "s1",
                "priority": "none", "startDate": null, "dueDate": null, "position": 0,
                "previousStatusId": null, "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z"
            }]
        });
        let (data, exported) = parse_sync_file(&fixture).unwrap();
        assert_eq!(exported.as_deref(), Some("2026-01-01T00:00:00Z"));
        assert!(data.get("widgets").is_none());
        let same = normalize_state(&json!({
            "projects": data["projects"], "todos": data["todos"],
            "widgets": [{"id": "w1", "type": "list", "projectId": "all"}]
        }))
        .unwrap();
        assert_eq!(fingerprint(&data), fingerprint(&same));
        let mut bad = fixture.clone();
        bad["format"] = json!("other");
        assert!(parse_sync_file(&bad).is_err());
    }

    #[test]
    fn iso_timestamp_is_utc() {
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_utc(1_767_225_600), "2026-01-01T00:00:00Z");
    }
}
