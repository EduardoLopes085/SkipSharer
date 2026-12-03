use std::net::{IpAddr, SocketAddr};

pub(crate) fn can_bind(addr: SocketAddr) -> bool {
    match addr.ip() {
        IpAddr::V4(ip) => ip.is_private(),
        IpAddr::V6(ip) => ip.is_unique_local(),
    }
}

pub(crate) fn private_peer(ip: IpAddr) -> Option<IpAddr> {
    let ip = ip.to_canonical();
    let allowed = match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_unique_local() || ip.is_unicast_link_local(),
    };
    allowed.then_some(ip)
}

pub(crate) fn host_matches(host: &str, address: SocketAddr, default_port: u16) -> bool {
    if let Ok(host) = host.parse::<SocketAddr>() {
        return host == address;
    }
    if address.port() != default_port {
        return false;
    }
    let bare = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    match bare.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => host == bare && IpAddr::V4(ip) == address.ip(),
        Ok(IpAddr::V6(ip)) => host != bare && IpAddr::V6(ip) == address.ip(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_wildcard_public_and_loopback_bind_addresses() -> Result<(), std::net::AddrParseError>
    {
        for addr in [
            "0.0.0.0:8080",
            "[::]:8080",
            "127.0.0.1:8080",
            "8.8.8.8:8080",
            "[::ffff:192.168.0.2]:8080",
        ] {
            assert!(!can_bind(addr.parse()?), "{addr}");
        }
        for addr in [
            "192.168.1.5:8080",
            "10.0.0.1:8080",
            "172.31.255.1:8080",
            "[fd00::1]:8080",
        ] {
            assert!(can_bind(addr.parse()?), "{addr}");
        }
        Ok(())
    }

    #[test]
    fn peers_are_limited_to_the_documented_ranges() -> Result<(), std::net::AddrParseError> {
        for addr in [
            "172.15.0.1",
            "172.32.0.1",
            "100.64.0.1",
            "127.0.0.1",
            "::1",
            "::ffff:8.8.8.8",
            "ff02::1",
        ] {
            assert!(private_peer(addr.parse()?).is_none(), "{addr}");
        }
        for addr in [
            "172.16.0.1",
            "169.254.0.1",
            "fe80::1",
            "febf::1",
            "fc00::1",
            "::ffff:192.168.1.5",
        ] {
            assert!(private_peer(addr.parse()?).is_some(), "{addr}");
        }
        assert_eq!(
            private_peer("::ffff:192.168.1.5".parse()?),
            Some("192.168.1.5".parse()?)
        );
        Ok(())
    }

    #[test]
    fn host_must_identify_the_bound_ip_and_port() -> Result<(), std::net::AddrParseError> {
        let lan = "192.168.1.5:8080".parse()?;
        assert!(host_matches("192.168.1.5:8080", lan, 80));
        for host in [
            "192.168.1.5",
            "192.168.1.5:80",
            "192.168.1.6:8080",
            "example.com:8080",
            "192.168.1.5:8080@example.com",
        ] {
            assert!(!host_matches(host, lan, 80), "{host}");
        }
        assert!(host_matches("192.168.1.5", "192.168.1.5:80".parse()?, 80));
        assert!(host_matches("192.168.1.5", "192.168.1.5:443".parse()?, 443));
        assert!(!host_matches("192.168.1.5", "192.168.1.5:80".parse()?, 443));
        assert!(host_matches("[fd00::1]", "[fd00::1]:80".parse()?, 80));
        assert!(!host_matches("fd00::1", "[fd00::1]:80".parse()?, 80));
        Ok(())
    }
}
