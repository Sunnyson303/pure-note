//! pure-note-server 命令行入口。

use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser;
use pure_note_core::{DataDirLock, Settings, Store};
use pure_note_server::access::{bind_loopback, serve_many};
use pure_note_server::{spawn_trash_cleanup, AppState};
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(name = "pure-note-server", version)]
struct Args {
    /// 数据目录（默认 $HOME/PureNote）
    #[arg(long, env = "PURE_NOTE_DATA")]
    data: Option<PathBuf>,
    /// 监听端口（只监听回环地址）
    #[arg(long, default_value_t = 3210)]
    port: u16,
    /// 单个上传的大小上限（MB）
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u64).range(1..=4096))]
    max_upload_mb: u64,
    /// 启动后在浏览器里打开
    #[arg(long)]
    open: bool,
    /// 打印 OpenAPI JSON 后退出，不碰数据目录
    #[arg(long)]
    print_openapi: bool,
}

fn data_dir(arg: Option<PathBuf>) -> PathBuf {
    arg.or_else(|| std::env::var_os("PURE_NOTE_DATA").map(PathBuf::from))
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(|h| PathBuf::from(h).join("PureNote"))
                .unwrap_or_else(|| PathBuf::from("PureNote"))
        })
}

async fn run(args: Args) -> Result<(), String> {
    let dir = data_dir(args.data);
    // 先校验 settings.json，坏文件直接拒绝启动。
    Settings::load(&dir).map_err(|e| e.to_string())?;
    let _lock = DataDirLock::acquire(&dir).map_err(|e| e.to_string())?;
    let store = Arc::new(Store::open(&dir.join("pure-note.db")).map_err(|e| e.to_string())?);

    let listeners = bind_loopback(args.port)
        .await
        .map_err(|e| format!("端口可能被占用，可用 --port 指定其他端口：{e}"))?;
    let port = listeners
        .first()
        .and_then(|l| l.local_addr().ok())
        .map(|a| a.port())
        .unwrap_or(args.port);

    let state = AppState::new(store.clone(), port)
        .with_max_upload_bytes(args.max_upload_mb as usize * 1024 * 1024);

    spawn_trash_cleanup(store.clone());
    pure_note_server::scheduler::spawn_auto_backup(store.clone(), dir.clone());

    println!(
        "pure-note 已启动：http://localhost:{port}（数据目录 {}）",
        dir.display()
    );
    if args.open {
        let url = format!("http://localhost:{port}");
        #[cfg(target_os = "macos")]
        {
            let _ = std::process::Command::new("open").arg(&url).spawn();
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = std::process::Command::new("xdg-open").arg(&url).spawn();
        }
    }

    serve_many(listeners, state, async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await;
    let _ = store.checkpoint();
    Ok(())
}

fn main() {
    let args = Args::parse();
    if args.print_openapi {
        print!("{}", pure_note_server::openapi_json());
        return;
    }
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("启动失败: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = runtime.block_on(run(args)) {
        eprintln!("启动失败: {e}");
        std::process::exit(1);
    }
}
