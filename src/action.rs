//! What a click can do.

use crate::check::run;
use std::net::{Ipv4Addr, UdpSocket};
use std::time::Duration;
use windows::Win32::NetworkManagement::IpHelper::{GetIpAddrTable, MIB_IPADDRROW_XP, MIB_IPADDRTABLE};

#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    Wake(Vec<[u8; 6]>),
    /// `contains`: the output must have this text, otherwise it is a failure.
    Run { program: String, args: Vec<String>, contains: Option<String> },
}

impl Action {
    pub fn perform(&self, limit: Duration) -> Result<(), String> {
        match self {
            Action::Wake(macs) => wake(macs),
            Action::Run { program, args, contains } => {
                let out = run(program, args, limit)?;
                match contains {
                    Some(text) if !out.to_lowercase().contains(&text.to_lowercase()) => Err("Refused".into()),
                    _ => Ok(()),
                }
            }
        }
    }
}

pub fn mac(text: &str) -> Option<[u8; 6]> {
    let bytes: Vec<u8> = text.split(['-', ':']).map(|b| u8::from_str_radix(b, 16).ok()).collect::<Option<_>>()?;
    bytes.try_into().ok()
}

fn packet(mac: &[u8; 6]) -> Vec<u8> {
    let mut packet = vec![0xFF; 6];
    packet.extend(mac.repeat(16));
    packet
}

fn broadcast(address: Ipv4Addr, mask: Ipv4Addr) -> Ipv4Addr {
    Ipv4Addr::from(u32::from(address) | !u32::from(mask))
}

/// Own addresses with their masks.
fn networks() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    unsafe {
        let mut size = 0;
        GetIpAddrTable(None, &mut size, false);
        let mut buffer = vec![0u32; size as usize / 4 + 1];
        let table = buffer.as_mut_ptr() as *mut MIB_IPADDRTABLE;
        if GetIpAddrTable(Some(table), &mut size, false) != 0 {
            return Vec::new();
        }
        let rows = std::ptr::addr_of!((*table).table) as *const MIB_IPADDRROW_XP;
        (0..(*table).dwNumEntries as usize)
            .map(|i| {
                let row = &*rows.add(i);
                (Ipv4Addr::from(row.dwAddr.to_ne_bytes()), Ipv4Addr::from(row.dwMask.to_ne_bytes()))
            })
            .filter(|(a, _)| !a.is_loopback() && !a.is_link_local() && !a.is_unspecified())
            .collect()
    }
}

/// Sends the magic packet from every network this computer is in.
fn wake(macs: &[[u8; 6]]) -> Result<(), String> {
    let mut sent = false;
    for (address, mask) in networks() {
        let Ok(socket) = UdpSocket::bind((address, 0)) else { continue };
        let _ = socket.set_broadcast(true);
        for mac in macs {
            for to in [broadcast(address, mask), Ipv4Addr::BROADCAST] {
                sent |= socket.send_to(&packet(mac), (to, 9)).is_ok();
            }
        }
    }
    if sent { Ok(()) } else { Err("No network".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magic_packet() {
        let address = mac("00-00:5E-00-53-01").unwrap();
        let packet = packet(&address);
        assert_eq!(packet.len(), 102);
        assert_eq!((&packet[..6], &packet[96..]), (&[0xFF; 6][..], &address[..]));
        assert!(mac("00-00").is_none() && mac("00-00-5E-00-53-ZZ").is_none());
    }

    #[test]
    fn broadcast_address() {
        assert_eq!(broadcast([192, 168, 1, 5].into(), [255, 255, 255, 0].into()), Ipv4Addr::new(192, 168, 1, 255));
    }

    #[test]
    fn missing_text_is_a_failure() {
        let act = |text: &str| Action::Run {
            program: "cmd.exe".into(),
            args: vec!["/c".into(), "echo Sleeping now".into()],
            contains: Some(text.into()),
        };
        assert!(act("sleeping NOW").perform(Duration::from_secs(5)).is_ok());
        assert!(act("other").perform(Duration::from_secs(5)).is_err());
    }
}
