//! A folder of the site's file bucket as the window shows it: the daemon's listing, with each object's address on
//! the site's `files.<site>.localhost`, where its uploads are read.

use desk_core::services::bucket;
use serde::Serialize;
use specta::Type;

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BucketObject {
    pub key: String,
    pub name: String,
    /// In bytes (a number, which TypeScript holds exactly up to 9 PB).
    pub size: f64,
    pub modified: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BucketFolder {
    pub prefix: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BucketListing {
    pub prefix: String,
    pub folders: Vec<BucketFolder>,
    pub objects: Vec<BucketObject>,
    pub cut: bool,
}

/// An object's address: the bucket's on the site's files host, each part of its key percent-encoded.
pub fn object_url(site: &str, key: &str) -> String {
    format!(
        "{}/{}/{}",
        desk_core::site::files_url(site),
        desk_core::site::FILES_BUCKET,
        bucket::encode(key, true)
    )
}

pub fn from(site: &str, listing: bucket::Listing) -> BucketListing {
    BucketListing {
        prefix: listing.prefix,
        folders: listing
            .folders
            .into_iter()
            .map(|folder| BucketFolder {
                prefix: folder.prefix,
                name: folder.name,
            })
            .collect(),
        objects: listing
            .objects
            .into_iter()
            .map(|object| BucketObject {
                url: object_url(site, &object.key),
                size: object.size as f64,
                key: object.key,
                name: object.name,
                modified: object.modified,
            })
            .collect(),
        cut: listing.cut,
    }
}
