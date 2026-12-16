//! Ping ICMP user-mode via `IcmpSendEcho` (aucun privilège admin, aucun socket brut).
use std::ffi::c_void;
use std::net::Ipv4Addr;

use windows::Win32::NetworkManagement::IpHelper::{IcmpCreateFile, IcmpSendEcho, ICMP_ECHO_REPLY};

use super::raii::IcmpHandle;

const PAYLOAD: [u8; 8] = *b"aether!!";
/// `IP_SUCCESS` (ipexport.h).
const IP_SUCCESS: u32 = 0;

/// Envoie un écho ICMP bloquant (au plus `timeout_ms`). `None` si hors-ligne / timeout.
pub fn ping(target: Ipv4Addr, timeout_ms: u32) -> Option<u32> {
    // SAFETY: appel sans paramètre ; le handle retourné est exclusivement confié à `IcmpHandle`.
    let handle = unsafe { IcmpHandle::new(IcmpCreateFile().ok()?) }?;

    // Tampon : une réponse + charge utile + 8 octets d'erreur ICMP (doc MSDN).
    let mut reply = [0u8; std::mem::size_of::<ICMP_ECHO_REPLY>() + PAYLOAD.len() + 8 + 16];
    // L'adresse est attendue en ordre réseau : les octets bruts dans l'ordre mémoire.
    let dest = u32::from_ne_bytes(target.octets());

    // SAFETY: `handle` est valide pendant l'appel ; `PAYLOAD` et `reply` vivent sur la
    // pile pendant tout l'appel synchrone et leurs tailles exactes sont transmises.
    let count = unsafe {
        IcmpSendEcho(
            handle.raw(),
            dest,
            PAYLOAD.as_ptr().cast::<c_void>(),
            PAYLOAD.len() as u16,
            None,
            reply.as_mut_ptr().cast::<c_void>(),
            reply.len() as u32,
            timeout_ms,
        )
    };
    if count == 0 {
        return None;
    }
    // SAFETY: `count > 0` garantit qu'une structure `ICMP_ECHO_REPLY` a été écrite en
    // tête du tampon ; `read_unaligned` évite toute hypothèse d'alignement.
    let echo = unsafe { std::ptr::read_unaligned(reply.as_ptr().cast::<ICMP_ECHO_REPLY>()) };
    (echo.Status == IP_SUCCESS).then_some(echo.RoundTripTime)
}
