//! Backups copied off this server: each new backup is also sent to a WebDAV folder or an
//! S3-compatible bucket the account names, and the ones let go of here are deleted there.
//!
//! The place, with its password or secret key, is a reserved setting: only these routes read
//! and write it, and the secret never goes back to the browser. Its address is an address an
//! account names, so it is held to public HTTPS addresses like a store's unless the owner
//! allowed local ones (`MANGO_STORES_LOCAL`).

use crate::{
    db::{now, Db},
    error::{AppError, Result},
    net, settings,
};
use hmac::{Hmac, KeyInit, Mac};
use reqwest::{Client, Method, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::Duration;

/// The place, with its secret. Reserved: `settings::all` leaves it out and `put` refuses it.
pub const KEY: &str = "backup.remote";
/// How the last sending went. Kept apart, so a backup never carries it.
pub const LAST: &str = "backup.remoteLast";
/// The backups let go of here that are still to be deleted there.
pub const GONE: &str = "backup.remoteGone";
/// The most of them remembered.
const GONE_KEPT: usize = 200;
/// The file written to check a place before it is kept, and deleted after.
const CHECK: &str = "mango-check.txt";

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Webdav,
    S3,
}

/// Where backups go. For WebDAV `url` is the folder; for S3 it is the endpoint, with the
/// bucket, region and a prefix for the names. `user` is the user name or the access key,
/// `secret` the password or the secret key.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub kind: Kind,
    pub url: String,
    #[serde(default)]
    pub bucket: String,
    #[serde(default)]
    pub region: String,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub user: String,
    #[serde(default)]
    pub secret: String,
}

/// How the last sending went.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Sent {
    pub at: i64,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct Offsite {
    db: Db,
    http: Client,
    local: bool,
}

impl Offsite {
    pub fn new(db: Db, local: bool) -> Result<Self> {
        let builder =
            Client::builder().user_agent(concat!("Mango/", env!("MANGO_VERSION"))).connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(120));
        let http = net::guard(builder, local).build().map_err(|e| AppError::internal(e.to_string()))?;
        Ok(Self { db, http, local })
    }

    pub async fn place(&self) -> Result<Option<Place>> {
        self.db.call(|conn| Ok(settings::get::<Place>(conn, KEY))).await
    }

    /// The place as the browser sees it: everything but the secret, and how the last sending went.
    pub async fn shown(&self) -> Result<Value> {
        let (place, last) = self.db.call(|conn| Ok((settings::get::<Place>(conn, KEY), settings::get::<Sent>(conn, LAST)))).await?;
        Ok(match place {
            None => json!({ "place": null, "last": null }),
            Some(place) => json!({
                "place": {
                    "kind": place.kind, "url": place.url, "bucket": place.bucket, "region": place.region,
                    "prefix": place.prefix, "user": place.user, "secretSet": !place.secret.is_empty(),
                },
                "last": last,
            }),
        })
    }

    /// Keeps a place once a file could be written there and deleted again. An empty secret
    /// keeps the one set before, so the browser never has to hold it. It is kept for the same
    /// address and user only: another address is not sent a password meant for this one.
    pub async fn set(&self, mut place: Place) -> Result<()> {
        place.url = place.url.trim().trim_end_matches('/').to_owned();
        place.bucket = place.bucket.trim().to_owned();
        place.region = place.region.trim().to_owned();
        place.prefix = place.prefix.trim().trim_start_matches('/').to_owned();
        place.user = place.user.trim().to_owned();
        let old = self.place().await?;
        if let Some(old) = old.as_ref().filter(|old| place.secret.is_empty() && !old.secret.is_empty()) {
            if (place.kind, &place.url, &place.user) == (old.kind, &old.url, &old.user) {
                place.secret = old.secret.clone();
            } else if !place.user.is_empty() {
                let what = if place.kind == Kind::S3 { "secret key" } else { "password" };
                return Err(AppError::bad_request(format!("The address or the user changed. Enter the {what} again: the saved one is not sent elsewhere.")));
            }
        }
        // Another place never had the backups still to be deleted at this one.
        let moved = old.is_none_or(|old| (old.kind, old.url, old.bucket, old.prefix) != (place.kind, place.url.clone(), place.bucket.clone(), place.prefix.clone()));
        self.checked(&place)?;
        self.put(&place, CHECK, b"Mango checks that it can keep backups here.".to_vec()).await?;
        self.delete(&place, CHECK).await?;
        self.db
            .call(move |conn| {
                settings::set(conn, KEY, &serde_json::to_value(&place).map_err(|e| AppError::internal(e.to_string()))?)?;
                if moved {
                    settings::forget(conn, GONE)?;
                }
                settings::forget(conn, LAST)
            })
            .await
    }

    pub async fn forget(&self) -> Result<()> {
        self.db
            .call(|conn| {
                settings::forget(conn, KEY)?;
                settings::forget(conn, GONE)?;
                settings::forget(conn, LAST)
            })
            .await
    }

    /// Sends a backup, and deletes there the ones let go of here. Nothing happens with no
    /// place set. How it went is kept for Settings, and answered.
    pub async fn send(&self, name: &str, file: Vec<u8>, gone: &[String]) -> Option<Sent> {
        let place = self.place().await.ok().flatten()?;
        let outcome = self.put(&place, name, file).await;
        self.let_go(&place, gone, outcome.is_ok()).await;
        let sent = Sent { at: now(), ok: outcome.is_ok(), name: Some(name.to_owned()), error: outcome.err().map(|e| e.message) };
        if let Some(error) = &sent.error {
            tracing::warn!("backup: could not copy {name} off this server: {error}");
        }
        let kept = sent.clone();
        let _ = self.db.call(move |conn| settings::set(conn, LAST, &serde_json::to_value(&kept).unwrap_or_default())).await;
        Some(sent)
    }

    /// Deletes there the backups let go of here, when nothing new is to be sent.
    pub async fn clear(&self, gone: &[String]) {
        if let Ok(Some(place)) = self.place().await {
            self.let_go(&place, gone, true).await;
        }
    }

    /// Deletes backups at `place`, with those that could not be deleted before. While it does
    /// not answer, and for the ones it will not delete, their names are kept for the next time.
    async fn let_go(&self, place: &Place, gone: &[String], answers: bool) {
        let mut names = self.db.call(|conn| Ok(settings::get::<Vec<String>>(conn, GONE))).await.ok().flatten().unwrap_or_default();
        names.extend(gone.iter().filter(|name| !names.contains(name)).cloned().collect::<Vec<_>>());
        if names.is_empty() {
            return;
        }
        let mut left = Vec::new();
        for name in names {
            if !answers {
                left.push(name);
            } else if let Err(e) = self.delete(place, &name).await {
                tracing::warn!("backup: could not delete {name} where backups are copied, trying again with the next backup: {e}");
                left.push(name);
            }
        }
        left.drain(..left.len().saturating_sub(GONE_KEPT));
        let kept = self
            .db
            .call(move |conn| match left.is_empty() {
                true => settings::forget(conn, GONE),
                false => settings::set(conn, GONE, &json!(left)),
            })
            .await;
        if let Err(e) = kept {
            tracing::warn!("backup: could not note what is still to be deleted: {e}");
        }
    }

    /// Whether `name` is the backup last sent, and it went.
    pub async fn sent_last(&self, name: &str) -> bool {
        let last = self.db.call(|conn| Ok(settings::get::<Sent>(conn, LAST))).await.ok().flatten();
        last.is_some_and(|last| last.ok && last.name.as_deref() == Some(name))
    }

    fn checked(&self, place: &Place) -> Result<Url> {
        let url = Url::parse(&place.url).map_err(|_| AppError::bad_request("That is not an address"))?;
        if !matches!(url.scheme(), "https" | "http") || url.host_str().is_none() {
            return Err(AppError::bad_request("Backups go to an http or https address"));
        }
        if net::refusal(&url, self.local).is_some() {
            return Err(AppError::bad_request("Backups go to HTTPS addresses on the internet. MANGO_STORES_LOCAL=on allows this machine’s network and plain HTTP."));
        }
        if !url.username().is_empty() || url.query().is_some() {
            return Err(AppError::bad_request("Put the user name in its own field, and leave anything after ? out"));
        }
        if place.kind == Kind::S3 {
            if place.bucket.is_empty() || place.user.is_empty() || place.secret.is_empty() {
                return Err(AppError::bad_request("A bucket needs its name, an access key and a secret key"));
            }
            if !place.bucket.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_')) {
                return Err(AppError::bad_request("That is not a bucket name"));
            }
        }
        if place.prefix.split('/').any(|part| part == "..") {
            return Err(AppError::bad_request("The folder in the bucket cannot go up"));
        }
        Ok(url)
    }

    /// The address of one file in the place.
    fn address(&self, place: &Place, name: &str) -> Result<Url> {
        let mut url = self.checked(place)?;
        let mut parts: Vec<String> = url.path_segments().map(|parts| parts.filter(|part| !part.is_empty()).map(str::to_owned).collect()).unwrap_or_default();
        if place.kind == Kind::S3 {
            parts.push(place.bucket.clone());
            parts.extend(place.prefix.split('/').filter(|part| !part.is_empty()).map(str::to_owned));
        }
        parts.push(name.to_owned());
        url.path_segments_mut().map_err(|_| AppError::bad_request("That is not an address"))?.clear().extend(&parts);
        Ok(url)
    }

    async fn put(&self, place: &Place, name: &str, file: Vec<u8>) -> Result<()> {
        let url = self.address(place, name)?;
        let answer = self.ask(place, Method::PUT, &url, file.clone()).await?;
        // A WebDAV folder that is not there yet is made, once.
        if place.kind == Kind::Webdav && matches!(answer, StatusCode::CONFLICT | StatusCode::NOT_FOUND) {
            let mut folder = url.clone();
            folder.path_segments_mut().map_err(|_| AppError::internal("address"))?.pop();
            let mkcol = Method::from_bytes(b"MKCOL").map_err(|e| AppError::internal(e.to_string()))?;
            let made = self.ask(place, mkcol, &folder, Vec::new()).await?;
            if !made.is_success() && made != StatusCode::METHOD_NOT_ALLOWED {
                return Err(refused(made));
            }
            let again = self.ask(place, Method::PUT, &url, file).await?;
            return if again.is_success() { Ok(()) } else { Err(refused(again)) };
        }
        if answer.is_success() {
            Ok(())
        } else {
            Err(refused(answer))
        }
    }

    async fn delete(&self, place: &Place, name: &str) -> Result<()> {
        let url = self.address(place, name)?;
        let answer = self.ask(place, Method::DELETE, &url, Vec::new()).await?;
        if answer.is_success() || answer == StatusCode::NOT_FOUND {
            Ok(())
        } else {
            Err(refused(answer))
        }
    }

    async fn ask(&self, place: &Place, method: Method, url: &Url, body: Vec<u8>) -> Result<StatusCode> {
        let mut request = self.http.request(method.clone(), url.clone());
        match place.kind {
            Kind::Webdav => {
                if !place.user.is_empty() || !place.secret.is_empty() {
                    request = request.basic_auth(&place.user, Some(&place.secret));
                }
            }
            Kind::S3 => {
                for (name, value) in signed(place, method.as_str(), url, &body, now()) {
                    request = request.header(name, value);
                }
            }
        }
        let answer =
            request.body(body).send().await.map_err(|e| AppError::new(502, "offsite_error", format!("Could not reach the place for backups: {}", net::told(&e))))?;
        Ok(answer.status())
    }
}

fn refused(status: StatusCode) -> AppError {
    let why = match status.as_u16() {
        401 | 403 => "it did not take the user name and password, or the keys",
        404 => "the folder or bucket is not there",
        507 => "it is full",
        _ => "it refused",
    };
    AppError::new(502, "offsite_error", format!("The place for backups answered {}: {why}", status.as_u16()))
}

/// The headers that sign an S3 request (AWS Signature Version 4), for `at` in epoch seconds.
fn signed(place: &Place, method: &str, url: &Url, body: &[u8], at: i64) -> Vec<(&'static str, String)> {
    let (day, second) = (at.div_euclid(86_400), at.rem_euclid(86_400));
    let (year, month, date) = crate::backups::civil(day);
    let short = format!("{year:04}{month:02}{date:02}");
    let stamp = format!("{short}T{:02}{:02}{:02}Z", second / 3600, second % 3600 / 60, second % 60);
    let region = if place.region.is_empty() { "us-east-1" } else { &place.region };
    let hash = hex::encode(Sha256::digest(body));
    let host = match url.port() {
        Some(port) => format!("{}:{port}", url.host_str().unwrap_or_default()),
        None => url.host_str().unwrap_or_default().to_owned(),
    };
    let canonical =
        format!("{method}\n{}\n\nhost:{host}\nx-amz-content-sha256:{hash}\nx-amz-date:{stamp}\n\nhost;x-amz-content-sha256;x-amz-date\n{hash}", url.path());
    let scope = format!("{short}/{region}/s3/aws4_request");
    let to_sign = format!("AWS4-HMAC-SHA256\n{stamp}\n{scope}\n{}", hex::encode(Sha256::digest(canonical.as_bytes())));
    let mut key = mac(format!("AWS4{}", place.secret).as_bytes(), short.as_bytes());
    for part in [region, "s3", "aws4_request"] {
        key = mac(&key, part.as_bytes());
    }
    let signature = hex::encode(mac(&key, to_sign.as_bytes()));
    vec![
        ("x-amz-date", stamp),
        ("x-amz-content-sha256", hash),
        ("authorization", format!("AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders=host;x-amz-content-sha256;x-amz-date, Signature={signature}", place.user)),
    ]
}

fn mac(key: &[u8], text: &[u8]) -> Vec<u8> {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC takes a key of any length");
    mac.update(text);
    mac.finalize().into_bytes().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bucket(url: &str) -> Place {
        Place {
            kind: Kind::S3,
            url: url.into(),
            bucket: "examplebucket".into(),
            region: "us-east-1".into(),
            prefix: String::new(),
            user: "AKIAIOSFODNN7EXAMPLE".into(),
            secret: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".into(),
        }
    }

    #[test]
    fn s3_requests_are_signed_as_the_specification_says() {
        // The keys and time of AWS's worked examples; the signature was worked out apart from
        // this code, by a short script written from the specification.
        let place = bucket("https://examplebucket.s3.amazonaws.com");
        let url = Url::parse("https://examplebucket.s3.amazonaws.com/test.txt").unwrap();
        let headers = signed(&place, "GET", &url, b"", 1_369_353_600);
        assert_eq!(headers[0], ("x-amz-date", "20130524T000000Z".to_owned()));
        assert_eq!(headers[1].1, "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(
            headers[2].1,
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, SignedHeaders=host;x-amz-content-sha256;x-amz-date, Signature=df548e2ce037944d03f3e68682813b093763996d597cf890ca3d9037fd231eb4"
        );
    }

    #[test]
    fn files_go_under_the_bucket_and_its_prefix() {
        let offsite = Offsite::new(Db::open(std::path::Path::new(":memory:")).unwrap(), false).unwrap();
        let mut place = bucket("https://s3.example.org");
        place.prefix = "mango/backups/".into();
        assert_eq!(
            offsite.address(&place, "mango-20261025-093000.tachibk").unwrap().as_str(),
            "https://s3.example.org/examplebucket/mango/backups/mango-20261025-093000.tachibk"
        );
        let dav = Place {
            kind: Kind::Webdav,
            url: "https://dav.example.org/files/me/Mango/".into(),
            bucket: String::new(),
            region: String::new(),
            prefix: String::new(),
            user: "me".into(),
            secret: "pw".into(),
        };
        assert_eq!(offsite.address(&dav, "a.tachibk").unwrap().as_str(), "https://dav.example.org/files/me/Mango/a.tachibk");
    }

    #[test]
    fn only_public_https_places_unless_the_owner_allows_local_ones() {
        let offsite = Offsite::new(Db::open(std::path::Path::new(":memory:")).unwrap(), false).unwrap();
        assert!(offsite.checked(&bucket("https://s3.example.org")).is_ok());
        for refused in [
            "http://s3.example.org",
            "https://10.0.0.2:9000",
            "https://localhost",
            "ftp://s3.example.org",
            "https://me@s3.example.org",
            "https://s3.example.org/?x=1",
        ] {
            assert!(offsite.checked(&bucket(refused)).is_err(), "{refused}");
        }
        let mut up = bucket("https://s3.example.org");
        up.prefix = "../other".into();
        assert!(offsite.checked(&up).is_err());
        let mut no_key = bucket("https://s3.example.org");
        no_key.secret.clear();
        assert!(offsite.checked(&no_key).is_err());
        let local = Offsite::new(Db::open(std::path::Path::new(":memory:")).unwrap(), true).unwrap();
        assert!(local.checked(&bucket("http://10.0.0.2:9000")).is_ok());
    }

    #[tokio::test]
    async fn a_secret_stays_with_the_address_it_was_given_for() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let offsite = Offsite::new(db.clone(), false).unwrap();
        db.now(|conn| settings::set(conn, KEY, &serde_json::to_value(bucket("https://s3.example.org")).unwrap())).unwrap();
        let mut elsewhere = bucket("https://s3.example.com");
        elsewhere.secret.clear();
        let refused = offsite.set(elsewhere).await.unwrap_err();
        assert!(refused.message.contains("secret key again"), "{}", refused.message);
        assert_eq!(offsite.place().await.unwrap().unwrap().url, "https://s3.example.org", "the place before stands");
    }

    #[tokio::test]
    async fn what_could_not_be_deleted_is_tried_again() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let offsite = Offsite::new(db.clone(), true).unwrap();
        let names = |list: &[&str]| list.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
        let waiting = |db: &Db| db.now(|conn| Ok(settings::get::<Vec<String>>(conn, GONE))).unwrap();
        offsite.clear(&names(&["a"])).await;
        assert_eq!(waiting(&db), None, "with no place set there is nothing to delete");

        // A port nothing listens at.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let closed = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        db.now(|conn| settings::set(conn, KEY, &serde_json::to_value(bucket(&closed)).unwrap())).unwrap();
        assert!(!offsite.send("c", b"x".to_vec(), &names(&["a"])).await.unwrap().ok);
        offsite.clear(&names(&["b", "a"])).await;
        assert_eq!(waiting(&db), Some(names(&["a", "b"])));
    }
}
