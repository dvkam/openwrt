// SPDX-License-Identifier: GPL-2.0-only

use serde::Deserialize;

pub const BOARD: &str = "invizbox,invizbox-2";
pub const MAX_INDEX: u64 = 8192;
const MAX_IMAGE: u64 = 256 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u32, u32);

impl Version {
    pub fn parse(tag: &str) -> Option<Self> {
        fn part(text: &str) -> Option<u32> {
            if text.is_empty()
                || text.len() > 6
                || (text.len() > 1 && text.starts_with('0'))
                || !text.bytes().all(|byte| byte.is_ascii_digit())
            {
                return None;
            }
            text.parse().ok()
        }

        let (minor, patch) = tag.strip_prefix("v5.")?.split_once('.')?;
        Some(Self(part(minor)?, part(patch)?))
    }
}

#[derive(Deserialize)]
struct Index {
    schema: u32,
    board: String,
    abi: String,
    channel: String,
    expires: u64,
    version: String,
    image: String,
    sha256: String,
    bytes: u64,
}

pub struct Release {
    pub version: String,
    pub image: String,
    pub sha256: String,
    pub bytes: u64,
    pub available: bool,
}

pub fn parse(input: &[u8], installed: Version, now: u64) -> Result<Release, &'static str> {
    if input.len() as u64 > MAX_INDEX {
        return Err("Update index exceeds its size limit.");
    }
    let index: Index = serde_json::from_slice(input).map_err(|_| "Invalid update index.")?;
    if index.schema != 1
        || index.board != BOARD
        || index.abi != "invizbox-2-emmc-v1"
        || index.channel != "stable"
    {
        return Err("Update index targets a different device, layout, schema, or channel.");
    }
    if index.expires <= now || index.expires - now > 90 * 86_400 {
        return Err("Update index expired or the router clock is incorrect.");
    }
    let candidate =
        Version::parse(&index.version).ok_or("Expected a stable InvizBox v5 version.")?;
    let image_suffix = index
        .image
        .strip_prefix(&format!("InvizBox-2-{}-", index.version))
        .and_then(|name| name.strip_suffix("-sysupgrade.bin"))
        .filter(|name| {
            !name.is_empty()
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        });
    if image_suffix.is_none() {
        return Err("Unexpected update image name.");
    }
    if index.sha256.len() != 64
        || !index
            .sha256
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err("Invalid update SHA-256.");
    }
    if !(1..=MAX_IMAGE).contains(&index.bytes) {
        return Err("Invalid update image size.");
    }
    Ok(Release {
        version: index.version,
        image: index.image,
        sha256: index.sha256,
        bytes: index.bytes,
        available: candidate > installed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: u64 = 1_800_000_000;

    fn fixture() -> serde_json::Value {
        json!({
            "schema": 1, "board": BOARD, "abi": "invizbox-2-emmc-v1", "channel": "stable",
            "expires": NOW + 100, "version": "v5.0.1",
            "image": "InvizBox-2-v5.0.1-test-sysupgrade.bin",
            "sha256": "a".repeat(64), "bytes": 256
        })
    }

    fn validate(index: serde_json::Value) -> Result<Release, &'static str> {
        parse(index.to_string().as_bytes(), Version(0, 0), NOW)
    }

    #[test]
    fn schema_requires_json_integer_one() {
        assert!(validate(fixture()).is_ok());
        for schema in [json!(true), json!(1.0), json!("1"), json!(2), json!(null)] {
            let mut index = fixture();
            index["schema"] = schema;
            assert!(validate(index).is_err());
        }
        let duplicate = format!(r#"{{"schema":1,{}"#, &fixture().to_string()[1..]);
        assert!(parse(duplicate.as_bytes(), Version(0, 0), NOW).is_err());
    }

    #[test]
    fn accepts_only_eligible_signed_metadata() {
        for (field, invalid) in [
            ("board", json!("wrong")),
            ("abi", json!("wrong")),
            ("channel", json!("nightly")),
            ("expires", json!(NOW)),
            ("expires", json!(NOW + 90 * 86_400 + 1)),
            ("version", json!("v5.0.1-rc.1")),
            ("version", json!("v5.00.1")),
            ("image", json!("InvizBox-2-v5.0.1-../test-sysupgrade.bin")),
            ("sha256", json!("A".repeat(64))),
            ("bytes", json!(0)),
            ("bytes", json!(MAX_IMAGE + 1)),
        ] {
            let mut index = fixture();
            index[field] = invalid;
            assert!(validate(index).is_err(), "{field}");
        }
        assert!(validate(fixture()).unwrap().available);
        for installed in [Version(0, 1), Version(0, 2)] {
            assert!(
                !parse(fixture().to_string().as_bytes(), installed, NOW)
                    .unwrap()
                    .available
            );
        }
    }
}
