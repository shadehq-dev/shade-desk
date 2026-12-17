//! Desk's ports, clear of SHADE's own (plans/d1-plan-2026-11-14.md, section 5).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::ops::RangeInclusive;
use std::time::Duration;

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

/// The ports a workspace's own `pnpm dev` takes (the admin, the API, the Astro site), which Desk never takes: when
/// one is held while the folder is a Desk site, a `pnpm dev` runs beside Desk (or an orphaned one from a crash
/// keeps its port), and the workspace's `pnpm dev:stop` frees it.
pub const DEV_SERVERS: [u16; 3] = [3000, 4000, 4321];

/// The first port of block `index`.
pub fn block(index: u16) -> u16 {
    FIRST_BLOCK + index * BLOCK_SIZE
}

/// Whether nothing listens on `port` on this machine. Asked by connecting to it on 127.0.0.1 and ::1 (which also finds
/// a program listening on every address, as Docker does) and by binding it on 127.0.0.1. Never by listening on every
/// address: that would open the port to the network for a moment, and Windows' firewall asks about it.
pub fn is_free(port: u16) -> bool {
    let timeout = Duration::from_millis(250);
    let answers = [IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)]
        .iter()
        .any(|ip| TcpStream::connect_timeout(&SocketAddr::new(*ip, port), timeout).is_ok());
    !answers && TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
}

/// Whether `port` is one SHADE uses for development or its tests, which Desk never takes.
pub fn is_shades(port: u16) -> bool {
    let in_a_slot = (0..=LAST_SLOT).any(|slot| {
        port.checked_sub(slot * SLOT_STEP)
            .is_some_and(|base| SHADE_TESTS.contains(&base))
    });
    in_a_slot || SHADE_DEVELOPMENT.contains(&port)
}
