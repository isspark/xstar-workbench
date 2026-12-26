//! Debug-build-only localhost bridge used by the automated UI/regression tests.
//! Compiled out of release builds.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

fn write_report(report_path: &str, body: &str) {
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(report_path)
    {
        let _ = writeln!(file, "{}", body.trim());
    }
}

fn handle_http(mut stream: TcpStream, report_path: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end;
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
                    header_end = pos + 4;
                    break;
                }
                if buf.len() > 1024 * 1024 {
                    return;
                }
            }
            Err(_) => return,
        }
    }
    let headers = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let content_length = headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("content-length") {
                value.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0);
    while buf.len() < header_end + content_length {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
    }
    let body = String::from_utf8_lossy(&buf[header_end..buf.len().min(header_end + content_length)]);
    if headers.starts_with("POST ") || headers.starts_with("post ") {
        write_report(report_path, &body);
        let _ = stream.write_all(
            b"HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
    } else {
        let _ = stream.write_all(
            b"HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
        );
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|window| window == needle)
}

fn handle_command(app: &AppHandle, line: &str, port: u16) -> Value {
    let value: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(error) => return json!({"ok": false, "error": error.to_string()}),
    };
    let id = value.get("id").cloned().unwrap_or(Value::Null);
    match value.get("cmd").and_then(Value::as_str) {
        Some("windows") => {
            let mut windows = Vec::new();
            for (label, window) in app.webview_windows() {
                let position = window.outer_position().ok();
                let size = window.outer_size().ok();
                windows.push(json!({
                    "label": label,
                    "hwnd": window.hwnd().ok().map(|handle| handle.0 as isize),
                    "visible": window.is_visible().unwrap_or(false),
                    "minimized": window.is_minimized().unwrap_or(false),
                    "url": window.url().ok().map(|url| url.to_string()),
                    "x": position.map(|p| p.x),
                    "y": position.map(|p| p.y),
                    "width": size.map(|s| s.width),
                    "height": size.map(|s| s.height),
                }));
            }
            json!({"ok": true, "id": id, "windows": windows})
        }
        Some("eval") => {
            let label = value.get("label").and_then(Value::as_str).unwrap_or("main");
            let script = match value.get("js").and_then(Value::as_str) {
                Some(script) => script,
                None => return json!({"ok": false, "id": id, "error": "missing js"}),
            };
            let report_id = value
                .get("report_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let Some(window) = app.get_webview_window(label) else {
                return json!({"ok": false, "id": id, "error": format!("missing window {label}")});
            };
            let wrapped = format!(
                r#"(async()=>{{const __id={report_id:?};try{{const __result=await (async()=>{{{script}}})();await fetch('http://127.0.0.1:{port}/report',{{method:'POST',mode:'no-cors',body:JSON.stringify({{id:__id,ok:true,result:__result}})}});}}catch(e){{try{{await fetch('http://127.0.0.1:{port}/report',{{method:'POST',mode:'no-cors',body:JSON.stringify({{id:__id,ok:false,error:String(e),stack:e&&e.stack}})}});}}catch(_){{}}}}}})()"#,
                report_id = report_id,
                port = port,
            );
            if let Err(error) = window.eval(&wrapped) {
                return json!({"ok": false, "id": id, "error": error.to_string()});
            }
            json!({"ok": true, "id": id, "report_id": report_id})
        }
        Some("quit") => {
            app.exit(0);
            json!({"ok": true, "id": id})
        }
        Some("emit") => {
            let event = value.get("event").and_then(Value::as_str).unwrap_or("");
            let payload = value.get("payload").cloned().unwrap_or(Value::Null);
            // Helper for tests that need to trigger a frontend listener.
            let _ = app.emit(event, payload);
            json!({"ok": true, "id": id})
        }
        _ => json!({"ok": false, "id": id, "error": "unknown command"}),
    }
}

pub fn start(app: AppHandle, port: u16) {
    let report_path = std::env::var("XSTAR_TEST_REPORT")
        .unwrap_or_else(|_| ".tools/test-reports.ndjson".to_string());
    std::thread::spawn(move || {
        let listener = match TcpListener::bind(("127.0.0.1", port)) {
            Ok(listener) => listener,
            Err(error) => {
                eprintln!("test bridge bind failed: {error}");
                return;
            }
        };
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let app = app.clone();
            let report_path = report_path.clone();
            std::thread::spawn(move || {
                let Ok(peek_stream) = stream.try_clone() else {
                    return;
                };
                let mut prefix = [0u8; 8];
                let n = peek_stream.peek(&mut prefix).unwrap_or(0);
                if n > 0 && (prefix[..n].starts_with(b"POST") || prefix[..n].starts_with(b"GET") || prefix[..n].starts_with(b"OPTIONS")) {
                    handle_http(stream, &report_path);
                    return;
                }
                let Ok(read_stream) = stream.try_clone() else {
                    return;
                };
                let mut reader = BufReader::new(read_stream);
                let mut writer = stream;
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let response = handle_command(&app, trimmed, port);
                    let _ = writeln!(writer, "{}", response);
                    let _ = writer.flush();
                }
            });
        }
    });
}
