use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use subtle::{Choice, ConstantTimeEq};

const TOKEN_LENGTH: usize = 32;
const ENCODED_LENGTH: usize = 43;
const INVITE_TTL: Duration = Duration::from_secs(120);
pub(crate) const SESSION_TTL: Duration = Duration::from_secs(86_400);
const LIMIT_WINDOW: Duration = Duration::from_secs(60);
const MAX_SESSIONS: usize = 32;
const MAX_PEERS: usize = 256;
const MAX_REQUESTS: u16 = 120;
const PAIR_FAILURES: u16 = 5;

struct Credential {
    token: [u8; TOKEN_LENGTH],
    expires: Instant,
}

#[derive(Default)]
struct Credentials {
    invite: Option<Credential>,
    sessions: Vec<Credential>,
}

struct PeerWindow {
    starts: Instant,
    requests: u16,
    pair_failures: u16,
}

#[derive(Default)]
pub(crate) struct Access {
    credentials: Mutex<Credentials>,
    peers: Mutex<HashMap<IpAddr, PeerWindow>>,
}

impl Access {
    pub(crate) fn invite(&self) -> Option<String> {
        let invite = generate(INVITE_TTL)?;
        let encoded = URL_SAFE_NO_PAD.encode(invite.token);
        self.credentials.lock().ok()?.invite = Some(invite);
        Some(encoded)
    }

    pub(crate) fn pair(&self, peer: IpAddr, presented: &str) -> Option<String> {
        let now = Instant::now();
        let mut peers = self.peers.lock().ok()?;
        let window = peers.get_mut(&peer)?;
        if window.pair_failures >= PAIR_FAILURES {
            return None;
        }
        let mut credentials = self.credentials.lock().ok()?;
        let valid = credentials.invite.as_ref().is_some_and(|invite| {
            decode(presented)
                .is_some_and(|token| bool::from(invite.token.ct_eq(&token)) && invite.expires > now)
        });
        if !valid {
            window.pair_failures = window.pair_failures.saturating_add(1);
            return None;
        }
        credentials.sessions.retain(|session| session.expires > now);
        if credentials.sessions.len() >= MAX_SESSIONS {
            return None;
        }
        let session = generate(SESSION_TTL)?;
        let encoded = URL_SAFE_NO_PAD.encode(session.token);
        credentials.sessions.push(session);
        credentials.invite = None;
        Some(encoded)
    }

    pub(crate) fn session_is_valid(&self, presented: &str) -> bool {
        let Some(token) = decode(presented) else {
            return false;
        };
        let Ok(credentials) = self.credentials.lock() else {
            return false;
        };
        let now = Instant::now();
        bool::from(
            credentials
                .sessions
                .iter()
                .fold(Choice::from(0), |valid, session| {
                    valid
                        | (session.token.ct_eq(&token)
                            & Choice::from(u8::from(session.expires > now)))
                }),
        )
    }

    pub(crate) fn allow_request(&self, peer: IpAddr) -> bool {
        let Ok(mut peers) = self.peers.lock() else {
            return false;
        };
        let now = Instant::now();
        peers.retain(|_, window| now.duration_since(window.starts) < LIMIT_WINDOW);
        if peers.len() >= MAX_PEERS && !peers.contains_key(&peer) {
            return false;
        }
        let window = peers.entry(peer).or_insert(PeerWindow {
            starts: now,
            requests: 0,
            pair_failures: 0,
        });
        if window.requests >= MAX_REQUESTS {
            return false;
        }
        window.requests = window.requests.saturating_add(1);
        true
    }

    pub(crate) fn revoke(&self) -> bool {
        let Ok(mut credentials) = self.credentials.lock() else {
            return false;
        };
        *credentials = Credentials::default();
        true
    }
}

fn generate(ttl: Duration) -> Option<Credential> {
    let mut token = [0; TOKEN_LENGTH];
    getrandom::fill(&mut token).ok()?;
    Some(Credential {
        token,
        expires: Instant::now().checked_add(ttl)?,
    })
}

fn decode(presented: &str) -> Option<[u8; TOKEN_LENGTH]> {
    if presented.len() != ENCODED_LENGTH {
        return None;
    }
    let mut token = [0; TOKEN_LENGTH];
    (URL_SAFE_NO_PAD.decode_slice(presented, &mut token).ok()? == TOKEN_LENGTH).then_some(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invite_is_single_use_and_sessions_can_be_revoked() -> Result<(), &'static str> {
        let access = Access::default();
        let peer = IpAddr::from([192, 168, 1, 4]);
        assert!(access.allow_request(peer));
        let invite = access.invite().ok_or("could not issue invite")?;
        let session = access.pair(peer, &invite).ok_or("could not pair")?;
        assert!(!access.session_is_valid(&invite));
        assert!(access.session_is_valid(&session));
        assert!(access.pair(peer, &invite).is_none());
        assert!(access.revoke());
        assert!(!access.session_is_valid(&session));
        Ok(())
    }

    #[test]
    fn expired_invites_and_sessions_are_rejected() -> Result<(), &'static str> {
        let access = Access::default();
        let peer = IpAddr::from([192, 168, 1, 4]);
        assert!(access.allow_request(peer));
        let expired = generate(Duration::ZERO).ok_or("RNG failed")?;
        let encoded = URL_SAFE_NO_PAD.encode(expired.token);
        {
            let mut credentials = access.credentials.lock().map_err(|_| "lock failed")?;
            credentials.invite = Some(Credential {
                token: expired.token,
                expires: expired.expires,
            });
            credentials.sessions.push(expired);
        }
        assert!(access.pair(peer, &encoded).is_none());
        assert!(!access.session_is_valid(&encoded));
        Ok(())
    }

    #[test]
    fn pairing_failures_throttle_only_the_source_peer() -> Result<(), &'static str> {
        let access = Access::default();
        let first = IpAddr::from([192, 168, 1, 4]);
        let second = IpAddr::from([192, 168, 1, 5]);
        let invite = access.invite().ok_or("could not issue invite")?;
        for _ in 0..PAIR_FAILURES {
            assert!(access.allow_request(first));
            assert!(access.pair(first, "invalid").is_none());
        }
        assert!(access.pair(first, &invite).is_none());
        assert!(access.allow_request(second));
        assert!(access.pair(second, &invite).is_some());
        Ok(())
    }
}
