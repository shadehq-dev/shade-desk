use desk_core::ports;
use std::net::TcpListener;

#[test]
fn desk_never_takes_shades_ports() {
    for port in [ports::CONTROL, ports::PROXY, ports::POSTGRES, ports::VALKEY] {
        assert!(!ports::is_shades(port), "{port}");
    }
    for slot in 0..ports::MAX_SITES {
        for port in ports::block(slot)..ports::block(slot) + ports::BLOCK_SIZE {
            assert!(!ports::is_shades(port), "{port}");
        }
    }
    // The e2e API of slot 8, the edges of slots 0, 4, 5 and 9, and SHADE's development servers.
    for port in [5141, 4341, 4310, 4743, 4810, 5243, 3000, 4000, 5431, 5432, 6379] {
        assert!(ports::is_shades(port), "{port}");
    }
    // Between the slots' blocks.
    for port in [4344, 4409, 4744, 4809, 5244] {
        assert!(!ports::is_shades(port), "{port}");
    }
}

#[test]
fn the_pnpm_dev_server_ports_are_shades_and_listed_on_their_own() {
    assert_eq!(ports::DEV_SERVERS.len(), 3);
    for port in ports::DEV_SERVERS {
        assert!(ports::is_shades(port), "{port}");
        assert!(ports::SHADE_DEVELOPMENT.contains(&port), "{port}");
    }
}

#[test]
fn a_held_port_is_not_free() {
    let held = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = held.local_addr().unwrap().port();
    assert!(!ports::is_free(port));
    drop(held);
    assert!(ports::is_free(port));
}

#[test]
fn a_port_held_on_every_address_or_ipv6_only_is_not_free() {
    let everywhere = TcpListener::bind(("0.0.0.0", 0)).unwrap();
    assert!(!ports::is_free(everywhere.local_addr().unwrap().port()));
    if let Ok(v6) = TcpListener::bind(("::1", 0)) {
        assert!(!ports::is_free(v6.local_addr().unwrap().port()));
    }
}
