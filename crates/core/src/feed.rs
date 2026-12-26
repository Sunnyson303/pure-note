//! 变更通知：基于 tokio broadcast 的进程内事件流。
//!
//! 序号与发送在同一把锁里，保证通道内事件按序号排列。订阅有上限：慢订阅者
//! 落后超过 CAPACITY 条会收到 Lagged，由 HTTP 层转换成 resync 事件。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tokio::sync::broadcast;

pub const CAPACITY: usize = 256;
pub const MAX_SUBSCRIBERS: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChangeKind {
    Page {
        id: String,
        version: i64,
        tree: bool,
    },
    Tree {
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    Reset,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    pub seq: u64,
    #[serde(flatten)]
    pub kind: ChangeKind,
    pub origin: Option<String>,
}

pub struct ChangeFeed {
    tx: broadcast::Sender<Change>,
    seq: Mutex<u64>,
    subscribers: AtomicUsize,
}

impl Default for ChangeFeed {
    fn default() -> Self {
        Self::new()
    }
}

impl ChangeFeed {
    pub fn new() -> Self {
        let (tx, _rx) = broadcast::channel(CAPACITY);
        ChangeFeed {
            tx,
            seq: Mutex::new(0),
            subscribers: AtomicUsize::new(0),
        }
    }

    /// 分配序号并发送；没有订阅者时 send 失败是正常的，忽略。
    pub fn publish(&self, kind: ChangeKind, origin: Option<String>) -> u64 {
        let mut seq = self.seq.lock().unwrap_or_else(|e| e.into_inner());
        *seq += 1;
        let change = Change {
            seq: *seq,
            kind,
            origin,
        };
        let _ = self.tx.send(change);
        *seq
    }

    pub fn seq(&self) -> u64 {
        *self.seq.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn subscribe(self: &Arc<Self>) -> Option<Subscription> {
        let mut current = self.subscribers.load(Ordering::SeqCst);
        loop {
            if current >= MAX_SUBSCRIBERS {
                return None;
            }
            match self.subscribers.compare_exchange(
                current,
                current + 1,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => break,
                Err(actual) => current = actual,
            }
        }
        Some(Subscription {
            rx: self.tx.subscribe(),
            feed: Arc::clone(self),
        })
    }
}

pub struct Subscription {
    rx: broadcast::Receiver<Change>,
    feed: Arc<ChangeFeed>,
}

impl Subscription {
    pub async fn recv(&mut self) -> Result<Change, broadcast::error::RecvError> {
        self.rx.recv().await
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.feed.subscribers.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed() -> Arc<ChangeFeed> {
        Arc::new(ChangeFeed::new())
    }

    #[tokio::test]
    async fn subscribers_receive_changes_in_order_with_increasing_seq() {
        let f = feed();
        let mut sub = f.subscribe().unwrap();
        let s1 = f.publish(ChangeKind::Tree { id: None }, None);
        let s2 = f.publish(ChangeKind::Reset, Some("t1".into()));
        assert_eq!((s1, s2), (1, 2));
        assert_eq!(sub.recv().await.unwrap().seq, 1);
        assert_eq!(sub.recv().await.unwrap().seq, 2);
    }

    #[test]
    fn publishing_without_subscribers_is_harmless() {
        let f = feed();
        assert_eq!(f.publish(ChangeKind::Reset, None), 1);
        assert_eq!(f.seq(), 1);
    }

    #[tokio::test]
    async fn every_subscriber_gets_every_change() {
        let f = feed();
        let mut a = f.subscribe().unwrap();
        let mut b = f.subscribe().unwrap();
        f.publish(
            ChangeKind::Tree {
                id: Some("x".into()),
            },
            None,
        );
        assert_eq!(a.recv().await.unwrap().seq, 1);
        assert_eq!(b.recv().await.unwrap().seq, 1);
    }

    #[tokio::test]
    async fn subscriber_count_is_capped_and_released_on_drop() {
        let f = feed();
        let subs: Vec<_> = (0..MAX_SUBSCRIBERS)
            .map(|_| f.subscribe().unwrap())
            .collect();
        assert!(f.subscribe().is_none());
        drop(subs);
        assert!(f.subscribe().is_some());
    }

    #[tokio::test]
    async fn a_slow_subscriber_is_told_it_lagged_instead_of_blocking_writers() {
        let f = feed();
        let mut sub = f.subscribe().unwrap();
        for i in 0..(CAPACITY + 5) {
            f.publish(
                ChangeKind::Tree {
                    id: Some(i.to_string()),
                },
                None,
            );
        }
        assert!(matches!(
            sub.recv().await,
            Err(broadcast::error::RecvError::Lagged(_))
        ));
    }

    #[test]
    fn reset_serializes_as_its_own_kind() {
        let c = Change {
            seq: 3,
            kind: ChangeKind::Reset,
            origin: None,
        };
        assert_eq!(
            serde_json::to_string(&c).unwrap(),
            r#"{"seq":3,"kind":"reset","origin":null}"#
        );
    }

    #[test]
    fn serializes_without_page_content_and_with_flat_fields() {
        let c = Change {
            seq: 7,
            kind: ChangeKind::Page {
                id: "abc".into(),
                version: 3,
                tree: true,
            },
            origin: Some("t1".into()),
        };
        assert_eq!(
            serde_json::to_string(&c).unwrap(),
            r#"{"seq":7,"kind":"page","id":"abc","version":3,"tree":true,"origin":"t1"}"#
        );
        let c = Change {
            seq: 8,
            kind: ChangeKind::Tree { id: None },
            origin: None,
        };
        assert_eq!(
            serde_json::to_string(&c).unwrap(),
            r#"{"seq":8,"kind":"tree","origin":null}"#
        );
    }
}
