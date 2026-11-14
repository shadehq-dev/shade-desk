//! A site's RustFS (plans/d4-plan-2026-11-14.md, section 3): the site's uploads over S3, in the bucket `uploads`, which
//! visitors read without signing (its objects only; the bucket cannot be listed). Its data is in the site's folder.
//! RustFS makes a bucket of a folder in its data folder, so the bucket is a folder made before it starts; its policy
//! is set with the `curl` in its image, which signs the request (`--aws-sigv4`), the keys on its stdin.

use crate::command::{output_with_input, quiet};
use crate::container::{Container, folder_hash, publish};
use crate::home::Home;
use crate::registry::Site;
use crate::site::{FILES_BUCKET, Ports};
use crate::{Error, Result};
use std::path::PathBuf;
use std::time::Duration;

pub const IMAGE: &str = "rustfs/rustfs:1.0.4@sha256:ed9210d6411d77ffceb70d94b964a3cb7d225983368bc25bebe01e995293dcc2";

/// Where the site's RustFS keeps its data: one folder per bucket, and its own `.rustfs.sys`.
pub fn data_dir(home: &Home, site: &str) -> PathBuf {
    home.site_dir(site).join("files")
}

/// The site's RustFS container, with its access key and secret (`site::files_keys`).
pub fn container(home: &Home, site: &Site, keys: (String, String)) -> Container {
    let dir = home.site_dir(&site.name);
    let ports = Ports::of(site);
    let mut options = Vec::new();
    options.extend(publish(ports.files, 9000));
    options.extend(publish(ports.files_console, 9001));
    options.extend([
        "-v".to_string(),
        format!("{}:/data", data_dir(home, &site.name).display()),
        "-e".to_string(),
        "RUSTFS_CONSOLE_ENABLE=true".to_string(),
    ]);
    Container {
        name: format!("shade-desk-{}-files-{}", site.name, folder_hash(&dir)),
        what: format!("{}'s RustFS", site.name),
        options,
        image: IMAGE.to_string(),
        args: Vec::new(),
        secrets: vec![
            ("RUSTFS_ACCESS_KEY".to_string(), keys.0),
            ("RUSTFS_SECRET_KEY".to_string(), keys.1),
        ],
        published: vec![ports.files, ports.files_console],
    }
}

/// The bucket's folder, made before RustFS starts.
pub fn make_bucket(home: &Home, site: &str) -> Result<()> {
    std::fs::create_dir_all(data_dir(home, site).join(FILES_BUCKET))?;
    Ok(())
}

/// What visitors may do without signing: read the bucket's objects.
pub fn policy() -> String {
    serde_json::json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": ["*"] },
            "Action": ["s3:GetObject"],
            "Resource": [format!("arn:aws:s3:::{FILES_BUCKET}/*")],
        }],
    })
    .to_string()
}

/// Waits until the started RustFS answers, then sets the bucket's policy (each start: it is the same each time). Its
/// health answers before its storage is ready, which answers 503 meanwhile, so that is waited out too.
pub fn prepare(container: &Container) -> Result<()> {
    let user = container
        .secrets
        .iter()
        .map(|(_, value)| value.as_str())
        .collect::<Vec<_>>()
        .join(":");
    let mut last = String::new();
    for _ in 0..80 {
        let answer = output_with_input(
            quiet("docker")
                .args(["exec", "-i", &container.name, "curl", "-s", "-K", "-"])
                .args([
                    "--aws-sigv4",
                    "aws:amz:us-east-1:s3",
                    "-X",
                    "PUT",
                    "--data",
                    &policy(),
                    "-w",
                    "%{http_code}",
                    &format!("http://127.0.0.1:9000/{FILES_BUCKET}?policy"),
                ]),
            &format!("user = \"{user}\"\n"),
            "setting the bucket's policy",
        );
        match answer {
            Ok(answer) if answer.ends_with("204") || answer.ends_with("200") => return Ok(()),
            // Not up yet (curl cannot connect), or up with its storage not ready.
            Ok(answer) if answer.ends_with("503") || answer.ends_with("000") => last = answer,
            Ok(answer) => return Err(Error::new(format!("RustFS refused the bucket's policy: {answer}"))),
            Err(error) => last = error.0,
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(Error::new(format!("{} does not answer: {last}", container.what)))
}
