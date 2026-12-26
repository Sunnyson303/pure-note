//! 只监听回环地址；桌面端的"本机浏览器访问"固定端口启停。

use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use pure_note_core::{Settings, Store, DEFAULT_BROWSER_PORT};

use crate::{build_router, AppState};

pub const STOP_GRACE: Duration = Duration::from_secs(2);

/// 绑定 127.0.0.1:<port>，并尽力绑定同端口的 [::1]（失败忽略）。
pub async fn bind_loopback(port: u16) -> std::io::Result<Vec<TcpListener>> {
    let v4 = TcpListener::bind(("127.0.0.1", port)).await?;
    let bound = v4.local_addr()?.port();
    let mut listeners = vec![v4];
    if let Ok(v6) = TcpListener::bind(("::1", bound)).await {
        listeners.push(v6);
    }
    Ok(listeners)
}

/// 在多个监听器上跑同一份路由；`signal` 完成后优雅退出。
pub async fn serve_many<F>(listeners: Vec<TcpListener>, state: AppState, signal: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    let (tx, rx) = watch::channel(false);
    let mut handles = Vec::new();
    for listener in listeners {
        let app = build_router(state.clone());
        let mut rx = rx.clone();
        handles.push(tokio::spawn(async move {
            let served = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = rx.wait_for(|v| *v).await;
                })
                .await;
            if let Err(e) = served {
                tracing::error!("HTTP 服务错误: {e}");
            }
        }));
    }
    signal.await;
    let _ = tx.send(true);
    for handle in handles {
        let _ = handle.await;
    }
}

#[derive(Debug)]
pub enum AccessError {
    BadPort,
    Bind { port: u16, reason: String },
    Save,
}

impl AccessError {
    pub fn status(&self) -> u16 {
        match self {
            AccessError::BadPort => 400,
            AccessError::Bind { .. } => 409,
            AccessError::Save => 500,
        }
    }

    pub fn message(&self) -> String {
        match self {
            AccessError::BadPort => "端口需要在 1024 到 65535 之间。".to_string(),
            AccessError::Bind { port, reason } => {
                format!("端口 {port} 无法使用：{reason}。可换一个端口再试")
            }
            AccessError::Save => "设置保存失败".to_string(),
        }
    }
}

pub struct AccessInfo {
    pub enabled: bool,
    pub port: u16,
    pub url: Option<String>,
    pub error: Option<String>,
}

struct Running {
    port: u16,
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

#[derive(Default)]
struct Inner {
    running: Option<Running>,
    last_error: Option<String>,
}

pub struct BrowserAccess {
    dir: PathBuf,
    store: Arc<Store>,
    max_upload_bytes: usize,
    inner: Mutex<Inner>,
}

impl BrowserAccess {
    pub fn new(dir: PathBuf, store: Arc<Store>, max_upload_bytes: usize) -> Self {
        BrowserAccess {
            dir,
            store,
            max_upload_bytes,
            inner: Mutex::new(Inner::default()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set_error(&self, message: String) {
        self.lock().last_error = Some(message);
    }

    fn clear_error(&self) {
        self.lock().last_error = None;
    }

    pub fn info(&self) -> AccessInfo {
        let inner = self.lock();
        let running_port = inner.running.as_ref().map(|r| r.port);
        let enabled = running_port.is_some();
        let port = running_port.unwrap_or_else(|| {
            Settings::load(&self.dir)
                .map(|s| s.browser_port)
                .unwrap_or(DEFAULT_BROWSER_PORT)
        });
        AccessInfo {
            enabled,
            port,
            url: running_port.map(|p| format!("http://localhost:{p}")),
            error: inner.last_error.clone(),
        }
    }

    fn spawn_server(
        self: &Arc<Self>,
        listeners: Vec<TcpListener>,
        port: u16,
        stop: watch::Sender<bool>,
    ) -> JoinHandle<()> {
        let state = AppState {
            store: self.store.clone(),
            port,
            access: Some(self.clone()),
            access_writable: false,
            manage_allowed: false,
            max_upload_bytes: self.max_upload_bytes,
        };
        let mut rx = stop.subscribe();
        tokio::spawn(async move {
            serve_many(listeners, state, async move {
                let _ = rx.wait_for(|v| *v).await;
            })
            .await;
        })
    }

    async fn bring_up(self: &Arc<Self>, port: u16) -> Result<(), AccessError> {
        let listeners = bind_loopback(port).await.map_err(|e| AccessError::Bind {
            port,
            reason: e.to_string(),
        })?;
        let (stop, _rx) = watch::channel(false);
        let task = self.spawn_server(listeners, port, stop.clone());
        self.lock().running = Some(Running { port, stop, task });
        Ok(())
    }

    async fn take_down(&self) {
        let running = self.lock().running.take();
        if let Some(mut r) = running {
            let _ = r.stop.send(true);
            if tokio::time::timeout(STOP_GRACE, &mut r.task).await.is_err() {
                r.task.abort();
                let _ = r.task.await;
            }
        }
    }

    /// 按 settings.json 恢复浏览器端口；失败只记原因，不阻止启动。
    pub async fn start_from_settings(self: &Arc<Self>) {
        let settings = match Settings::load(&self.dir) {
            Ok(s) => s,
            Err(e) => {
                self.set_error(e.to_string());
                return;
            }
        };
        if !settings.browser_access {
            return;
        }
        if let Err(e) = self.bring_up(settings.browser_port).await {
            self.set_error(e.message());
        }
    }

    /// 开启/关闭本机浏览器访问。调用方保证当前端口可写（桌面窗口端口）。
    pub async fn set(
        self: &Arc<Self>,
        enabled: bool,
        port: Option<u16>,
    ) -> Result<(), AccessError> {
        if enabled {
            let target = match port {
                Some(p) => p,
                None => Settings::load(&self.dir)
                    .map(|s| s.browser_port)
                    .unwrap_or(DEFAULT_BROWSER_PORT),
            };
            if target < 1024 {
                return Err(AccessError::BadPort);
            }
            let running_port = self.lock().running.as_ref().map(|r| r.port);
            if running_port != Some(target) {
                self.take_down().await;
                if let Err(e) = self.bring_up(target).await {
                    let _ = Settings::update(&self.dir, |s| s.browser_access = false);
                    self.set_error(e.message());
                    return Err(e);
                }
            }
            if Settings::update(&self.dir, |s| {
                s.browser_access = true;
                s.browser_port = target;
            })
            .is_err()
            {
                self.take_down().await;
                let _ = Settings::update(&self.dir, |s| s.browser_access = false);
                return Err(AccessError::Save);
            }
            self.clear_error();
            Ok(())
        } else {
            self.take_down().await;
            if Settings::update(&self.dir, |s| s.browser_access = false).is_err() {
                return Err(AccessError::Save);
            }
            self.clear_error();
            Ok(())
        }
    }

    /// 应用退出时调用：只停服务，不改设置，下次启动按设置恢复。
    pub async fn shutdown(&self) {
        self.take_down().await;
    }
}
