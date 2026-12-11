// SPDX-License-Identifier: GPL-2.0-only

use crate::{
    Result, Wifi,
    config::{Section, capture, checked_edits, radios, run, uci},
    payload, require,
};
use ipnet::Ipv4Net;
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::Ipv4Addr;

const NETWORK: &str = "invizbox_iot";
const ZONE: &str = "ib_iot";
const LAN: &str = "lan";
const BRIDGE: &str = "br-ib-iot";

#[derive(Deserialize)]
struct Request {
    #[serde(flatten)]
    wifi: Wifi,
    subnet: String,
    controller: Ipv4Addr,
}

#[derive(Deserialize)]
struct Address {
    address: Ipv4Addr,
    mask: u8,
}

#[derive(Deserialize)]
struct Interface {
    interface: String,
    #[serde(default, rename = "ipv4-address")]
    addresses: Vec<Address>,
}

#[derive(Deserialize)]
struct Inventory {
    interface: Vec<Interface>,
}

fn overlaps(first: Ipv4Net, second: Ipv4Net) -> bool {
    first.contains(&second.network()) || second.contains(&first.network())
}

fn validate_network(
    subnet: &str,
    controller: Ipv4Addr,
    lan: Ipv4Net,
    others: &[Ipv4Net],
) -> Result<Ipv4Net> {
    let iot: Ipv4Net = subnet.parse().map_err(|_| "Use a private IPv4 subnet.")?;
    require(iot.network().is_private(), "Use a private IPv4 subnet.")?;
    require(
        (24..=28).contains(&iot.prefix_len())
            && u32::from(iot.addr()).checked_sub(u32::from(iot.network())) == Some(1),
        "Use the first host address of a /24 to /28 subnet.",
    )?;
    require(
        !overlaps(iot, lan) && !others.iter().any(|other| overlaps(iot, *other)),
        "IoT subnet overlaps a connected network.",
    )?;
    require(
        lan.contains(&controller)
            && ![lan.addr(), lan.network(), lan.broadcast()].contains(&controller),
        "Use the Home Assistant server's individual LAN address.",
    )?;
    Ok(iot)
}

fn lan_network(address: &str, mask: &str) -> Result<Ipv4Net> {
    if address.contains('/') {
        return address
            .parse()
            .map_err(|_| "An IPv4 LAN interface is required.".into());
    }
    let address = address
        .parse()
        .map_err(|_| "An IPv4 LAN interface is required.")?;
    let prefix = if let Ok(mask) = mask.parse::<Ipv4Addr>() {
        let bits = u32::from(mask);
        let prefix = bits.leading_ones();
        require(prefix + bits.trailing_zeros() == 32, "Invalid LAN netmask.")?;
        prefix as u8
    } else {
        mask.parse().map_err(|_| "Invalid LAN netmask.")?
    };
    Ok(Ipv4Net::new(address, prefix)?)
}

fn inventory() -> Result<(Ipv4Net, Vec<Ipv4Net>)> {
    let lan = lan_network(&uci("network.lan.ipaddr")?, &uci("network.lan.netmask")?)?;
    let output = capture("ubus", &["call", "network.interface", "dump"])?.checked()?;
    let interfaces: Inventory = serde_json::from_str(&output)?;
    let mut other = Vec::new();
    for interface in interfaces.interface {
        if interface.interface != NETWORK {
            for address in interface.addresses {
                other.push(Ipv4Net::new(address.address, address.mask)?);
            }
        }
    }
    let firewall = capture("uci", &["-q", "show", "firewall"])?.checked()?;
    for zone in firewall
        .lines()
        .filter_map(|line| line.strip_suffix(".name='lan'"))
    {
        if uci(&format!("{zone}.network"))?
            .split_whitespace()
            .any(|network| network == LAN)
        {
            return Ok((lan, other));
        }
    }
    Err("The default LAN firewall zone is required.".into())
}

fn apply(request: Request) -> Result<Value> {
    let Request {
        wifi,
        subnet,
        controller,
    } = request;
    wifi.validate()?;
    wifi.verify_radio()?;
    require(
        uci(&format!("wireless.{}.disabled", wifi.radio))? != "1",
        "Enable the selected wireless radio first.",
    )?;
    let (lan, other) = inventory()?;
    let iot = validate_network(&subnet, controller, lan, &other)?;
    let host = iot.addr().to_string();
    let mask = iot.netmask().to_string();
    let subnet = iot.trunc().to_string();
    let controller = controller.to_string();
    let limit = (u32::from(iot.broadcast()) - u32::from(iot.network()) - 2).to_string();
    let mut wifi_options = wifi.options(NETWORK);
    wifi_options.push(("isolate", "1"));
    let changes = [
        (
            "firewall",
            vec![
                Section {
                    name: NETWORK,
                    kind: "zone",
                    fields: vec![
                        ("name", ZONE),
                        ("network", NETWORK),
                        ("device", BRIDGE),
                        ("input", "REJECT"),
                        ("output", "ACCEPT"),
                        ("forward", "REJECT"),
                    ],
                },
                Section {
                    name: "invizbox_iot_dhcp",
                    kind: "rule",
                    fields: vec![
                        ("name", "InvizBox IoT DHCP"),
                        ("family", "ipv4"),
                        ("src", ZONE),
                        ("proto", "udp"),
                        ("src_port", "68"),
                        ("dest_port", "67"),
                        ("target", "ACCEPT"),
                    ],
                },
                Section {
                    name: "invizbox_iot_dns",
                    kind: "rule",
                    fields: vec![
                        ("name", "InvizBox IoT DNS"),
                        ("family", "ipv4"),
                        ("src", ZONE),
                        ("proto", "tcp udp"),
                        ("dest_port", "53"),
                        ("target", "ACCEPT"),
                    ],
                },
                Section {
                    name: "invizbox_iot_ha",
                    kind: "rule",
                    fields: vec![
                        ("name", "Home Assistant to InvizBox IoT"),
                        ("family", "ipv4"),
                        ("src", LAN),
                        ("src_ip", &controller),
                        ("dest", ZONE),
                        ("dest_ip", &subnet),
                        ("proto", "tcp udp"),
                        ("target", "ACCEPT"),
                    ],
                },
            ],
        ),
        (
            "dhcp",
            vec![Section {
                name: NETWORK,
                kind: "dhcp",
                fields: vec![
                    ("interface", NETWORK),
                    ("start", "2"),
                    ("limit", &limit),
                    ("leasetime", "12h"),
                    ("ra", "disabled"),
                    ("dhcpv6", "disabled"),
                    ("ndp", "disabled"),
                ],
            }],
        ),
        (
            "network",
            vec![
                Section {
                    name: "invizbox_iot_bridge",
                    kind: "device",
                    fields: vec![("name", BRIDGE), ("type", "bridge"), ("bridge_empty", "1")],
                },
                Section {
                    name: NETWORK,
                    kind: "interface",
                    fields: vec![
                        ("device", BRIDGE),
                        ("proto", "static"),
                        ("ipaddr", &host),
                        ("netmask", &mask),
                        ("delegate", "0"),
                        ("ip6assign", "0"),
                    ],
                },
            ],
        ),
        (
            "wireless",
            vec![Section {
                name: NETWORK,
                kind: "wifi-iface",
                fields: wifi_options,
            }],
        ),
    ];
    checked_edits(&changes, || {
        // Bind the restrictive rules to the bridge before reloading netifd.
        run("/etc/init.d/firewall", &["reload"])?;
        run("ubus", &["call", "network", "reload"])?;
        run("/etc/init.d/dnsmasq", &["reload"])?;
        run("wifi", &["reload"])
    })?;
    Ok(json!({"message": "Isolated Wi-Fi is configured. Use device IPs in Home Assistant."}))
}

pub fn rpc(args: &[String]) -> Option<Result<Value>> {
    match args {
        [verb] if verb == "list" => Some(Ok(json!({
            "radios": {},
            "apply": {"radio": "String", "ssid": "String", "password": "String", "subnet": "String", "controller": "String"},
        }))),
        [verb, method] if verb == "call" => match method.as_str() {
            "radios" => Some(radios()),
            "apply" => Some(payload().and_then(apply)),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restricts_the_iot_network_and_controller() {
        let lan = lan_network("10.154.0.1", "255.255.255.0").unwrap();
        let other = "192.168.1.0/24".parse().unwrap();
        let controller = "10.154.0.10".parse().unwrap();
        assert!(validate_network("172.16.0.1/26", controller, lan, &[other]).is_ok());
        for invalid in [
            "10.154.0.1/24",
            "192.168.1.1/28",
            "8.8.8.1/24",
            "172.16.0.3/26",
            "172.16.0.1/20",
        ] {
            assert!(validate_network(invalid, controller, lan, &[other]).is_err());
        }
        for invalid in ["10.154.0.1", "10.154.0.255", "10.154.0.0", "10.154.1.10"] {
            assert!(validate_network("172.16.0.1/26", invalid.parse().unwrap(), lan, &[]).is_err());
        }
    }
}
