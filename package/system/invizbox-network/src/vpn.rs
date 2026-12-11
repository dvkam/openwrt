// SPDX-License-Identifier: GPL-2.0-only

use crate::{Result, require};
use base64::{Engine, engine::general_purpose::STANDARD};
use ipnet::IpNet;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, DirBuilder};
use std::io::Write;
use std::net::{IpAddr, Ipv6Addr};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::Path;
use x509_cert::Certificate;
use x509_cert::der::Decode;

const MAX_PROFILE: usize = 32768;
const WG_INTERFACE: &[&str] = &["privatekey", "address", "dns", "mtu"];
const WG_PEER: &[&str] = &[
    "publickey",
    "presharedkey",
    "allowedips",
    "endpoint",
    "persistentkeepalive",
];
const INLINE: &[&str] = &["ca", "cert", "key", "tls-auth", "tls-crypt"];
const OPENVPN_OPTIONS: &str = "auth auth-user-pass auth-nocache ca cert cipher client comp-lzo connect-retry connect-timeout \
    data-ciphers data-ciphers-fallback dev explicit-exit-notify float key key-direction \
    link-mtu mssfix nobind persist-key persist-tun ping ping-restart ping-timer-rem proto \
    pull remote remote-cert-tls remote-random resolv-retry route-nopull tls-auth tls-client \
    tls-crypt tls-version-min tun-mtu verb verify-x509-name";

#[derive(Deserialize)]
pub struct Profile {
    kind: String,
    profile: String,
}

pub fn store(profile: Profile) -> Result<Value> {
    let Profile { kind, profile } = profile;
    require(
        (1..=MAX_PROFILE).contains(&profile.len()),
        "Invalid VPN profile size.",
    )?;
    let validated = match kind.as_str() {
        "wireguard" => wireguard(&profile),
        "openvpn" => openvpn(&profile),
        _ => return Err("Unknown VPN profile type.".into()),
    };
    if validated.is_err() {
        // Profile parsers may report input values that contain private keys.
        return Err("VPN profile contains an invalid key, certificate, address, or option.".into());
    }
    let folder = Path::new("/etc/invizbox-vpn");
    match DirBuilder::new().mode(0o700).create(folder) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    let metadata = fs::symlink_metadata(folder)?;
    require(
        metadata.is_dir() && metadata.uid() == 0 && metadata.mode() & 0o777 == 0o700,
        "VPN profiles require a private directory owned by root.",
    )?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(profile.as_bytes())?;
    file.persist(folder.join(format!("{kind}.conf")))?;
    Ok(json!({"message": "VPN profile saved with activation disabled."}))
}

fn port(text: &str) -> bool {
    text.len() <= 5
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && text.parse::<u16>().is_ok_and(|value| value != 0)
}

fn host(text: &str) -> bool {
    if let Some(ip) = text
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    {
        return ip.parse::<Ipv6Addr>().is_ok();
    }
    let mut bytes = text.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
}

fn quantity(text: &str, minimum: u16, maximum: u16) -> bool {
    text.len() <= 5
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && text
            .parse::<u16>()
            .is_ok_and(|value| (minimum..=maximum).contains(&value))
}

fn network_address(text: &str) -> bool {
    if let Some((address, prefix)) = text.trim().split_once('/') {
        let Ok(address) = address.parse::<IpAddr>() else {
            return false;
        };
        if address.is_ipv4()
            && let Ok(netmask) = prefix.parse::<std::net::Ipv4Addr>()
        {
            let raw = u32::from(netmask);
            return raw.leading_ones() + raw.trailing_zeros() == 32
                || raw.leading_zeros() + raw.trailing_ones() == 32;
        }
        prefix.bytes().all(|byte| byte.is_ascii_digit())
            && prefix
                .parse()
                .is_ok_and(|prefix| IpNet::new(address, prefix).is_ok())
    } else {
        text.trim().parse::<IpAddr>().is_ok()
    }
}

fn wireguard(text: &str) -> Result<()> {
    let mut sections: BTreeMap<&str, BTreeMap<String, &str>> = BTreeMap::new();
    let mut current = None;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            require(
                matches!(name, "Interface" | "Peer"),
                "Unknown WireGuard section.",
            )?;
            require(
                sections.insert(name, BTreeMap::new()).is_none(),
                "Repeated WireGuard section.",
            )?;
            current = Some(name);
            continue;
        }
        let name = current.ok_or("WireGuard option has no section.")?;
        let (key, value) = line
            .split_once(['=', ':'])
            .ok_or("Malformed WireGuard option.")?;
        let key = key.trim().to_ascii_lowercase();
        let fields = if name == "Interface" {
            WG_INTERFACE
        } else {
            WG_PEER
        };
        require(
            fields.contains(&key.as_str()),
            "Unsupported WireGuard option.",
        )?;
        require(
            sections
                .get_mut(name)
                .ok_or("Unknown WireGuard section.")?
                .insert(key, value.trim())
                .is_none(),
            "Repeated WireGuard option.",
        )?;
    }
    let interface = sections
        .get("Interface")
        .ok_or("Missing WireGuard interface.")?;
    let peer = sections.get("Peer").ok_or("Missing WireGuard peer.")?;
    let privkey = interface
        .get("privatekey")
        .ok_or("Missing WireGuard private key.")?;
    let pubkey = peer
        .get("publickey")
        .ok_or("Missing WireGuard public key.")?;
    let preshared = peer.get("presharedkey").copied().unwrap_or("");
    for key in [
        Some(*privkey),
        Some(*pubkey),
        (!preshared.is_empty()).then_some(preshared),
    ]
    .into_iter()
    .flatten()
    {
        require(
            STANDARD.decode(key).is_ok_and(|bytes| bytes.len() == 32),
            "Invalid WireGuard key.",
        )?;
    }
    for list in [interface.get("address"), peer.get("allowedips")] {
        require(
            list.is_some_and(|value| value.split(',').all(network_address)),
            "Invalid WireGuard address.",
        )?;
    }
    let endpoint = peer.get("endpoint").and_then(|text| text.rsplit_once(':'));
    require(
        endpoint.is_some_and(|(address, number)| host(address) && port(number)),
        "Invalid WireGuard endpoint.",
    )?;
    if let Some(dns) = interface.get("dns") {
        require(
            dns.split(',')
                .all(|address| address.trim().parse::<IpAddr>().is_ok()),
            "Invalid WireGuard DNS.",
        )?;
    }
    require(
        interface
            .get("mtu")
            .is_none_or(|value| quantity(value, 576, 8940))
            && peer
                .get("persistentkeepalive")
                .is_none_or(|value| quantity(value, 0, 65535)),
        "Invalid WireGuard MTU or keepalive.",
    )
}

fn certificates(text: &str) -> Result<()> {
    const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
    const END: &str = "-----END CERTIFICATE-----";
    let mut rest = text.trim();
    let mut count = 0;
    while !rest.is_empty() {
        let (encoded, tail) = rest
            .strip_prefix(BEGIN)
            .and_then(|body| body.split_once(END))
            .ok_or("Malformed OpenVPN CA certificate.")?;
        let body: Vec<_> = encoded
            .bytes()
            .filter(|byte| !byte.is_ascii_whitespace())
            .collect();
        Certificate::from_der(&STANDARD.decode(body)?)?;
        rest = tail.trim_start();
        count += 1;
    }
    require(count > 0, "OpenVPN requires a CA certificate.")
}

fn openvpn(text: &str) -> Result<()> {
    let mut seen = BTreeSet::new();
    let mut blocks = BTreeSet::new();
    let mut inline: Option<&str> = None;
    let mut content = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(block) = inline {
            if line
                .strip_prefix("</")
                .and_then(|close| close.strip_suffix('>'))
                == Some(block)
            {
                require(!content.is_empty(), "Empty OpenVPN inline block.")?;
                if block == "ca" {
                    certificates(&content)?;
                }
                blocks.insert(block);
                inline = None;
            } else {
                require(!line.starts_with('<'), "Invalid OpenVPN inline block.")?;
                if !line.is_empty() {
                    content.push_str(line);
                    content.push('\n');
                }
            }
            continue;
        }
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        if let Some(block) = line
            .strip_prefix('<')
            .and_then(|open| open.strip_suffix('>'))
        {
            require(
                INLINE.contains(&block) && !blocks.contains(block),
                "Unsupported OpenVPN inline block.",
            )?;
            inline = Some(block);
            content.clear();
            continue;
        }
        let parts = shlex::split(line).ok_or("Invalid OpenVPN quoting.")?;
        let (directive, args) = parts.split_first().ok_or("Missing OpenVPN directive.")?;
        let directive = directive.as_str();
        require(
            OPENVPN_OPTIONS
                .split_ascii_whitespace()
                .any(|option| option == directive),
            "Unsupported OpenVPN directive.",
        )?;
        require(
            !INLINE.contains(&directive),
            "Use inline OpenVPN certificates and keys.",
        )?;
        match directive {
            "auth-user-pass" => {
                require(args.is_empty(), "External credential files are forbidden.")?
            }
            "remote" => require(
                args.len() >= 2 && host(&args[0]) && port(&args[1]),
                "Invalid OpenVPN remote.",
            )?,
            "dev" => require(args == ["tun"], "Use an OpenVPN tun device.")?,
            "proto" => require(
                args.len() == 1
                    && matches!(
                        args[0].as_str(),
                        "udp" | "udp4" | "udp6" | "tcp-client" | "tcp4-client" | "tcp6-client"
                    ),
                "Use an OpenVPN client transport.",
            )?,
            "remote-cert-tls" => {
                require(args == ["server"], "Verify the OpenVPN server certificate.")?
            }
            _ => {}
        }
        seen.insert(directive.to_owned());
    }
    require(
        inline.is_none()
            && ["client", "dev", "remote", "remote-cert-tls"]
                .iter()
                .all(|key| seen.contains(*key))
            && blocks.contains("ca"),
        "OpenVPN requires client mode, a remote, and an inline server trust certificate.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_wireguard_options_and_addresses() {
        let key = STANDARD.encode([1; 32]);
        let valid = format!(
            "[Interface]\nPrivateKey={key}\nAddress=10.10.0.2/32\n[Peer]\nPublicKey={key}\nAllowedIPs=0.0.0.0/0, ::/0\nEndpoint=[2001:db8::1]:51820\n"
        );
        assert!(wireguard(&valid).is_ok());
        for invalid in [
            valid.replace("51820", "65536"),
            valid.replace("10.10.0.2/32", "10.10.0.2/33"),
            valid.replace("[2001:db8::1]", "[bad]"),
            format!("{valid}PostUp=unapproved-command\n"),
            format!("{valid}[Peer]\n"),
        ] {
            assert!(wireguard(&invalid).is_err());
        }
    }

    #[test]
    fn rejects_external_openvpn_inputs_and_bad_pem() {
        for line in [
            "script-security 2",
            "auth-user-pass /tmp/credentials",
            "ca /etc/ssl/ca",
            "dev tap",
            "remote example.org 0",
        ] {
            assert!(openvpn(&format!("{line}\n")).is_err());
        }
        assert!(
            certificates("-----BEGIN CERTIFICATE-----\nYWJj\n-----END CERTIFICATE-----").is_err()
        );
    }
}
