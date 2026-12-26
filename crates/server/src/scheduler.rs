//! 自动备份调度：启动即检查，之后每 300 秒检查一次。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use pure_note_core::{AutoBackupInfo, Error, Settings, Store};

pub fn spawn_auto_backup(store: Arc<Store>, dir: PathBuf) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(300));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            tick(store.clone(), dir.clone()).await;
        }
    });
}

/// 一次检查：每次重新读 settings.json（不缓存，改设置最迟 5 分钟生效）。
pub async fn tick(store: Arc<Store>, dir: PathBuf) -> bool {
    let now = pure_note_core::store::now_ms();
    let settings = match Settings::load(&dir) {
        Ok(s) => s,
        Err(e) => {
            store.record_auto_backup_error(&e.to_string());
            return false;
        }
    };
    if !settings.auto_backup.enabled {
        return false;
    }
    let interval = settings.auto_backup.interval_hours;
    let st = store.clone();
    let due = tokio::task::spawn_blocking(move || st.auto_backup_due(interval, now))
        .await
        .unwrap_or(false);
    if !due {
        return false;
    }
    run_now(store, settings.auto_backup.keep).await.is_ok()
}

/// 立即自动备份一次（设置页的"立即备份"也走这里）。
pub async fn run_now(store: Arc<Store>, keep: u32) -> Result<AutoBackupInfo, Error> {
    let st = store.clone();
    let result = tokio::task::spawn_blocking(move || st.run_auto_backup(keep)).await;
    match result {
        Ok(Ok(info)) => {
            tracing::info!(
                "自动备份完成：{}（{} 个页面，{} 个附件，清理 {} 份旧备份）",
                info.filename,
                info.pages,
                info.attachments,
                info.removed
            );
            Ok(info)
        }
        Ok(Err(e)) => {
            tracing::warn!("自动备份失败：{e}");
            Err(e)
        }
        Err(_) => {
            store.record_auto_backup_error(Error::Busy.to_string().as_str());
            tracing::warn!("自动备份失败：阻塞任务异常");
            Err(Error::Busy)
        }
    }
}
