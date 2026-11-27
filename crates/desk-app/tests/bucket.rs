use desk_app::bucket::{BucketFolder, BucketObject, from, object_url};
use desk_core::services::bucket;

#[test]
fn an_object_opens_on_the_sites_files_host() {
    assert_eq!(
        object_url("blog", "media/a b.jpg"),
        "http://files.blog.localhost:4780/uploads/media/a%20b.jpg"
    );
}

#[test]
fn a_listing_gets_each_objects_address() {
    let listing = from(
        "blog",
        bucket::Listing {
            prefix: "media/".into(),
            folders: vec![bucket::Folder {
                prefix: "media/2026/".into(),
                name: "2026".into(),
            }],
            objects: vec![bucket::Object {
                key: "media/a.jpg".into(),
                name: "a.jpg".into(),
                size: 5_000_000_000,
                modified: "2026-11-27T10:00:00.000Z".into(),
            }],
            cut: true,
        },
    );
    assert_eq!(
        listing.folders,
        vec![BucketFolder {
            prefix: "media/2026/".into(),
            name: "2026".into()
        }]
    );
    assert_eq!(
        listing.objects,
        vec![BucketObject {
            key: "media/a.jpg".into(),
            name: "a.jpg".into(),
            size: 5_000_000_000.0,
            modified: "2026-11-27T10:00:00.000Z".into(),
            url: "http://files.blog.localhost:4780/uploads/media/a.jpg".into(),
        }]
    );
    assert!(listing.cut);
}
