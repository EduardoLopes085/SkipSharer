//! Discovers local Windows network addresses for the desktop settings form.

#![cfg(windows)]
#![deny(unsafe_op_in_unsafe_fn)]

use std::{io, mem::MaybeUninit, net::Ipv4Addr, ptr};

use windows_sys::Win32::{
    Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_NO_DATA, NO_ERROR},
    NetworkManagement::{
        IpHelper::{
            GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
            GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, GetIfEntry2Ex, IF_TYPE_ETHERNET_CSMACD,
            IF_TYPE_IEEE80211, IP_ADAPTER_ADDRESSES_LH, MIB_IF_ROW2,
            MibIfEntryNormalWithoutStatistics,
        },
        Ndis::IfOperStatusUp,
    },
    Networking::WinSock::{AF_INET, IpDadStatePreferred, SOCKADDR_IN},
};

const INITIAL_BUFFER_BYTES: u32 = 15 * 1024;
const MAX_BUFFER_BYTES: u32 = 4 * 1024 * 1024;
const HARDWARE_INTERFACE: u8 = 0x01;

#[derive(Clone, Copy)]
struct Candidate {
    ip: Ipv4Addr,
    has_gateway: bool,
    metric: u32,
}

fn preferred_ipv4(candidates: impl IntoIterator<Item = Candidate>) -> Option<Ipv4Addr> {
    candidates
        .into_iter()
        .filter(|candidate| candidate.ip.is_private())
        .min_by_key(|candidate| (!candidate.has_gateway, candidate.metric, candidate.ip))
        .map(|candidate| candidate.ip)
}

/// Returns a private IPv4 address from an active physical Wi-Fi or Ethernet adapter.
///
/// An adapter with a gateway wins over a local-only adapter. Among equally
/// connected adapters, the lower Windows IPv4 metric wins.
///
/// # Errors
///
/// Returns an error if Windows cannot enumerate the adapters.
pub fn suggest_ipv4() -> io::Result<Option<Ipv4Addr>> {
    let mut bytes = INITIAL_BUFFER_BYTES;
    for _ in 0..3 {
        let elements = usize::try_from(bytes)
            .map_err(io::Error::other)?
            .div_ceil(size_of::<IP_ADAPTER_ADDRESSES_LH>());
        let mut buffer = vec![MaybeUninit::<IP_ADAPTER_ADDRESSES_LH>::uninit(); elements];
        let first = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: The buffer is aligned for the output records and holds at least
        // the byte count provided to Windows. The size pointer is valid for the call.
        let status = unsafe {
            GetAdaptersAddresses(
                u32::from(AF_INET),
                GAA_FLAG_INCLUDE_GATEWAYS
                    | GAA_FLAG_SKIP_ANYCAST
                    | GAA_FLAG_SKIP_MULTICAST
                    | GAA_FLAG_SKIP_DNS_SERVER,
                ptr::null(),
                first,
                &mut bytes,
            )
        };
        match status {
            NO_ERROR => {
                // SAFETY: Windows initialized the null-terminated records in this
                // buffer, which remains live for their entire traversal.
                return Ok(unsafe { select_from_adapters(first) });
            }
            ERROR_NO_DATA => return Ok(None),
            ERROR_BUFFER_OVERFLOW if bytes > 0 && bytes <= MAX_BUFFER_BYTES => {}
            error => return Err(io::Error::from_raw_os_error(error.cast_signed())),
        }
    }
    Err(io::Error::other(
        "network adapters changed during discovery",
    ))
}

unsafe fn select_from_adapters(mut adapter: *const IP_ADAPTER_ADDRESSES_LH) -> Option<Ipv4Addr> {
    let mut candidates = Vec::new();
    // SAFETY: Windows returned a null-terminated linked list in the live buffer.
    while let Some(adapter_info) = unsafe { adapter.as_ref() } {
        adapter = adapter_info.Next;
        if adapter_info.OperStatus != IfOperStatusUp
            || !matches!(
                adapter_info.IfType,
                IF_TYPE_ETHERNET_CSMACD | IF_TYPE_IEEE80211
            )
            || !is_hardware(adapter_info)
        {
            continue;
        }
        let mut address = adapter_info.FirstUnicastAddress;
        // SAFETY: The unicast list belongs to the same live Windows buffer.
        while let Some(info) = unsafe { address.as_ref() } {
            address = info.Next;
            let raw = info.Address;
            let length = usize::try_from(raw.iSockaddrLength).unwrap_or_default();
            if info.DadState != IpDadStatePreferred
                || raw.lpSockaddr.is_null()
                || length < size_of::<SOCKADDR_IN>()
            {
                continue;
            }
            // SAFETY: We requested AF_INET and checked the address record length.
            let socket = unsafe { &*raw.lpSockaddr.cast::<SOCKADDR_IN>() };
            if socket.sin_family == AF_INET {
                // SAFETY: For an IPv4 socket, S_addr stores the four IPv4 bytes.
                let ip = Ipv4Addr::from(unsafe { socket.sin_addr.S_un.S_addr }.to_ne_bytes());
                candidates.push(Candidate {
                    ip,
                    has_gateway: !adapter_info.FirstGatewayAddress.is_null(),
                    metric: adapter_info.Ipv4Metric,
                });
            }
        }
    }
    preferred_ipv4(candidates)
}

fn is_hardware(adapter: &IP_ADAPTER_ADDRESSES_LH) -> bool {
    let mut row = MIB_IF_ROW2 {
        InterfaceLuid: adapter.Luid,
        ..MIB_IF_ROW2::default()
    };
    // SAFETY: A live, initialized row supplies the LUID and receives the output.
    let status = unsafe { GetIfEntry2Ex(MibIfEntryNormalWithoutStatistics, &mut row) };
    status == NO_ERROR && row.InterfaceAndOperStatusFlags._bitfield & HARDWARE_INTERFACE != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_private_address_with_gateway_then_lowest_metric() {
        let candidates = [
            Candidate {
                ip: Ipv4Addr::new(8, 8, 8, 8),
                has_gateway: true,
                metric: 1,
            },
            Candidate {
                ip: Ipv4Addr::new(192, 168, 1, 9),
                has_gateway: false,
                metric: 1,
            },
            Candidate {
                ip: Ipv4Addr::new(192, 168, 1, 7),
                has_gateway: true,
                metric: 20,
            },
            Candidate {
                ip: Ipv4Addr::new(192, 168, 2, 12),
                has_gateway: true,
                metric: 10,
            },
        ];
        assert_eq!(
            preferred_ipv4(candidates),
            Some(Ipv4Addr::new(192, 168, 2, 12))
        );
    }

    #[test]
    fn supports_a_private_network_without_a_gateway() {
        let ip = Ipv4Addr::new(10, 0, 0, 8);
        assert_eq!(
            preferred_ipv4([Candidate {
                ip,
                has_gateway: false,
                metric: 10
            }]),
            Some(ip)
        );
    }

    #[test]
    fn rejects_loopback_link_local_and_unspecified_addresses() {
        let candidates = [
            Ipv4Addr::LOCALHOST,
            Ipv4Addr::new(169, 254, 1, 2),
            Ipv4Addr::UNSPECIFIED,
        ]
        .map(|ip| Candidate {
            ip,
            has_gateway: false,
            metric: 1,
        });
        assert_eq!(preferred_ipv4(candidates), None);
    }
}
