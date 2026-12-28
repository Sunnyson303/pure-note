//! 内嵌 web/dist、SPA 回退、把已保存主题注入 <html data-pref>。

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;

use pure_note_core::{ACCENTS, THEMES};

use crate::AppState;

#[derive(RustEmbed)]
#[folder = "../../web/dist"]
struct Assets;

pub fn inject_theme(html: &str, theme: &str) -> String {
    if !THEMES.contains(&theme) {
        return html.to_string();
    }
    let needle = "<html lang=\"zh-CN\">";
    html.replacen(
        needle,
        &format!("<html lang=\"zh-CN\" data-pref=\"{theme}\">"),
        1,
    )
}

/// 把已保存的主题色写进 <html data-accent>，首屏由 theme-init.js 直接读取。
pub fn inject_accent(html: &str, accent: &str) -> String {
    if !ACCENTS.contains(&accent) {
        return html.to_string();
    }
    let needle = "<html lang=\"zh-CN\"";
    html.replacen(needle, &format!("{needle} data-accent=\"{accent}\""), 1)
}

fn plain(status: StatusCode, message: &'static str) -> Response {
    (status, message).into_response()
}

fn static_response(path: &str, bytes: Vec<u8>, kind: &'static str) -> Response {
    let mime = mime_guess::from_path(path).first_raw().unwrap_or(kind);
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let mut res = Response::new(Body::from(bytes));
    res.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(mime).unwrap_or(HeaderValue::from_static(kind)),
    );
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    res
}

fn index(state: &AppState) -> Response {
    let Some(file) = Assets::get("index.html") else {
        return plain(StatusCode::NOT_FOUND, "前端资源未构建，请先运行 pnpm build");
    };
    let html = String::from_utf8_lossy(&file.data).to_string();
    let html = inject_theme(&html, &state.store.get_theme());
    let html = inject_accent(&html, &state.store.get_accent());
    static_response("index.html", html.into_bytes(), "text/html")
}

pub async fn serve(State(state): State<AppState>, uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") {
        return plain(StatusCode::NOT_FOUND, "not found");
    }
    if path.is_empty() || path == "index.html" {
        return index(&state);
    }
    if let Some(file) = Assets::get(path) {
        return static_response(path, file.data.into_owned(), "application/octet-stream");
    }
    let last = path.rsplit('/').next().unwrap_or("");
    if last.contains('.') {
        return plain(StatusCode::NOT_FOUND, "not found");
    }
    index(&state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_is_injected_only_for_known_values() {
        let html = "<html lang=\"zh-CN\"><body></body></html>";
        assert!(inject_theme(html, "dark").contains("<html lang=\"zh-CN\" data-pref=\"dark\">"));
        assert_eq!(inject_theme(html, "weird"), html);
        assert!(!inject_theme(html, "system").contains("weird"));
    }

    #[test]
    fn accent_is_injected_only_for_known_values() {
        let html = "<html lang=\"zh-CN\"><body></body></html>";
        assert!(inject_accent(html, "green").contains("data-accent=\"green\""));
        assert_eq!(inject_accent(html, "teal"), html);
        let themed = inject_theme(html, "dark");
        assert!(inject_accent(&themed, "purple").contains("data-accent=\"purple\""));
        assert!(inject_accent(&themed, "purple").contains("data-pref=\"dark\""));
    }
}
