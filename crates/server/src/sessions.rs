use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use subtle::ConstantTimeEq;

use crate::devices::Devices;

const TOKEN_LENGTH: usize = 32;
const ENCODED_LENGTH: usize = 43;
pub(crate) const INVITE_TTL: Duration = Duration::from_secs(120);
const LIMIT_WINDOW: Duration = Duration::from_secs(60);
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
    pub(crate) remaining_ms: u64,
}

#[derive(Default)]
struct Credentials {
    pairing_enabled: bool,
    invite: Option<Invite>,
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
    devices: Devices,
    secure: bool,
}

impl Access {
    pub(crate) fn new(devices: Devices, secure: bool) -> Self {
        Self {
            devices,
            secure,
            ..Self::default()
        }
    }

    pub(crate) fn invite(&self) -> Option<IssuedInvite> {
        let mut credentials = self.credentials.lock().ok()?;
        credentials.invite = Some(new_invite(None)?);
        credentials.pairing_enabled = true;
        issued_invite(credentials.invite.as_ref()?)
    }

    pub(crate) fn current_invite(&self) -> Option<Option<IssuedInvite>> {
        let mut credentials = self.credentials.lock().ok()?;
        if !credentials.pairing_enabled {
            return Some(None);
        }
        let previous = credentials.invite.as_ref();
        if previous.is_none_or(|invite| invite.credential.expires <= Instant::now()) {
            credentials.invite = Some(new_invite(previous.map(|invite| invite.pin))?);
        }
        Some(Some(issued_invite(credentials.invite.as_ref()?)?))
    }

    pub(crate) fn close_pairing(&self) -> bool {
        let Ok(mut credentials) = self.credentials.lock() else {
            return false;
        };
        credentials.pairing_enabled = false;
        credentials.invite = None;
        true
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
        drop(peers);
        let token = self.devices.issue(self.secure)?;
        if let Some(invite) = &mut credentials.invite {
            invite.credential.expires = now;
        }
        Some(encode(&token))
    }

    pub(crate) fn session_is_valid(&self, presented: &str) -> bool {
        decode(presented).is_some_and(|token| self.devices.authorizes(&token, self.secure))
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
        if self.devices.revoke_all().is_err() {
            return false;
        }
        *credentials = Credentials::default();
        true
    }
}

fn new_invite(previous: Option<[u8; PIN_LENGTH]>) -> Option<Invite> {
    let mut pin = generate_pin()?;
    while Some(pin) == previous {
        pin = generate_pin()?;
    }
    Some(Invite {
        credential: generate(INVITE_TTL)?,
        pin,
        pin_failures: 0,
    })
}

fn issued_invite(invite: &Invite) -> Option<IssuedInvite> {
    let remaining = invite
        .credential
        .expires
        .saturating_duration_since(Instant::now());
    Some(IssuedInvite {
        token: encode(&invite.credential.token),
        pin: str::from_utf8(&invite.pin).ok()?.to_owned(),
        remaining_ms: u64::try_from(remaining.as_millis()).ok()?,
    })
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
    fn active_pairing_reuses_then_rotates_codes_and_can_be_closed() -> Result<(), &'static str> {
        let access = Access::default();
        let first = access.invite().ok_or("missing invite")?;
        assert_eq!(
            access
                .current_invite()
                .flatten()
                .ok_or("missing active invite")?
                .token,
            first.token
        );
        access
            .credentials
            .lock()
            .map_err(|_| "lock failed")?
            .invite
            .as_mut()
            .ok_or("missing invite")?
            .credential
            .expires = Instant::now();
        let next = access
            .current_invite()
            .flatten()
            .ok_or("missing replacement")?;
        assert_ne!(next.pin, first.pin);
        assert!(next.remaining_ms <= 120_000 && next.remaining_ms > 0);
        assert!(access.close_pairing());
        assert!(
            access
                .current_invite()
                .ok_or("store unavailable")?
                .is_none()
        );
        Ok(())
    }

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
    fn expired_invites_are_rejected() -> Result<(), &'static str> {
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
