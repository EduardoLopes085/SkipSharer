use std::{
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use serde::Serialize;
use skipsharer_core::paths::ShareablePath;
use subtle::ConstantTimeEq;
use tokio_util::sync::CancellationToken;

use crate::sessions::{decode, encode, random_token};

const LIFETIME: Duration = Duration::from_secs(600);
const IDLE_LIMIT: Duration = Duration::from_secs(120);
type Token = [u8; 32];

#[derive(Default)]
pub(crate) struct Secrets(Mutex<Option<Secret>>);

struct Secret {
    path: ShareablePath,
    path_key: String,
    key: Token,
    expires: Instant,
    recipient: Option<Recipient>,
}

struct Recipient {
    key: Token,
    idle_until: Instant,
    active: Option<ActiveTransfer>,
    version: String,
    offset: u64,
}

struct ActiveTransfer {
    cancel: CancellationToken,
    finished: CancellationToken,
}

/// State of the current secret delivery for the local desktop.
#[derive(Serialize)]
pub struct SecretInvite {
    /// Name of the selected file.
    pub name: String,
    /// Invitation URL until a browser claims it.
    pub link: Option<String>,
}

pub(crate) struct Lease {
    pub(crate) path: ShareablePath,
    pub(crate) version: String,
    pub(crate) offset: u64,
    pub(crate) transfer: Transfer,
}

pub(crate) struct Transfer {
    store: Arc<Secrets>,
    key: Token,
    cancel: CancellationToken,
    finished: CancellationToken,
    expires: Instant,
    range: Option<TransferRange>,
    delivered: bool,
}

struct TransferRange {
    version: String,
    start: u64,
    length: u64,
    total: u64,
    progress: Arc<AtomicU64>,
}

impl Secrets {
    fn live(&self) -> Option<MutexGuard<'_, Option<Secret>>> {
        let mut slot = self.0.lock().ok()?;
        let now = Instant::now();
        if slot.as_ref().is_some_and(|secret| {
            secret.expires <= now
                || secret.recipient.as_ref().is_some_and(|recipient| {
                    recipient.active.is_none() && recipient.idle_until <= now
                })
        }) {
            drop(slot.take());
        }
        Some(slot)
    }

    pub(crate) fn contains(&self, path_key: &str) -> Option<bool> {
        Some(
            self.live()?
                .as_ref()
                .is_some_and(|secret| secret.path_key == path_key),
        )
    }

    pub(crate) fn create(&self, path: ShareablePath, path_key: String) -> Option<bool> {
        let mut slot = self.live()?;
        if slot.is_some() {
            return Some(false);
        }
        *slot = Some(Secret {
            path,
            path_key,
            key: random_token()?,
            expires: Instant::now() + LIFETIME,
            recipient: None,
        });
        Some(true)
    }

    pub(crate) fn invite(&self, origin: &str) -> Option<Option<SecretInvite>> {
        Some(self.live()?.as_ref().map(|secret| {
            SecretInvite {
                name: secret.path.display_name().to_owned(),
                link: secret
                    .recipient
                    .is_none()
                    .then(|| format!("{origin}/secret/{}", encode(&secret.key))),
            }
        }))
    }

    pub(crate) fn cancel(&self) -> Option<()> {
        drop(self.0.lock().ok()?.take());
        Some(())
    }

    pub(crate) fn claim(&self, invitation: &str) -> Option<String> {
        let presented = decode(invitation)?;
        let mut slot = self.live()?;
        let secret = slot.as_mut()?;
        if secret.recipient.is_some() || !bool::from(secret.key.ct_eq(&presented)) {
            return None;
        }
        let key = random_token()?;
        secret.recipient = Some(Recipient {
            key,
            idle_until: Instant::now() + IDLE_LIMIT,
            active: None,
            version: String::new(),
            offset: 0,
        });
        Some(encode(&key))
    }

    pub(crate) fn claimed_by(&self, cookie: &str) -> bool {
        let Some(key) = decode(cookie) else {
            return false;
        };
        self.live().is_some_and(|slot| {
            slot.as_ref()
                .and_then(|secret| secret.recipient.as_ref())
                .is_some_and(|recipient| bool::from(recipient.key.ct_eq(&key)))
        })
    }

    pub(crate) async fn begin(self: &Arc<Self>, cookie: &str) -> Option<Lease> {
        let key = decode(cookie)?;
        loop {
            let finished = {
                let mut slot = self.live()?;
                let secret = slot.as_mut()?;
                let recipient = secret.recipient.as_mut()?;
                if !bool::from(recipient.key.ct_eq(&key)) {
                    return None;
                }
                if let Some(previous) = &recipient.active {
                    previous.cancel.cancel();
                    previous.finished.clone()
                } else {
                    return Self::lease(self, secret, key);
                }
            };
            // The old connection records its outcome before another can take over.
            finished.cancelled().await;
        }
    }

    fn lease(store: &Arc<Self>, secret: &mut Secret, key: Token) -> Option<Lease> {
        let recipient = secret.recipient.as_mut()?;
        let cancel = CancellationToken::new();
        let finished = CancellationToken::new();
        recipient.active = Some(ActiveTransfer {
            cancel: cancel.clone(),
            finished: finished.clone(),
        });
        Some(Lease {
            path: secret.path.clone(),
            version: recipient.version.clone(),
            offset: recipient.offset,
            transfer: Transfer {
                store: Arc::clone(store),
                key,
                cancel,
                finished,
                expires: secret.expires,
                range: None,
                delivered: false,
            },
        })
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        if let Some(active) = self
            .recipient
            .as_ref()
            .and_then(|state| state.active.as_ref())
        {
            active.cancel.cancel();
        }
    }
}

impl Transfer {
    pub(crate) fn track(
        &mut self,
        version: String,
        start: u64,
        length: u64,
        total: u64,
    ) -> Arc<AtomicU64> {
        let progress = Arc::new(AtomicU64::new(0));
        self.range = Some(TransferRange {
            version,
            start,
            length,
            total,
            progress: Arc::clone(&progress),
        });
        progress
    }

    pub(crate) async fn cancelled(&self) {
        tokio::select! {
            () = self.cancel.cancelled() => {}
            () = tokio::time::sleep_until(self.expires.into()) => {}
        }
    }

    pub(crate) fn finish(mut self, delivered: bool) {
        self.delivered = delivered;
    }
    fn record_outcome(&self) {
        let Some(mut slot) = self.store.live() else {
            return;
        };
        let Some(recipient) = slot.as_mut().and_then(|secret| secret.recipient.as_mut()) else {
            return;
        };
        if !bool::from(recipient.key.ct_eq(&self.key)) {
            return;
        }
        recipient.active = None;
        recipient.idle_until = Instant::now() + IDLE_LIMIT;
        if let Some(range) = &self.range {
            let sent = range.progress.load(Ordering::Relaxed);
            let end = range.start + sent;
            if self.delivered && sent == range.length && end == range.total {
                drop(slot.take());
            } else {
                if recipient.version != range.version {
                    recipient.version.clone_from(&range.version);
                    recipient.offset = 0;
                }
                recipient.offset = recipient.offset.max(end);
            }
        }
    }
}

impl Drop for Transfer {
    fn drop(&mut self) {
        self.record_outcome();
        self.finished.cancel();
    }
}
