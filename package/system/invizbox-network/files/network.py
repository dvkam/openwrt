#!/usr/bin/python3
"""InvizBox network setup, diagnostics, and disabled VPN profile import."""

import base64
import configparser
from ipaddress import ip_interface, ip_network
import json
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile

PROFILES = Path("/etc/invizbox-vpn")
MAX_PROFILE = 32768
WIREGUARD_FIELDS = {
    "Interface": {"privatekey", "address", "dns", "mtu"},
    "Peer": {"publickey", "presharedkey", "allowedips", "endpoint", "persistentkeepalive"},
}
OPENVPN_FIELDS = set("""
    auth auth-user-pass auth-nocache ca cert cipher client comp-lzo connect-retry connect-timeout
    data-ciphers data-ciphers-fallback dev explicit-exit-notify float key key-direction
    link-mtu mssfix nobind persist-key persist-tun ping ping-restart ping-timer-rem proto
    pull remote remote-cert-tls remote-random resolv-retry route-nopull tls-auth tls-client
    tls-crypt tls-version-min tun-mtu verb verify-x509-name
""".split())
INLINE = {"ca", "cert", "key", "tls-auth", "tls-crypt"}
HOST = r"(?:[a-zA-Z0-9][a-zA-Z0-9.-]*|\[[a-fA-F0-9:]+\])"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def validate_port(port):
    require(port.isdecimal() and len(port) <= 5 and 1 <= int(port) <= 65535, "Invalid VPN port.")


def validate_wireguard(text):
    profile = configparser.ConfigParser(interpolation=None)
    profile.read_string(text)
    require(set(profile.sections()) == {"Interface", "Peer"} and not profile.defaults(),
            "Use one WireGuard interface and one peer.")
    for name in profile.sections():
        require(set(profile[name]) <= WIREGUARD_FIELDS[name], "Unsupported WireGuard option.")
    interface, peer = profile["Interface"], profile["Peer"]
    for key in (interface.get("privatekey"), peer.get("publickey"), peer.get("presharedkey", "")):
        if key == "":
            continue
        require(isinstance(key, str) and len(base64.b64decode(key, validate=True)) == 32,
                "Invalid WireGuard key.")
    require(interface.get("privatekey") and peer.get("publickey"), "WireGuard requires both keys.")
    for address in interface.get("address", "").split(","):
        ip_interface(address.strip())
    for subnet in peer.get("allowedips", "").split(","):
        ip_network(subnet.strip(), strict=False)
    endpoint = peer.get("endpoint", "")
    match = re.fullmatch(rf"{HOST}:([0-9]+)", endpoint)
    require(match, "WireGuard requires a peer endpoint with a port.")
    validate_port(match[1])


def validate_openvpn(text):
    seen = set()
    blocks = set()
    inline = None
    content = False
    for line in text.splitlines():
        line = line.strip()
        if inline:
            if line == f"</{inline}>":
                require(content, "OpenVPN inline block is empty.")
                blocks.add(inline)
                inline = None
            else:
                require(not line.startswith("<"), "Invalid OpenVPN inline block.")
                content |= bool(line)
            continue
        if not line or line.startswith(("#", ";")):
            continue
        block = re.fullmatch(r"<([a-z-]+)>", line)
        if block:
            inline = block[1]
            require(inline in INLINE and inline not in blocks, "Unsupported OpenVPN inline block.")
            content = False
            continue
        directive, *args = shlex.split(line)
        require(directive in OPENVPN_FIELDS, "Unsupported OpenVPN directive.")
        require(directive not in INLINE, "Use inline OpenVPN certificates and keys.")
        if directive == "auth-user-pass":
            require(not args, "An OpenVPN profile cannot reference a local credential file.")
        if directive == "remote":
            require(len(args) >= 2 and re.fullmatch(HOST, args[0]), "Invalid OpenVPN remote.")
            validate_port(args[1])
        if directive == "remote-cert-tls":
            require(args == ["server"], "Verify the OpenVPN server certificate.")
        seen.add(directive)
    require(inline is None and {"client", "remote", "remote-cert-tls"} <= seen and "ca" in blocks,
            "OpenVPN requires client mode, a remote, and an inline server trust certificate.")


def store_profile(kind, text):
    require(isinstance(text, str) and 1 <= len(text.encode()) <= MAX_PROFILE, "Invalid VPN profile size.")
    require(kind in ("wireguard", "openvpn"), "Unknown VPN profile type.")
    try:
        validators = {"wireguard": validate_wireguard, "openvpn": validate_openvpn}
        validators[kind](text)
    except (ValueError, configparser.Error) as error:
        # Parser diagnostics can quote the submitted private key or profile.
        if type(error) != ValueError or isinstance(error, configparser.Error):
            raise ValueError("VPN profile failed validation.") from None
        raise ValueError("VPN profile contains an invalid key, address, or option.") from None
    PROFILES.mkdir(mode=0o700, exist_ok=True)
    with tempfile.NamedTemporaryFile(mode="w", dir=PROFILES, delete=False) as file:
        file.write(text)
    Path(file.name).replace(PROFILES / f"{kind}.conf")
    return {"message": "VPN profile saved with activation disabled."}


def command(*args):
    return subprocess.run(args, text=True, capture_output=True, timeout=5)


def diagnostics():
    wan = command("ubus", "call", "network.interface.wan", "status")
    lan = command("ubus", "call", "network.interface.lan", "status")
    dns = command("nslookup", "github.com")
    vpn = command("ubus", "call", "service", "list", '{"name":"openvpn"}')
    wireguard = command("wg", "show", "interfaces") if Path("/usr/bin/wg").exists() else None
    return {"lan": lan.returncode == 0 and bool(json.loads(lan.stdout).get("up")),
            "wan": wan.returncode == 0 and bool(json.loads(wan.stdout).get("up")),
            "dns": dns.returncode == 0,
            "openvpn_running": vpn.returncode == 0 and any(
                data.get("running") for data in json.loads(vpn.stdout).get(
                    "openvpn", {}).get("instances", {}).values()),
            "wireguard_configured": bool(wireguard and wireguard.returncode == 0 and wireguard.stdout.strip())}


def clear_profile(radio, ssid, password):
    require(isinstance(radio, str) and re.fullmatch(r"[a-zA-Z0-9_]+", radio), "Select a wireless radio.")
    require(isinstance(ssid, str) and 1 <= len(ssid.encode()) <= 32 and ssid.isprintable(), "Invalid SSID.")
    require(isinstance(password, str) and re.fullmatch(r"[ -~]{12,63}", password),
            "Use a Wi-Fi password of 12 to 63 printable characters.")
    result = command("uci", "-q", "get", f"wireless.{radio}")
    require(result.returncode == 0 and result.stdout.strip() == "wifi-device", "Unknown wireless radio.")
    section = "wireless.invizbox_clear"
    options = {"device": radio, "mode": "ap", "network": "lan", "ssid": ssid,
               "encryption": "psk2", "key": password, "disabled": "0"}
    edits = [f"set {section}=wifi-iface", f"set wireless.{radio}.disabled=0"]
    edits.extend(f"set {section}.{key}={shlex.quote(value)}" for key, value in options.items())
    edits.append("commit wireless")
    with tempfile.TemporaryDirectory() as directory:
        subprocess.run(["uci", "-P", directory, "batch"], input="\n".join(edits) + "\n",
                       text=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
    subprocess.run(["wifi", "reload"], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return {"message": "Clear Wi-Fi is configured on the existing LAN."}


def main():
    methods = {"diagnostics": {}, "clear": {"radio": "String", "ssid": "String", "password": "String"},
               "stage_vpn": {"kind": "String", "profile": "String"}}
    if sys.argv[1:] == ["list"]:
        print(json.dumps(methods))
        return
    if len(sys.argv) != 3 or sys.argv[1] != "call":
        raise SystemExit(1)
    method = sys.argv[2]
    try:
        if method == "diagnostics":
            result = diagnostics()
        elif method in ("clear", "stage_vpn"):
            args = json.load(sys.stdin)
            if method == "clear":
                result = clear_profile(args.get("radio"), args.get("ssid"), args.get("password"))
            else:
                result = store_profile(args.get("kind"), args.get("profile"))
        else:
            raise SystemExit(1)
    except ValueError as error:
        result = {"error": str(error)}
    except (OSError, subprocess.SubprocessError):
        result = {"error": "The network operation failed."}
    print(json.dumps(result))


if __name__ == "__main__":
    main()
