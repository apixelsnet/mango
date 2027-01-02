//! What the Java host kept, read once when Mango changes over: settings, sign-ins and
//! cookies. It wrote them as Java's own properties files. They are only read here, so the
//! Java host finds them as it left them.

use serde_json::{json, Map, Value};
use std::{collections::BTreeMap, path::Path};

/// The settings of these sources, by the name each is kept under. None: it has none of them.
pub fn settings(folder: &Path, sources: &[i64]) -> Option<Value> {
    let mut found = Map::new();
    for id in sources {
        let name = format!("source_{id}");
        if let Some(entries) = read(&folder.join("settings").join(format!("{name}.xml"))) {
            found.insert(name, Value::Object(values(entries)));
        }
    }
    (!found.is_empty()).then_some(Value::Object(found))
}

/// Each cookie as the site set it, with an address it was set from.
pub fn cookies(folder: &Path) -> Vec<(String, String)> {
    let entries = read(&folder.join("settings").join("cookie_store.xml")).unwrap_or_default();
    let cookies = entries.into_iter().filter_map(|(key, cookie)| {
        let (domain, number) = key.rsplit_once('.')?;
        number.parse::<u32>().ok()?;
        Some((format!("https://{domain}/"), cookie))
    });
    cookies.collect()
}

/// Java keeps each value as text, and a set of them as `key.size`, `key.0`, `key.1` and so on.
fn values(mut entries: BTreeMap<String, String>) -> Map<String, Value> {
    let mut found = Map::new();
    let sizes: Vec<(String, usize)> =
        entries.iter().filter_map(|(key, size)| Some((key.strip_suffix(".size")?.to_owned(), size.parse().ok().filter(|size| *size < 10_000)?))).collect();
    for (key, size) in sizes {
        let places: Vec<String> = (0..size).map(|at| format!("{key}.{at}")).collect();
        if places.iter().all(|place| entries.contains_key(place)) {
            let set: Vec<String> = places.iter().filter_map(|place| entries.remove(place)).collect();
            entries.remove(&format!("{key}.size"));
            found.insert(key, json!(set));
        }
    }
    found.extend(entries.into_iter().map(|(key, value)| (key, Value::String(value))));
    found
}

/// The entries of a properties file. None where there is no such file.
fn read(file: &Path) -> Option<BTreeMap<String, String>> {
    let text = std::fs::read_to_string(file).ok()?;
    let mut entries = BTreeMap::new();
    for part in text.split("<entry key=\"").skip(1) {
        let Some((key, rest)) = part.split_once('"') else { continue };
        // An empty value is written as `<entry key="…"/>`.
        let value = match rest.split_once('>') {
            Some((end, _)) if end.trim_end().ends_with('/') => "",
            Some((_, rest)) => rest.split("</entry>").next().unwrap_or_default(),
            None => continue,
        };
        entries.insert(plain(key), plain(value));
    }
    Some(entries)
}

/// Text without XML's escapes.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        let named = after.split_once(';').and_then(|(name, rest)| {
            let found = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = number.strip_prefix('x').map_or_else(|| number.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok())?;
                    char::from_u32(code)?
                }
            };
            Some((found, rest))
        });
        match named {
            Some((found, after)) => {
                out.push(found);
                rest = after;
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_java_kept_is_read() {
        let folder = super::super::tests::folder("former");
        std::fs::create_dir_all(folder.join("settings")).unwrap();
        let file = |name: &str, entries: &str| {
            let text = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE properties SYSTEM \"http://java.sun.com/dtd/properties.dtd\">\n<properties>\n{entries}</properties>\n"
            );
            std::fs::write(folder.join("settings").join(name), text).unwrap();
        };
        file(
            "source_7.xml",
            "<entry key=\"address\">http://books.example/?a=1&amp;b=2</entry>\n<entry key=\"wide\">true</entry>\n<entry key=\"empty\"/>\n\
             <entry key=\"langs.size\">2</entry>\n<entry key=\"langs.1\">&#39;fr&#x27;</entry>\n<entry key=\"langs.0\">en</entry>\n<entry key=\"none.size\">0</entry>\n\
             <entry key=\"odd.size\">3</entry>\n",
        );
        let found = settings(&folder, &[7, 8]).unwrap();
        let expected = json!({ "source_7": {
            "address": "http://books.example/?a=1&b=2", "wide": "true", "empty": "", "langs": ["en", "'fr'"], "none": [], "odd.size": "3",
        } });
        assert_eq!(found, expected);
        assert_eq!(settings(&folder, &[8]), None);

        file(
            "cookie_store.xml",
            "<entry key=\"example.org.size\">1</entry>\n<entry key=\"example.org.0\">id=1; expires=Fri, 01 Jan 2100 00:00:00 GMT; path=/</entry>\n",
        );
        let expected = ("https://example.org/".to_owned(), "id=1; expires=Fri, 01 Jan 2100 00:00:00 GMT; path=/".to_owned());
        assert_eq!(cookies(&folder), [expected]);
        assert!(cookies(&folder.join("nowhere")).is_empty());
    }
}
