use image::ImageFormat;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const MAX_EDGE: u32 = 2000;
const MAX_BYTES: usize = 8 * 1024 * 1024;
const KINDS: [(&str, &str); 4] = [("image/png", "png"), ("image/jpeg", "jpg"), ("image/webp", "webp"), ("image/gif", "gif")];

fn run(cmd: &str, args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then_some(out.stdout)
}

fn pick(types: &[u8]) -> Option<(&'static str, &'static str)> {
    let listed = String::from_utf8_lossy(types);
    KINDS.iter().find(|(mime, _)| listed.lines().any(|l| l.trim() == *mime)).copied()
}

pub fn clipboard_image() -> Result<Vec<u8>, String> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        if let Some((mime, _)) = run("wl-paste", &["--list-types"]).as_deref().and_then(pick) {
            if let Some(bytes) = run("wl-paste", &["--no-newline", "--type", mime]).filter(|b| !b.is_empty()) {
                return Ok(bytes);
            }
        }
    }
    if std::env::var_os("DISPLAY").is_some() {
        if let Some((mime, _)) = run("xclip", &["-selection", "clipboard", "-t", "TARGETS", "-o"]).as_deref().and_then(pick) {
            if let Some(bytes) = run("xclip", &["-selection", "clipboard", "-t", mime, "-o"]).filter(|b| !b.is_empty()) {
                return Ok(bytes);
            }
        }
    }
    if cfg!(target_os = "macos") {
        if let Some(bytes) = run("pngpaste", &["-"]).filter(|b| !b.is_empty()) {
            return Ok(bytes);
        }
    }
    if std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_none() && !cfg!(target_os = "macos") {
        return Err("no clipboard on this machine (over ssh?): paste the image file path instead".into());
    }
    Err("no image in the clipboard".into())
}

fn unquote(token: &str) -> String {
    let t = token.trim().trim_matches(|c| c == '\'' || c == '"');
    let t = t.strip_prefix("file://").unwrap_or(t);
    let bytes = t.as_bytes();
    let mut raw: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(v) = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                raw.push(v);
                i += 3;
                continue;
            }
        }
        raw.push(bytes[i]);
        i += 1;
    }
    let out = String::from_utf8_lossy(&raw).to_string();
    out.replace("\\ ", " ")
}

fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let mut current = String::new();
        let mut quote: Option<char> = None;
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            match (c, quote) {
                ('\\', None) if chars.peek() == Some(&' ') => {
                    current.push_str("\\ ");
                    chars.next();
                }
                ('\'' | '"', None) => quote = Some(c),
                (c, Some(q)) if c == q => quote = None,
                (' ', None) => {
                    if !current.is_empty() {
                        out.push(std::mem::take(&mut current));
                    }
                }
                _ => current.push(c),
            }
        }
        if !current.is_empty() {
            out.push(current);
        }
    }
    out
}

fn is_image(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif") && path.is_file()
}

pub fn image_paths(text: &str) -> Option<Vec<PathBuf>> {
    let found: Vec<PathBuf> = tokens(text).iter().map(|t| PathBuf::from(unquote(t))).collect();
    (!found.is_empty() && found.len() <= 8 && found.iter().all(|p| is_image(p))).then_some(found)
}

pub fn prepare(bytes: Vec<u8>) -> Result<(Vec<u8>, &'static str), String> {
    let format = image::guess_format(&bytes).map_err(|_| "that is not an image".to_string())?;
    let ext = match format {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpg",
        ImageFormat::WebP => "webp",
        ImageFormat::Gif => "gif",
        _ => "",
    };
    let img = image::load_from_memory(&bytes).map_err(|e| format!("the image did not open: {e}"))?;
    if !ext.is_empty() && img.width().max(img.height()) <= MAX_EDGE && bytes.len() <= MAX_BYTES {
        return Ok((bytes, ext));
    }
    let img = if img.width().max(img.height()) > MAX_EDGE { img.thumbnail(MAX_EDGE, MAX_EDGE) } else { img };
    let mut png = Vec::new();
    img.write_to(&mut Cursor::new(&mut png), ImageFormat::Png).map_err(|e| e.to_string())?;
    if png.len() <= MAX_BYTES {
        return Ok((png, "png"));
    }
    let mut jpg = Vec::new();
    img.to_rgb8().write_to(&mut Cursor::new(&mut jpg), ImageFormat::Jpeg).map_err(|e| e.to_string())?;
    Ok((jpg, "jpg"))
}

pub fn upload(name: &str, place: &str, file: &str, bytes: &[u8]) -> Result<String, String> {
    let where_ = if place == "cloud" { "cloud" } else { "local" };
    let path = format!("/api/attachment?name={}&where={where_}&file={}", crate::seat::encode(name), crate::seat::encode(file));
    let reply = crate::api::post_bytes(&crate::paths::hive_socket(), &path, bytes)?;
    reply.get("path").and_then(serde_json::Value::as_str).map(str::to_string).ok_or_else(|| "the hive kept no path for the image".into())
}

pub fn attach_clipboard(name: &str, place: &str) -> Result<String, String> {
    let (bytes, ext) = prepare(clipboard_image()?)?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    upload(name, place, &format!("pasted-{stamp}.{ext}"), &bytes)
}

pub fn attach_file(name: &str, place: &str, file: &Path) -> Result<String, String> {
    let raw = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let (bytes, ext) = prepare(raw)?;
    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
    upload(name, place, &format!("{stem}.{ext}"), &bytes)
}

pub fn mark(n: usize) -> String {
    format!("[Image #{n}]")
}

pub fn finish(text: &str, attached: &[String]) -> (String, Vec<String>) {
    let mut kept: Vec<String> = Vec::new();
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("[Image #") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 8..];
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        let closes = after[digits.len()..].starts_with(']');
        let n: usize = digits.parse().unwrap_or(0);
        if closes && n >= 1 && n <= attached.len() {
            let path = &attached[n - 1];
            let index = match kept.iter().position(|p| p == path) {
                Some(i) => i,
                None => {
                    kept.push(path.clone());
                    kept.len() - 1
                }
            };
            out.push_str(&mark(index + 1));
            rest = &after[digits.len() + 1..];
        } else {
            out.push_str("[Image #");
            rest = after;
        }
    }
    out.push_str(rest);
    (out, kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renumbers_the_marks_that_stay() {
        let attached = vec!["/a.png".to_string(), "/b.png".to_string(), "/c.png".to_string()];
        let (text, images) = finish("look [Image #3] and [Image #1] not [Image #9]", &attached);
        assert_eq!(text, "look [Image #1] and [Image #2] not [Image #9]");
        assert_eq!(images, vec!["/c.png".to_string(), "/a.png".to_string()]);
        let (text, images) = finish("nothing", &attached);
        assert_eq!(text, "nothing");
        assert!(images.is_empty());
    }

    #[test]
    fn reads_pasted_image_paths() {
        let dir = std::env::temp_dir().join(format!("hive-tui-paste-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let one = dir.join("a shot.png");
        let two = dir.join("b.jpg");
        std::fs::write(&one, b"x").unwrap();
        std::fs::write(&two, b"x").unwrap();
        let escaped = format!("{} {}", one.display().to_string().replace(' ', "\\ "), two.display());
        assert_eq!(image_paths(&escaped), Some(vec![one.clone(), two.clone()]));
        let uri = format!("file://{}", one.display().to_string().replace(' ', "%20"));
        assert_eq!(image_paths(&uri), Some(vec![one.clone()]));
        assert_eq!(image_paths(&format!("'{}'", one.display())), Some(vec![one.clone()]));
        assert_eq!(image_paths("just some words"), None);
        assert_eq!(image_paths(&format!("see {}", two.display())), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shrinks_wide_images() {
        let img = image::DynamicImage::new_rgb8(3000, 1000);
        let mut png = Vec::new();
        img.write_to(&mut Cursor::new(&mut png), ImageFormat::Png).unwrap();
        let (out, ext) = prepare(png).unwrap();
        assert_eq!(ext, "png");
        let back = image::load_from_memory(&out).unwrap();
        assert_eq!(back.width(), 2000);
    }
}
