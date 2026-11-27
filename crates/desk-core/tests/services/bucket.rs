use desk_core::services::bucket::{Folder, Object, check_key, check_prefix, encode, parse_listing};

#[test]
fn keys_and_folders_are_plain_paths() {
    for key in ["a.jpg", "media/2026/a b.jpg", "media/é.png"] {
        assert!(check_key(key).is_ok(), "{key}");
    }
    for key in [
        "",
        "/a.jpg",
        "media/",
        "../a.jpg",
        "media/../a.jpg",
        "./a",
        "a\nb",
        &"a".repeat(1025),
    ] {
        assert!(check_key(key).is_err(), "{key:?}");
    }
    for prefix in ["", "media/", "media/2026/"] {
        assert!(check_prefix(prefix).is_ok(), "{prefix}");
    }
    for prefix in ["media", "/media/", "../", "media/../", "a\u{7}/"] {
        assert!(check_prefix(prefix).is_err(), "{prefix:?}");
    }
}

#[test]
fn keys_are_encoded_as_s3_signs_them() {
    assert_eq!(encode("media/a b+c&d.jpg", true), "media/a%20b%2Bc%26d.jpg");
    assert_eq!(encode("media/", false), "media%2F");
    assert_eq!(encode("é~-_.", true), "%C3%A9~-_.");
}

#[test]
fn a_listing_has_its_folders_and_files_by_name() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><Name>uploads</Name><Prefix>media/</Prefix>
<KeyCount>4</KeyCount><MaxKeys>1000</MaxKeys><Delimiter>/</Delimiter><IsTruncated>false</IsTruncated>
<Contents><Key>media/</Key><Size>0</Size><LastModified>2026-11-27T10:00:00.000Z</LastModified></Contents>
<Contents><Key>media/b &amp; c.png</Key><LastModified>2026-11-27T10:01:00.000Z</LastModified><Size>2048</Size></Contents>
<Contents><Key>media/A.jpg</Key><LastModified>2026-11-27T10:02:00.000Z</LastModified><Size>12</Size></Contents>
<CommonPrefixes><Prefix>media/zz/</Prefix></CommonPrefixes><CommonPrefixes><Prefix>media/2026/</Prefix></CommonPrefixes>
</ListBucketResult>"#;
    let listing = parse_listing("media/", xml).unwrap();
    assert_eq!(
        listing.folders,
        vec![
            Folder {
                prefix: "media/2026/".into(),
                name: "2026".into()
            },
            Folder {
                prefix: "media/zz/".into(),
                name: "zz".into()
            },
        ]
    );
    // The folder's own empty object is not one of its files.
    assert_eq!(
        listing.objects,
        vec![
            Object {
                key: "media/A.jpg".into(),
                name: "A.jpg".into(),
                size: 12,
                modified: "2026-11-27T10:02:00.000Z".into()
            },
            Object {
                key: "media/b & c.png".into(),
                name: "b & c.png".into(),
                size: 2048,
                modified: "2026-11-27T10:01:00.000Z".into()
            },
        ]
    );
    assert!(!listing.cut);
}

#[test]
fn a_cut_listing_says_so_and_an_error_is_no_listing() {
    let cut = parse_listing(
        "",
        "<ListBucketResult><IsTruncated>true</IsTruncated></ListBucketResult>",
    )
    .unwrap();
    assert!(cut.cut && cut.folders.is_empty() && cut.objects.is_empty());
    let error = parse_listing("", "<Error><Code>AccessDenied</Code></Error>").unwrap_err();
    assert!(error.0.contains("AccessDenied"), "{}", error.0);
}
