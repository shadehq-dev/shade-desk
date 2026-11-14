//! The site's RustFS container: its pinned image, ports and data, its keys kept off every command line, and the
//! bucket's policy.

use crate::fixtures::{self, TempDir};
use desk_core::home::Home;
use desk_core::registry::Registry;
use desk_core::services::files;

#[test]
fn rustfs_keeps_the_sites_bucket_in_its_folder_with_its_keys_out_of_sight() {
    let dir = TempDir::new();
    fixtures::shade_checkout(&dir.path().join("blog"));
    let mut registry = Registry::default();
    let site = registry.add(&dir.path().join("blog"), None).unwrap().clone();
    let home = Home::at(dir.path().join("home"));
    let container = files::container(&home, &site, ("access".into(), "secret-key".into()));

    assert!(container.name.starts_with("shade-desk-blog-files-"));
    assert!(container.image.starts_with("rustfs/rustfs:1.0.4@sha256:"));
    assert_eq!(container.published, [5505, 5506]);
    let options = container.options.join(" ");
    assert!(
        options.contains("-p 127.0.0.1:5505:9000 -p 127.0.0.1:5506:9001"),
        "{options}"
    );
    assert!(
        options.contains(&format!("-v {}:/data", files::data_dir(&home, "blog").display())),
        "{options}"
    );
    // The keys go through the docker command's environment, never its arguments.
    assert!(
        !options.contains("access") && !options.contains("secret-key"),
        "{options}"
    );
    assert_eq!(
        container.secrets,
        [
            ("RUSTFS_ACCESS_KEY".to_string(), "access".to_string()),
            ("RUSTFS_SECRET_KEY".to_string(), "secret-key".to_string())
        ]
    );

    files::make_bucket(&home, "blog").unwrap();
    assert!(files::data_dir(&home, "blog").join("uploads").is_dir());
}

#[test]
fn visitors_may_read_the_buckets_objects_only() {
    let policy: serde_json::Value = serde_json::from_str(&files::policy()).unwrap();
    let statements = policy["Statement"].as_array().unwrap();
    assert_eq!(statements.len(), 1);
    assert_eq!(statements[0]["Action"], serde_json::json!(["s3:GetObject"]));
    assert_eq!(statements[0]["Resource"], serde_json::json!(["arn:aws:s3:::uploads/*"]));
}
