//! Clients: what is refused before it is kept, and the token kept apart from the list.

mod fixtures;

use desk_core::clients::{Client, Clients, check_coolify, check_id, check_name, check_ssh, check_token, token};
use desk_core::home::Home;
use fixtures::TempDir;

#[test]
fn a_coolify_address_is_https_and_a_host_only() {
    assert_eq!(
        check_coolify("https://coolify.example.org/").unwrap(),
        "https://coolify.example.org"
    );
    assert_eq!(
        check_coolify("https://coolify.example.org:8000").unwrap(),
        "https://coolify.example.org:8000"
    );
    // Plain http only on this machine, for a stand-in.
    assert!(check_coolify("http://127.0.0.1:9000").is_ok());
    assert!(check_coolify("http://coolify.example.org").is_err());
    assert!(check_coolify("https://coolify.example.org/api").is_err());
    assert!(check_coolify("https://user@coolify.example.org").is_err());
    assert!(check_coolify("coolify.example.org").is_err());
}

#[test]
fn an_ssh_host_is_never_an_option_and_an_id_is_letters_and_digits() {
    assert_eq!(check_ssh("client-server").unwrap(), "client-server");
    assert!(check_ssh("deploy@203.0.113.7").is_ok());
    assert!(check_ssh("-oProxyCommand=calc").is_err());
    assert!(check_ssh("host; rm -rf /").is_err());
    assert!(check_ssh("").is_err());
    assert!(check_id("k8s0c4wgg8").is_ok());
    assert!(check_id("abc;ls").is_err());
    assert!(check_id("../x").is_err());
    assert!(check_name("voorbeeld").is_ok());
    assert!(check_name("Voorbeeld").unwrap_err().0.contains("a client's name"));
}

#[test]
fn a_token_is_one_line() {
    assert_eq!(check_token(" 1|abcDEF \n").unwrap(), "1|abcDEF");
    assert!(check_token("").is_err());
    assert!(check_token("two words").is_err());
}

#[test]
fn the_token_is_kept_apart_from_the_list_and_goes_with_the_client() {
    let dir = TempDir::new();
    let home = Home::at(dir.path());
    let client = Client {
        name: "voorbeeld".into(),
        coolify: "https://coolify.example.org".into(),
        ssh: "voorbeeld-server".into(),
    };
    let mut clients = Clients::load(&home).unwrap();
    clients.put(&home, client.clone(), "1|secret").unwrap();
    let list = std::fs::read_to_string(dir.path().join("clients.json")).unwrap();
    assert!(!list.contains("secret"));
    assert_eq!(Clients::load(&home).unwrap().clients, vec![client]);
    assert_eq!(token(&home, "voorbeeld").unwrap(), "1|secret");
    clients.remove(&home, "voorbeeld").unwrap();
    assert!(Clients::load(&home).unwrap().clients.is_empty());
    assert!(token(&home, "voorbeeld").is_err());
    assert!(clients.remove(&home, "voorbeeld").is_err());
}
