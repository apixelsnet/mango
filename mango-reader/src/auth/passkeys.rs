//! Passkeys (WebAuthn): signing in with what unlocks the device, in place of the password
//! and the authenticator's code.
//!
//! What a passkey shows is a signature over a challenge made here, together with the page
//! that asked. The browser fills in the page, and offers a passkey only under the name it
//! was made for, so a look-alike site gets nothing that opens Mango. The device must have
//! checked who holds it, by a fingerprint, a face or a PIN: that makes it two factors.
//!
//! Nothing is asked about the make of the device ("none" attestation), so its public key
//! is taken as the browser gives it, on the word of the account's signed-in holder.

use super::*;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use p256::ecdsa::{self, signature::Verifier};
use rsa::pkcs8::DecodePublicKey;

const MAX_PASSKEYS: i64 = 20;
/// How long a challenge may be answered.
const ANSWER_SECS: i64 = 300;
const ES256: i64 = -7;
const RS256: i64 = -257;
/// What comes before the point in a P-256 key's SubjectPublicKeyInfo.
const P256_PREFIX: [u8; 26] =
    [0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00];
/// The device's holder was there, and it checked who they are.
const PRESENT_AND_VERIFIED: u8 = 0x01 | 0x04;
const HAS_CREDENTIAL: u8 = 0x40;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Passkey {
    id: i64,
    name: String,
    /// The name of Mango it works under.
    host: String,
    created_at: i64,
    used_at: Option<i64>,
}

/// A passkey the browser made, its parts base64url.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Made {
    #[serde(default)]
    name: String,
    client_data: String,
    authenticator_data: String,
    public_key: String,
    algorithm: i64,
}

/// A passkey's answer to a challenge.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    id: String,
    client_data: String,
    authenticator_data: String,
    signature: String,
}

/// What the browser says it signed for.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClientData {
    r#type: String,
    challenge: String,
    origin: String,
    #[serde(default)]
    cross_origin: bool,
}

fn refused() -> AppError {
    AppError::new(401, "wrong_passkey", "That passkey does not open an account here")
}

fn bytes(text: &str) -> Result<Vec<u8>> {
    B64.decode(text.trim_end_matches('=')).map_err(|_| AppError::bad_request("That is not a passkey's answer"))
}

/// The page a call comes from: its origin, and the host in it.
fn page(headers: &HeaderMap) -> Result<(String, String)> {
    let origin = origin(headers)?;
    match reqwest::Url::parse(&origin).ok().and_then(|url| url.domain().map(str::to_owned)) {
        Some(host) => Ok((origin, host)),
        None => Err(AppError::bad_request("Passkeys work where Mango is opened by a name, not by an address made of numbers")),
    }
}

/// The challenge in what the browser signed, when it signed it for this page.
fn challenge_in(client: &[u8], kind: &str, origin: &str) -> Option<String> {
    let client: ClientData = serde_json::from_slice(client).ok()?;
    (client.r#type == kind && client.origin == origin && !client.cross_origin).then_some(client.challenge)
}

/// What a device says besides: how often it was used and, when it is new, its id. None
/// unless it speaks to `host` and checked its holder.
fn device_says(data: &[u8], host: &str) -> Option<(i64, Option<Vec<u8>>)> {
    let flags = *data.get(32)?;
    if data[..32] != Sha256::digest(host.as_bytes())[..] || flags & PRESENT_AND_VERIFIED != PRESENT_AND_VERIFIED {
        return None;
    }
    let counter = i64::from(u32::from_be_bytes(data.get(33..37)?.try_into().ok()?));
    if flags & HAS_CREDENTIAL == 0 {
        return Some((counter, None));
    }
    // Sixteen bytes name the make of the device; then the id's length, and the id.
    let length = usize::from(u16::from_be_bytes(data.get(53..55)?.try_into().ok()?));
    Some((counter, Some(data.get(55..55 + length)?.to_vec())))
}

/// Whether `signature` is `key`'s over `message`. With no signature: whether the key is one that can be used.
fn verifies(key: &[u8], algorithm: i64, message: &[u8], signature: Option<&[u8]>) -> bool {
    match algorithm {
        ES256 => {
            let point = key.strip_prefix(&P256_PREFIX).and_then(|point| ecdsa::VerifyingKey::from_sec1_bytes(point).ok());
            point.is_some_and(|key| signature.is_none_or(|text| ecdsa::Signature::from_der(text).is_ok_and(|signature| key.verify(message, &signature).is_ok())))
        }
        RS256 => rsa::PublicKey::from_public_key_der(key).is_ok_and(|key| {
            let key = rsa::pkcs1v15::VerifyingKey::<Sha256>::new(key);
            signature.is_none_or(|text| {
                rsa::pkcs1v15::Signature::try_from(text).is_ok_and(|signature| rsa::signature::Verifier::verify(&key, message, &signature).is_ok())
            })
        }),
        _ => false,
    }
}

impl Auth {
    async fn passkeys(&self, headers: &HeaderMap) -> Result<Vec<Passkey>> {
        let who = self.session(headers).ok_or_else(signed_out)?;
        self.db
            .call(move |conn| {
                let mut stmt = conn.prepare("SELECT id, name, host, created_at, used_at FROM passkeys WHERE user_id = ?1 ORDER BY id DESC")?;
                let rows =
                    stmt.query_map([who.id], |r| Ok(Passkey { id: r.get(0)?, name: r.get(1)?, host: r.get(2)?, created_at: r.get(3)?, used_at: r.get(4)? }))?;
                Ok(rows.collect::<rusqlite::Result<_>>()?)
            })
            .await
    }

    /// What the browser needs to make a passkey. Takes the password: a passkey outlives the
    /// session it was made in, and a change of password.
    async fn offer_passkey(&self, from: IpAddr, headers: &HeaderMap, password: String) -> Result<serde_json::Value> {
        let who = self.session(headers).ok_or_else(signed_out)?;
        let (_, host) = page(headers)?;
        self.confirm_password(from, &who, password).await?;
        let user = who.id;
        let known = self
            .db
            .call(move |conn| {
                let mut stmt = conn.prepare("SELECT credential FROM passkeys WHERE user_id = ?1")?;
                let rows = stmt.query_map([user], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(rows)
            })
            .await?;
        if known.len() as i64 >= MAX_PASSKEYS {
            return Err(AppError::new(409, "too_many", format!("An account has at most {MAX_PASSKEYS} passkeys. Remove one first.")));
        }
        // A device keeps one passkey for each of these: it tells apart accounts, and Mangos under one name.
        let handle = Sha256::digest(format!("{}:{}:{}", self.cookie, who.id, self.account(who.id)?.created_at));
        Ok(json!({
            "challenge": self.ticket(&format!("add-passkey:{}:{host}", who.id))?,
            "host": host,
            "user": { "id": B64.encode(handle), "name": who.name },
            "algorithms": [ES256, RS256],
            "known": known,
        }))
    }

    async fn add_passkey(&self, headers: &HeaderMap, made: Made) -> Result<()> {
        let who = self.session(headers).ok_or_else(signed_out)?;
        let (origin, host) = page(headers)?;
        let unfit = || AppError::bad_request("The browser's passkey does not fit. Try again.");
        let challenge = challenge_in(&bytes(&made.client_data)?, "webauthn.create", &origin).ok_or_else(unfit)?;
        if !self.spend(&format!("add-passkey:{}:{host}", who.id), &challenge, ANSWER_SECS) {
            return Err(AppError::new(409, "too_late", "That took too long. Start again."));
        }
        let (counter, credential) = device_says(&bytes(&made.authenticator_data)?, &host).ok_or_else(unfit)?;
        let credential = credential.filter(|id| !id.is_empty() && id.len() <= 1023).ok_or_else(unfit)?;
        let key = bytes(&made.public_key)?;
        if !verifies(&key, made.algorithm, &[], None) {
            return Err(unfit());
        }
        let name: String = made.name.trim().chars().filter(|c| !c.is_control()).take(MAX_NOTE).collect();
        let name = if name.is_empty() { "Passkey".to_owned() } else { name };
        self.db
            .call(move |conn| {
                conn.execute(
                    "INSERT INTO passkeys (user_id, credential, key, algorithm, counter, host, name, created_at)
                     SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8 WHERE (SELECT count(*) FROM passkeys WHERE user_id = ?1) < ?9",
                    params![who.id, B64.encode(credential), key, made.algorithm, counter, host, name, db::now(), MAX_PASSKEYS],
                )
                .map_err(|e| match e.sqlite_error_code() {
                    Some(rusqlite::ErrorCode::ConstraintViolation) => AppError::new(409, "known_passkey", "That passkey is in use already"),
                    _ => e.into(),
                })?;
                Ok(())
            })
            .await?;
        self.reload().await
    }

    async fn remove_passkey(&self, headers: &HeaderMap, id: i64) -> Result<()> {
        let who = self.session(headers).ok_or_else(signed_out)?;
        let provider = self.provider.is_some();
        self.db
            .call(move |conn| {
                let tx = conn.transaction()?;
                if tx.execute("DELETE FROM passkeys WHERE id = ?1 AND user_id = ?2", [id, who.id])? == 0 {
                    return Err(AppError::not_found("No such passkey"));
                }
                still_opens(&tx, who.id, provider)?;
                tx.commit()?;
                Ok(())
            })
            .await?;
        self.reload().await
    }

    /// Signs in the account whose passkey answered. Names nobody until then: the passkey does.
    async fn passkey_login(&self, from: IpAddr, headers: &HeaderMap, answer: Answer) -> Result<String> {
        if !self.has_password() {
            return Err(setup_required());
        }
        let from = bucket(from);
        let wait = wait_in(&self.strikes, &from);
        if wait > 0 {
            return Err(too_many(wait));
        }
        let user = self.passkey_holder(headers, answer).await.inspect_err(|why| {
            if why.code == "wrong_passkey" {
                self.strike(from);
            }
        })?;
        self.start_session(user, agent(headers)).await
    }

    async fn passkey_holder(&self, headers: &HeaderMap, answer: Answer) -> Result<i64> {
        let (origin, host) = page(headers)?;
        let (client, data, signature) = (bytes(&answer.client_data)?, bytes(&answer.authenticator_data)?, bytes(&answer.signature)?);
        let challenge = challenge_in(&client, "webauthn.get", &origin).ok_or_else(refused)?;
        let (counter, _) = device_says(&data, &host).ok_or_else(refused)?;
        let (credential, wanted) = (B64.encode(bytes(&answer.id)?), host.clone());
        let found = self
            .db
            .call(move |conn| {
                let find = "SELECT id, user_id, key, algorithm FROM passkeys WHERE credential = ?1 AND host = ?2";
                Ok(conn
                    .query_row(find, params![credential, wanted], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, Vec<u8>>(2)?, r.get::<_, i64>(3)?)))
                    .optional()?)
            })
            .await?;
        let (id, user, key, algorithm) = found.ok_or_else(refused)?;
        let signed = [data.as_slice(), &Sha256::digest(&client)].concat();
        if !verifies(&key, algorithm, &signed, Some(&signature)) {
            return Err(refused());
        }
        // Only now, so that nobody but a passkey's holder can fill the list of spent ones.
        if !self.spend(&format!("passkey:{host}"), &challenge, ANSWER_SECS) {
            return Err(AppError::new(409, "too_late", "That took too long. Start again."));
        }
        // A count that does not go up means the passkey was copied. Most devices do not count, and say 0.
        let count = "UPDATE passkeys SET counter = ?1, used_at = ?2 WHERE id = ?3 AND (counter < ?1 OR (counter = 0 AND ?1 = 0))";
        match self.db.call(move |conn| Ok(conn.execute(count, params![counter, db::now(), id])?)).await? {
            1 => Ok(user),
            _ => {
                tracing::warn!("a passkey of account {user} was refused: its count of uses went back, as a copy's would");
                Err(refused())
            }
        }
    }
}

pub async fn list(State(server): State<Spaces>, headers: HeaderMap) -> Result<Json<serde_json::Value>> {
    Ok(Json(json!({ "passkeys": server.auth.passkeys(&headers).await? })))
}

pub async fn offer(
    State(server): State<Spaces>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<Typed>,
) -> Result<Json<serde_json::Value>> {
    Ok(Json(server.auth.offer_passkey(server.auth.caller(peer.ip(), &headers), &headers, body.password).await?))
}

pub async fn add(State(server): State<Spaces>, headers: HeaderMap, Json(made): Json<Made>) -> Result<Json<serde_json::Value>> {
    server.auth.add_passkey(&headers, made).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn remove(State(server): State<Spaces>, headers: HeaderMap, Path(id): Path<i64>) -> Result<Json<serde_json::Value>> {
    server.auth.remove_passkey(&headers, id).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn challenge(State(server): State<Spaces>, headers: HeaderMap) -> Result<Json<serde_json::Value>> {
    let (_, host) = page(&headers)?;
    Ok(Json(json!({ "challenge": server.auth.ticket(&format!("passkey:{host}"))?, "host": host })))
}

pub async fn login(State(server): State<Spaces>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Json(answer): Json<Answer>) -> Result<Response> {
    let token = server.auth.passkey_login(server.auth.caller(peer.ip(), &headers), &headers, answer).await?;
    Ok(with_cookie(&server.auth, &token, &headers))
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::{signature::Signer, SigningKey};
    use std::path::Path;

    const HOST: &str = "mango.example.org";

    /// A device with one passkey, as a browser at `origin` would drive it.
    struct Device {
        key: SigningKey,
        origin: String,
        host: String,
        flags: u8,
        counter: u32,
    }

    impl Device {
        fn new() -> Self {
            Self { key: SigningKey::from_slice(&[7; 32]).unwrap(), origin: format!("https://{HOST}"), host: HOST.into(), flags: PRESENT_AND_VERIFIED, counter: 0 }
        }

        fn client(&self, kind: &str, challenge: &str) -> Vec<u8> {
            json!({ "type": kind, "challenge": challenge, "origin": self.origin, "crossOrigin": false }).to_string().into_bytes()
        }

        fn data(&self, flags: u8) -> Vec<u8> {
            [&Sha256::digest(self.host.as_bytes())[..], &[flags], &self.counter.to_be_bytes()].concat()
        }

        fn made(&self, challenge: &str) -> Made {
            let data = [self.data(self.flags | HAS_CREDENTIAL), vec![0; 16], vec![0, 4], b"\x01\x02\x03\x04".to_vec()].concat();
            let key = [&P256_PREFIX[..], self.key.verifying_key().to_encoded_point(false).as_bytes()].concat();
            let client = self.client("webauthn.create", challenge);
            Made { name: "Phone".into(), client_data: B64.encode(client), authenticator_data: B64.encode(data), public_key: B64.encode(key), algorithm: ES256 }
        }

        fn answer(&self, challenge: &str) -> Answer {
            let (client, data) = (self.client("webauthn.get", challenge), self.data(self.flags));
            let signature: ecdsa::Signature = self.key.sign(&[data.as_slice(), &Sha256::digest(&client)].concat());
            Answer { id: B64.encode([1, 2, 3, 4]), client_data: B64.encode(client), authenticator_data: B64.encode(data), signature: B64.encode(signature.to_der()) }
        }
    }

    fn at(origin: &str, session: &str) -> HeaderMap {
        [(header::ORIGIN, origin.parse().unwrap()), (header::COOKIE, format!("mango_8787={session}").parse().unwrap())].into_iter().collect()
    }

    async fn opened() -> (Arc<Auth>, HeaderMap, IpAddr) {
        let auth = Auth::open(Db::open(Path::new(":memory:")).unwrap(), true, 8787, Some("correct horse".into()), Front::default()).await.unwrap();
        let from = "203.0.113.9".parse().unwrap();
        let session = auth.login(from, "", "correct horse".into(), "", String::new()).await.unwrap();
        (auth, at(&format!("https://{HOST}"), &session), from)
    }

    async fn with_passkey(device: &Device) -> (Arc<Auth>, HeaderMap, IpAddr) {
        let (auth, headers, from) = opened().await;
        let offer = auth.offer_passkey(from, &headers, "correct horse".into()).await.unwrap();
        auth.add_passkey(&headers, device.made(offer["challenge"].as_str().unwrap())).await.unwrap();
        (auth, headers, from)
    }

    fn challenge(auth: &Auth) -> String {
        auth.ticket(&format!("passkey:{HOST}")).unwrap()
    }

    #[tokio::test]
    async fn a_passkey_signs_its_holder_in_once_for_each_challenge() {
        let device = Device::new();
        let (auth, headers, from) = with_passkey(&device).await;
        assert!(auth.status(&HeaderMap::new(), false, None).passkeys);
        let given = challenge(&auth);
        let token = auth.passkey_login(from, &headers, device.answer(&given)).await.unwrap();
        assert_eq!(auth.session(&at("https://mango.example.org", &token)).unwrap().id, OWNER);
        assert_eq!(auth.passkey_login(from, &headers, device.answer(&given)).await.unwrap_err().code, "too_late", "an answer seen once is spent");
        assert!(auth.passkeys(&headers).await.unwrap()[0].used_at.is_some());

        let id = auth.passkeys(&headers).await.unwrap()[0].id;
        auth.remove_passkey(&headers, id).await.unwrap();
        assert_eq!(auth.passkey_login(from, &headers, device.answer(&challenge(&auth))).await.unwrap_err().code, "wrong_passkey");
        assert!(!auth.status(&HeaderMap::new(), false, None).passkeys);
    }

    #[tokio::test]
    async fn an_answer_that_is_not_for_this_mango_is_refused() {
        let (auth, headers, from) = with_passkey(&Device::new()).await;
        let wrong = |change: fn(&mut Device)| {
            let mut device = Device::new();
            change(&mut device);
            device
        };
        for (what, device) in [
            ("another page", wrong(|d| d.origin = "https://mango.example.net".into())),
            ("another host", wrong(|d| d.host = "example.org".into())),
            ("a holder who was not checked", wrong(|d| d.flags = 1)),
            ("another key", wrong(|d| d.key = SigningKey::from_slice(&[8; 32]).unwrap())),
        ] {
            assert_eq!(auth.passkey_login(from, &headers, device.answer(&challenge(&auth))).await.unwrap_err().code, "wrong_passkey", "{what}");
        }
        assert_eq!(auth.passkey_login(from, &headers, Device::new().answer("bm90IG91cnM")).await.unwrap_err().code, "too_late", "a challenge not made here");
        // Under another name of Mango's the same passkey is not looked for.
        let mut elsewhere = Device::new();
        (elsewhere.origin, elsewhere.host) = ("https://other.example.org".into(), "other.example.org".into());
        let there = at("https://other.example.org", "");
        let given = auth.ticket("passkey:other.example.org").unwrap();
        assert_eq!(auth.passkey_login(from, &there, elsewhere.answer(&given)).await.unwrap_err().code, "wrong_passkey");
        // Five wrong ones, and the address waits like after wrong passwords. A few more, so that the wait is not over at once.
        (0..5).for_each(|_| auth.strike(from));
        assert_eq!(auth.passkey_login(from, &headers, Device::new().answer(&challenge(&auth))).await.unwrap_err().code, "too_many_tries");
    }

    /// Older Windows machines make RSA keys. This one, and its signature, are OpenSSL's.
    #[test]
    fn an_rsa_key_verifies_too() {
        let key = bytes("MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAr-fbdN2Tggve9xV08xpnr5w7LK9fFJgVtjKX0aniUerkOLkqz0rh1gvG46qzUqA22Yx1YScCpH8donmzFO0ZuReGD7KFnD2cjaYrdrDJAmZma8v2-Z0rB6wVievP46SuYBxjkCQeJLw_IVBQYGgzH98xH21YNmBitzlxsLKHAAlDXPqkddh10aAzK2mgcv3LqLMnap1bgK6YJLWxui0SxfiLtiY7Ng_Y7mXSvgZYHvColJ1Wa4oD-VWowi8FNcXOujJH8g8xPggDbOruJrT1OkALU53QSleyuT8v6MHTrJVH8Kn4iDOa49x7coX7K_GHKfd3JgcachrmoohQPIXWjwIDAQAB").unwrap();
        let signature = bytes("aTCxnuq6KEX9i3C8msp2TrfTwWHbsPOaS0MXkm_owE-vCgFwzzj6zZtmh3xUXZJrPz3rxSZUP_vJ6uDWKx2bdGjCTnuSmxjVv0wVBLrM6Q5L5PKkHdOibauQtBRHs4nc7Elks_TA4jBXGH-kdV3WgTEPYkhWaLezlp6_sffWVAY9KSf0hKU8fj7D3RP68gZs77Bz790sUy-6xRdyKoq06q2B5LdZxbve-PLxiWRwzBDkPPm10yPzPxMVT3VXclPVtp0AtkezrI20xFmz5CQlNbaaFfLy0GV5-9JYbLGsBmRsZlxFKqE6cj3XaLNPt0lnIipMVb6AnNBEFt8krLT7fA").unwrap();
        assert!(verifies(&key, RS256, b"signed by a device", Some(&signature)) && verifies(&key, RS256, b"", None));
        assert!(!verifies(&key, RS256, b"signed by another", Some(&signature)));
        assert!(!verifies(&key, ES256, b"signed by a device", Some(&signature)) && !verifies(&key[1..], RS256, b"", None));
    }

    #[tokio::test]
    async fn a_copied_passkey_is_told_by_its_count() {
        let mut device = Device::new();
        device.counter = 5;
        let (auth, headers, from) = with_passkey(&device).await;
        device.counter = 6;
        auth.passkey_login(from, &headers, device.answer(&challenge(&auth))).await.unwrap();
        for old in [6, 5, 0] {
            device.counter = old;
            assert_eq!(auth.passkey_login(from, &headers, device.answer(&challenge(&auth))).await.unwrap_err().code, "wrong_passkey", "{old} after 6");
        }
    }

    #[tokio::test]
    async fn making_a_passkey_takes_the_password_and_a_name() {
        let (auth, headers, from) = opened().await;
        assert_eq!(auth.offer_passkey(from, &headers, "wrong".into()).await.unwrap_err().code, "wrong_password");
        assert_eq!(auth.offer_passkey(from, &HeaderMap::new(), "correct horse".into()).await.unwrap_err().code, "signed_out");
        let mut by_number = headers.clone();
        by_number.insert(header::ORIGIN, "http://10.0.0.1:8787".parse().unwrap());
        assert_eq!(auth.offer_passkey(from, &by_number, "correct horse".into()).await.unwrap_err().status, 400);
        // A challenge for signing in does not add a passkey.
        assert_eq!(auth.add_passkey(&headers, Device::new().made(&challenge(&auth))).await.unwrap_err().code, "too_late");
        let mut odd = Device::new().made(auth.offer_passkey(from, &headers, "correct horse".into()).await.unwrap()["challenge"].as_str().unwrap());
        odd.algorithm = -8;
        assert_eq!(auth.add_passkey(&headers, odd).await.unwrap_err().status, 400);
    }
}
