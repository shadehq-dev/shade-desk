//! The site's shade-programs host: run as on a server, without gVisor, its token kept off every command line; the
//! checkout its image is built from; the services it lists.

use crate::fixtures::{self, TempDir, write};
use desk_core::home::Home;
use desk_core::registry::Registry;
use desk_core::services::host;

#[test]
fn the_host_runs_as_on_a_server_with_its_token_out_of_sight() {
    let dir = TempDir::new();
    fixtures::shade_checkout(&dir.path().join("blog"));
    let mut registry = Registry::default();
    let site = registry.add(&dir.path().join("blog"), None).unwrap().clone();
    let home = Home::at(dir.path().join("home"));
    let container = host::container(&home, &site, host::tag("abc123"), "t".repeat(48));

    assert!(container.name.starts_with("shade-desk-blog-services-"));
    assert_eq!(container.image, "shade-desk/shade-programs:abc123");
    assert_eq!(container.published, [5507]);
    let options = container.options.join(" ");
    for wanted in [
        "-p 127.0.0.1:5507:8090",
        "-v /var/run/docker.sock:/var/run/docker.sock --group-add 0",
        "SHADE_API_URL=http://host.docker.internal:5500",
        "SHADE_PROGRAMS_GVISOR=off",
        &format!("SHADE_PROGRAMS_CONTAINER={}", container.name),
        &format!("-v {}:/data", container.name),
    ] {
        assert!(options.contains(wanted), "{wanted} in {options}");
    }
    assert!(!options.contains(&"t".repeat(48)), "the token is never an argument");
    assert_eq!(container.secrets[0].0, "SHADE_PROGRAMS_TOKEN");
}

#[test]
fn only_a_shade_programs_checkout_is_taken() {
    let dir = TempDir::new();
    let home = Home::at(dir.path().join("home"));
    assert!(host::checkout(&home).unwrap_err().0.contains("--checkout"));
    let other = dir.path().join("other");
    write(&other, "Dockerfile", "");
    assert!(host::set_checkout(&home, &other).is_err());

    let checkout = dir.path().join("shade-programs");
    write(&checkout, "Dockerfile", "");
    write(&checkout, "src/programs.ts", "");
    write(&checkout, "package.json", r#"{ "name": "@shadestack/programs" }"#);
    host::set_checkout(&home, &checkout).unwrap();
    assert_eq!(host::checkout(&home).unwrap(), checkout);
}

#[test]
fn the_services_it_lists_are_read_by_name_and_odd_names_dropped() {
    let answer = r#"{"programs":[{"name":"echo","status":"running"},{"name":"a b; rm"},{"status":"x"}]}"#;
    assert_eq!(host::service_names(answer).unwrap(), ["echo"]);
    assert!(host::service_names(r#"{"error":{}}"#).is_err());
}
