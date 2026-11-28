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
pub(crate) const INVITE_TTL: Duration = Duration::from_secs(120);
pub(crate) const SESSION_TTL: Duration = Duration::from_secs(86_400);
const LIMIT_WINDOW: Duration = Duration::from_secs(60);
const MAX_SESSIONS: usize = 32;
const MAX_PEERS: usize = 256;
const MAX_REQUESTS: u16 = 120;
const PAIR_FAILURES: u16 = 5;
const PIN_LENGTH: usize = 6;

struct Credential {
    token: [u8; TOKEN_LENGTH],
    expires: Instant,
}

struct Invite {
    credential: Credential,
    pin: [u8; PIN_LENGTH],
    pin_failures: u16,
}

pub(crate) struct IssuedInvite {
    pub(crate) token: String,
    pub(crate) pin: String,
}

#[derive(Default)]
struct Credentials {
    invite: Option<Invite>,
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
    pub(crate) fn invite(&self) -> Option<IssuedInvite> {
        let credential = generate(INVITE_TTL)?;
        let pin = generate_pin()?;
        let issued = IssuedInvite {
            token: encode(&credential.token),
            pin: str::from_utf8(&pin).ok()?.to_owned(),
        };
        self.credentials.lock().ok()?.invite = Some(Invite {
            credential,
            pin,
            pin_failures: 0,
        });
        Some(issued)
    }

    pub(crate) fn pair(&self, peer: IpAddr, presented: &str) -> Option<String> {
        self.redeem(peer, |invite| {
            decode(presented).is_some_and(|token| bool::from(invite.credential.token.ct_eq(&token)))
        })
    }

    pub(crate) fn pair_pin(&self, peer: IpAddr, presented: &str) -> Option<String> {
        self.redeem(peer, |invite| {
            if invite.pin_failures >= PAIR_FAILURES {
                return false;
            }
            let valid = <&[u8; PIN_LENGTH]>::try_from(presented.as_bytes())
                .is_ok_and(|pin| bool::from(invite.pin.ct_eq(pin)));
            if !valid {
                invite.pin_failures += 1;
            }
            valid
        })
    }

    fn redeem(&self, peer: IpAddr, matches: impl FnOnce(&mut Invite) -> bool) -> Option<String> {
        let now = Instant::now();
        let mut peers = self.peers.lock().ok()?;
        let window = peers.get_mut(&peer)?;
        if window.pair_failures >= PAIR_FAILURES {
            return None;
        }
        let mut credentials = self.credentials.lock().ok()?;
        let valid = credentials
            .invite
            .as_mut()
            .filter(|invite| invite.credential.expires > now)
            .is_some_and(matches);
        if !valid {
            window.pair_failures = window.pair_failures.saturating_add(1);
            return None;
        }
        credentials.sessions.retain(|session| session.expires > now);
        if credentials.sessions.len() >= MAX_SESSIONS {
            return None;
        }
        let session = generate(SESSION_TTL)?;
        let encoded = encode(&session.token);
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

fn generate_pin() -> Option<[u8; PIN_LENGTH]> {
    let mut pin = [0; PIN_LENGTH];
    for digit in &mut pin {
        // Discard the incomplete group of ten so all digits are equiprobable.
        loop {
            let mut byte = [0];
            getrandom::fill(&mut byte).ok()?;
            if byte[0] < 250 {
                *digit = b'0' + byte[0] % 10;
                break;
            }
        }
    }
    Some(pin)
}

fn generate(ttl: Duration) -> Option<Credential> {
    Some(Credential {
        token: random_token()?,
        expires: Instant::now().checked_add(ttl)?,
    })
}

pub(crate) fn random_token() -> Option<[u8; TOKEN_LENGTH]> {
    let mut token = [0; TOKEN_LENGTH];
    getrandom::fill(&mut token).ok()?;
    Some(token)
}

pub(crate) fn encode(token: &[u8; TOKEN_LENGTH]) -> String {
    URL_SAFE_NO_PAD.encode(token)
}

pub(crate) fn decode(presented: &str) -> Option<[u8; TOKEN_LENGTH]> {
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
    fn pin_has_one_redemption_across_both_credentials() -> Result<(), &'static str> {
        let access = Access::default();
        let peer = IpAddr::from([192, 168, 1, 4]);
        assert!(access.allow_request(peer));
        let invite = access.invite().ok_or("could not issue invite")?;
        assert_eq!(invite.pin.len(), 6);
        assert!(invite.pin.bytes().all(|byte| byte.is_ascii_digit()));
        let session = access.pair_pin(peer, &invite.pin).ok_or("could not pair")?;
        assert!(access.pair(peer, &invite.token).is_none());
        let next = access.invite().ok_or("could not issue another invite")?;
        let second = access.pair(peer, &next.token).ok_or("could not pair")?;
        assert!(access.pair_pin(peer, &next.pin).is_none());
        assert_ne!(session, second);
        assert!(access.session_is_valid(&session));
        assert!(access.session_is_valid(&second));
        Ok(())
    }

    #[test]
    fn pin_attempts_are_limited_across_peers() -> Result<(), &'static str> {
        let access = Access::default();
        let invite = access.invite().ok_or("could not issue invite")?;
        let wrong = if invite.pin == "000000" {
            "000001"
        } else {
            "000000"
        };
        for host in 1..=5 {
            let peer = IpAddr::from([192, 168, 1, host]);
            assert!(access.allow_request(peer));
            assert!(access.pair_pin(peer, wrong).is_none());
        }
        let peer = IpAddr::from([192, 168, 1, 6]);
        assert!(access.allow_request(peer));
        assert!(access.pair_pin(peer, &invite.pin).is_none());
        assert!(access.pair(peer, &invite.token).is_some());
        Ok(())
    }

    #[test]
    fn invite_is_single_use_and_sessions_can_be_revoked() -> Result<(), &'static str> {
        let access = Access::default();
        let peer = IpAddr::from([192, 168, 1, 4]);
        assert!(access.allow_request(peer));
        let invite = access.invite().ok_or("could not issue invite")?.token;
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
            credentials.invite = Some(Invite {
                credential: Credential {
                    token: expired.token,
                    expires: expired.expires,
                },
                pin: *b"123456",
                pin_failures: 0,
            });
            credentials.sessions.push(expired);
        }
        assert!(access.pair(peer, &encoded).is_none());
        assert!(access.pair_pin(peer, "123456").is_none());
        assert!(!access.session_is_valid(&encoded));
        Ok(())
    }

    #[test]
    fn pairing_failures_throttle_only_the_source_peer() -> Result<(), &'static str> {
        let access = Access::default();
        let first = IpAddr::from([192, 168, 1, 4]);
        let second = IpAddr::from([192, 168, 1, 5]);
        let invite = access.invite().ok_or("could not issue invite")?.token;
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
