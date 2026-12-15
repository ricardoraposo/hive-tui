use crate::paths;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tungstenite::Message;

const WAIT: Duration = Duration::from_secs(20);

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn verdict(value: Value) -> Result<Value, String> {
    if value.get("ok").and_then(Value::as_bool) == Some(false) {
        let error = value.get("error").and_then(Value::as_str).unwrap_or("the chat refused it");
        return Err(error.to_string());
    }
    Ok(value)
}

pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn shell_event_of(value: &Value, cid: &str) -> Option<Value> {
    if let Some(batch) = value.as_array() {
        return batch.iter().find_map(|one| shell_event_of(one, cid));
    }
    let event = value.get("event").unwrap_or(value);
    (event.get("subtype").and_then(Value::as_str) == Some("shell") && event.get("cid").and_then(Value::as_str) == Some(cid)).then(|| event.clone())
}

fn last_seq(name: &str) -> u64 {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(paths::events_file(name)) else { return 0 };
    let size = file.metadata().map(|m| m.len()).unwrap_or(0);
    if file.seek(SeekFrom::Start(size.saturating_sub(65536))).is_err() {
        return 0;
    }
    let mut tail = String::new();
    let mut raw = Vec::new();
    if file.read_to_end(&mut raw).is_err() {
        return 0;
    }
    tail.push_str(&String::from_utf8_lossy(&raw));
    tail.lines()
        .rev()
        .find_map(|line| serde_json::from_str::<Value>(line).ok().and_then(|v| v.get("seq").and_then(Value::as_u64)))
        .unwrap_or(0)
}

fn through_hive(name: &str, place: &str, cmd: Value) -> Result<Value, String> {
    through_hive_waiting(name, place, cmd, false)
}

fn through_hive_waiting(name: &str, place: &str, cmd: Value, wait_shell: bool) -> Result<Value, String> {
    let cid = cmd.get("cid").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| format!("tui-{}", now_ms()));
    through_hive_as(name, place, cmd, wait_shell, cid)
}

fn through_hive_as(name: &str, place: &str, mut cmd: Value, wait_shell: bool, cid: String) -> Result<Value, String> {
    let stream = UnixStream::connect(paths::hive_socket()).map_err(|e| format!("no hive answers: {e}"))?;
    stream.set_read_timeout(Some(Duration::from_millis(500))).ok();
    let where_ = if place == "cloud" { "cloud" } else { "local" };
    let from = if where_ == "local" { last_seq(name) } else { 0 };
    let url = format!("ws://app/events?name={}&where={where_}&from={from}&window=tail&turns=1", encode(name));
    let (mut ws, _) = tungstenite::client::client(url.as_str(), stream).map_err(|e| format!("the hive did not open the chat: {e}"))?;
    cmd["cid"] = json!(cid);
    ws.send(Message::text(cmd.to_string())).map_err(|e| e.to_string())?;
    let began = Instant::now();
    let limit = if wait_shell { Duration::from_secs(130) } else { WAIT };
    let mut replied = false;
    while began.elapsed() < limit {
        match ws.read() {
            Ok(Message::Text(text)) => {
                for line in text.lines() {
                    let Ok(value) = serde_json::from_str::<Value>(line) else { continue };
                    if replied {
                        if let Some(event) = shell_event_of(&value, &cid) {
                            let _ = ws.close(None);
                            return Ok(event);
                        }
                        continue;
                    }
                    if value.get("cid").and_then(Value::as_str) == Some(cid.as_str()) {
                        if let Some(reply) = value.get("bridge_reply") {
                            let answer = verdict(reply.clone())?;
                            if wait_shell {
                                replied = true;
                                continue;
                            }
                            let _ = ws.close(None);
                            return Ok(answer);
                        }
                    }
                    if value.get("cid").is_some_and(Value::is_null) {
                        if let Some(reply) = value.get("bridge_reply") {
                            if reply.get("ok").and_then(Value::as_bool) == Some(false) {
                                return verdict(reply.clone());
                            }
                        }
                    }
                }
            }
            Ok(Message::Close(_)) => return Err("the hive closed the chat before answering".into()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("the chat did not answer in time".into())
}

pub fn direct(name: &str, cmd: Value) -> Result<Value, String> {
    let path = paths::seat_socket(name);
    let mut stream = UnixStream::connect(&path).map_err(|e| format!("{name} is not listening: {e}"))?;
    stream.set_read_timeout(Some(Duration::from_secs(8))).ok();
    stream.write_all(format!("{cmd}\n").as_bytes()).map_err(|e| e.to_string())?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).map_err(|e| e.to_string())?;
    let value: Value = serde_json::from_str(reply.trim()).map_err(|_| "the chat answered with something unreadable".to_string())?;
    verdict(value)
}

fn command(name: &str, place: &str, cmd: Value) -> Result<Value, String> {
    match through_hive(name, place, cmd.clone()) {
        Ok(v) => Ok(v),
        Err(e) if place != "cloud" && (e.starts_with("no hive answers") || e.starts_with("the hive did not open")) => direct(name, cmd),
        Err(e) => Err(e),
    }
}

pub fn new_cid() -> String {
    format!("tui-{}-{}", now_ms(), std::process::id())
}

pub fn say(name: &str, place: &str, text: &str) -> Result<(), String> {
    command(name, place, json!({ "type": "say", "text": text })).map(|_| ())
}

pub fn say_as(name: &str, place: &str, text: &str, cid: &str, images: &[String]) -> Result<Value, String> {
    command(name, place, json!({ "type": "say", "text": text, "cid": cid, "images": images }))
}

pub fn say_now(name: &str, place: &str, cid: &str) -> Result<(), String> {
    command(name, place, json!({ "type": "saynow", "target": cid })).map(|_| ())
}

pub fn unsay(name: &str, place: &str, cid: &str) -> Result<(), String> {
    command(name, place, json!({ "type": "unsay", "target": cid })).map(|_| ())
}

pub fn interrupt(name: &str, place: &str) -> Result<(), String> {
    command(name, place, json!({ "type": "interrupt", "sent": now_ms() })).map(|_| ())
}

pub fn answer(name: &str, place: &str, id: &str, answers: &BTreeMap<String, String>) -> Result<(), String> {
    command(name, place, json!({ "type": "answer", "id": id, "answers": answers })).map(|_| ())
}

pub fn shell(name: &str, place: &str, line: &str, quiet: bool) -> Result<Option<Value>, String> {
    let cmd = json!({ "type": "shell", "command": line, "quiet": quiet });
    if quiet {
        return through_hive_waiting(name, place, cmd, true).map(Some);
    }
    through_hive(name, place, cmd).map(|_| None)
}

pub fn control(name: &str, place: &str, op: &str, extra: Value) -> Result<Value, String> {
    let mut cmd = json!({ "type": "control", "op": op });
    if let (Some(target), Value::Object(more)) = (cmd.as_object_mut(), extra) {
        target.extend(more);
    }
    command(name, place, cmd).map(|reply| reply.get("data").cloned().unwrap_or(Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;
    use std::thread;

    #[test]
    fn the_seat_socket_takes_one_json_line() {
        let dir = std::env::temp_dir().join(format!("hive-tui-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sock")).unwrap();
        unsafe { std::env::set_var("HIVE_STATE_DIR", &dir) };
        let listener = UnixListener::bind(dir.join("sock").join("fake.sock")).unwrap();
        let server = thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..2 {
                let (stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let cmd: Value = serde_json::from_str(&line).unwrap();
                let reply = if seen.len() == 1 { r#"{"ok":false,"error":"nothing to stop"}"# } else { r#"{"ok":true}"# };
                (&stream).write_all(format!("{reply}\n").as_bytes()).unwrap();
                seen.push(cmd);
            }
            seen
        });
        direct("fake", json!({ "type": "say", "text": "oi" })).unwrap();
        assert_eq!(direct("fake", json!({ "type": "interrupt" })).unwrap_err(), "nothing to stop");
        let seen = server.join().unwrap();
        assert_eq!(seen[0]["text"], "oi");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn names_go_safe_in_the_url() {
        assert_eq!(encode("a b/c"), "a%20b%2Fc");
    }
}
