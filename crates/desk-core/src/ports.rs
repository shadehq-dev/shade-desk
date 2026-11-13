//! Desk's ports, clear of SHADE's own (plans/d1-plan-2026-11-14.md, section 5).

use std::net::{Ipv4Addr, Ipv6Addr, TcpListener};
use std::ops::RangeInclusive;

/// The daemon's control API.
pub const CONTROL: u16 = 4779;
/// The `<site>.localhost` proxy.
pub const PROXY: u16 = 4780;
/// Desk's own Postgres.
pub const POSTGRES: u16 = 5480;
/// Desk's Valkey container.
pub const VALKEY: u16 = 5481;
/// The first site's block of ports; each site has `BLOCK_SIZE`.
pub const FIRST_BLOCK: u16 = 5500;
pub const BLOCK_SIZE: u16 = 10;
/// As many sites as Valkey has databases.
pub const MAX_SITES: u16 = 16;

/// The ports SHADE's tests use in test slot 0 (shade/scripts/test-slot.mjs); slot n (up to 9) uses them n × 100 higher.
pub const SHADE_TESTS: RangeInclusive<u16> = 4310..=4343;
const SLOT_STEP: u16 = 100;
const LAST_SLOT: u16 = 9;
/// SHADE's own development servers (API, admin, Astro), the compose's Postgres and Valkey, and the installed
/// PostgreSQL service (5431).
pub const SHADE_DEVELOPMENT: [u16; 8] = [3000, 4000, 4321, 5431, 5432, 5433, 6379, 6380];

/// The first port of block `index`.
pub fn block(index: u16) -> u16 {
    FIRST_BLOCK + index * BLOCK_SIZE
}

/// Whether nothing listens on `port` on this machine: it can be bound on every address Desk's processes use. A port
/// held on IPv6 only (Docker's `[::1]`) counts as taken too.
pub fn is_free(port: u16) -> bool {
    let v4 = [Ipv4Addr::LOCALHOST, Ipv4Addr::UNSPECIFIED]
        .iter()
        .all(|ip| TcpListener::bind((*ip, port)).is_ok());
    let v6 = [Ipv6Addr::LOCALHOST, Ipv6Addr::UNSPECIFIED]
        .iter()
        .all(|ip| match TcpListener::bind((*ip, port)) {
            Ok(_) => true,
            // No IPv6 on this machine: nothing can hold the port there.
            Err(error) => error.kind() == std::io::ErrorKind::AddrNotAvailable,
        });
    v4 && v6
}

/// Whether `port` is one SHADE uses for development or its tests, which Desk never takes.
pub fn is_shades(port: u16) -> bool {
    let in_a_slot = (0..=LAST_SLOT).any(|slot| {
        port.checked_sub(slot * SLOT_STEP)
            .is_some_and(|base| SHADE_TESTS.contains(&base))
    });
    in_a_slot || SHADE_DEVELOPMENT.contains(&port)
}
