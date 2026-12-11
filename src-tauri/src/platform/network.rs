//! Huella de la red local (ADR-010): interfaces físicas activas y sus IPv4.
//! Si cambia, la VPN debe reconectar; si queda vacía, no hay red. Solo IPv4: las
//! direcciones IPv6 temporales rotan solas y provocarían reconexiones sin motivo.

use std::ffi::CStr;
use std::net::Ipv4Addr;

/// Prefijos de interfaces que no son la salida a la red.
const IGNORED: &[&str] = &[
    "lo", "utun", "ipsec", "bridge", "vmenet", "awdl", "llw", "gif", "stf", "anpi",
];

pub type Fingerprint = Vec<(String, Ipv4Addr)>;

/// Interfaces activas con dirección, ordenadas. Vacía si no hay red.
pub fn fingerprint() -> Fingerprint {
    let mut out = Fingerprint::new();
    let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs reserva una lista enlazada que se libera con freeifaddrs.
    if unsafe { libc::getifaddrs(&mut head) } != 0 {
        return out;
    }
    let mut cur = head;
    while !cur.is_null() {
        // SAFETY: `cur` es un nodo válido de la lista mientras no se libere.
        let ifa = unsafe { &*cur };
        cur = ifa.ifa_next;
        let flags = ifa.ifa_flags as i32;
        if flags & libc::IFF_UP == 0 || flags & libc::IFF_RUNNING == 0 || ifa.ifa_addr.is_null() {
            continue;
        }
        // SAFETY: ifa_name es una cadena C terminada en NUL.
        let name = unsafe { CStr::from_ptr(ifa.ifa_name) }
            .to_string_lossy()
            .into_owned();
        // SAFETY: ifa_addr no es nulo; solo se reinterpreta si la familia es AF_INET.
        let ip = unsafe {
            if i32::from((*ifa.ifa_addr).sa_family) != libc::AF_INET {
                continue;
            }
            let sin = &*(ifa.ifa_addr as *const libc::sockaddr_in);
            Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr))
        };
        if relevant(&name, &ip) {
            out.push((name, ip));
        }
    }
    // SAFETY: `head` viene de getifaddrs y no se usa después.
    unsafe { libc::freeifaddrs(head) };
    out.sort();
    out.dedup();
    out
}

fn relevant(name: &str, ip: &Ipv4Addr) -> bool {
    !IGNORED.iter().any(|p| name.starts_with(p)) && !ip.is_loopback() && !ip.is_link_local()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtra_interfaces_y_direcciones() {
        let v4 = |s: &str| s.parse::<Ipv4Addr>().unwrap();
        assert!(relevant("en0", &v4("192.168.1.20")));
        assert!(!relevant("en0", &v4("169.254.3.4")));
        assert!(
            !relevant("utun4", &v4("10.8.0.6")),
            "la propia VPN no cuenta"
        );
        assert!(!relevant("bridge100", &v4("192.168.64.1")));
        assert!(!relevant("lo0", &v4("127.0.0.1")));
    }

    #[test]
    fn huella_real_ordenada_y_sin_loopback() {
        let fp = fingerprint();
        assert!(fp.windows(2).all(|w| w[0] < w[1]));
        assert!(fp.iter().all(|(n, _)| !n.starts_with("lo")));
    }
}
