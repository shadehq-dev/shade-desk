//! Coolify's API, on a stand-in: the token goes in the header, ids are checked, and its answers are read.

mod fixtures;

use desk_core::clients::Client;
use desk_core::coolify;

fn client(address: String) -> Client {
    Client {
        name: "voorbeeld".into(),
        coolify: address,
        ssh: "voorbeeld-server".into(),
    }
}

const APPS: &str = r#"[{"uuid":"zz9","name":"web","fqdn":"https://www.example.org","git_branch":"main","status":"running"},{"uuid":"bad uuid","name":"odd"},{"uuid":"aa1","name":"api","fqdn":null,"git_branch":"main","status":"running:healthy","id":7}]"#;

#[test]
fn it_lists_applications_with_the_token_in_the_header() {
    let (address, asked) = fixtures::fake_http(vec![
        ("/api/v1/version", 200, "4.0.0-beta.420"),
        ("/api/v1/applications", 200, APPS),
    ]);
    let client = client(address);
    assert_eq!(coolify::version(&client, "1|token").unwrap(), "4.0.0-beta.420");
    let apps = coolify::apps(&client, "1|token").unwrap();
    // Sorted by name; one whose id could not go into a path is left out.
    assert_eq!(
        apps.iter().map(|app| app.uuid.as_str()).collect::<Vec<_>>(),
        ["aa1", "zz9"]
    );
    assert_eq!(apps[0].fqdn, None);
    let asked = asked.lock().unwrap();
    assert!(asked.iter().all(|(_, authorization)| authorization == "Bearer 1|token"));
}

#[test]
fn it_deploys_by_id_and_says_why_coolify_refused() {
    let (address, asked) = fixtures::fake_http(vec![
        (
            "/api/v1/deploy?uuid=aa1",
            200,
            r#"{"deployments":[{"message":"Application api deployment queued.","resource_uuid":"aa1","deployment_uuid":"dd4"}]}"#,
        ),
        ("/api/v1/applications/aa1", 401, r#"{"message":"Unauthenticated."}"#),
    ]);
    let client = client(address);
    let deploy = coolify::deploy(&client, "1|token", "aa1").unwrap();
    assert_eq!(deploy.deployment_uuid, "dd4");
    let refused = coolify::app(&client, "1|token", "aa1").unwrap_err().0;
    assert!(
        refused.contains("401") && refused.contains("token was refused"),
        "{refused}"
    );
    assert!(!refused.contains("1|token"));
    // An id that is not one never reaches Coolify.
    assert!(coolify::deploy(&client, "1|token", "aa1&force=true").is_err());
    assert_eq!(asked.lock().unwrap().len(), 2);
}
