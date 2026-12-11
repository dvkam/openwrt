# InvizBox network setup

The LuCI setup page reports LAN, WAN, and DNS status. It also reports
whether OpenVPN is running and whether a WireGuard interface exists.
These indicators do not confirm that client traffic uses a VPN.

Clear Wi-Fi uses the existing LAN and requires a new WPA2 passphrase.
The setup keeps the board's wired administration network and firewall.
It disables the factory open OpenWrt access point before enabling the radio.

The VPN importer accepts one WireGuard peer or an OpenVPN client with
inline certificates and keys. It rejects hooks, local file references,
and unsupported options. It saves a private configuration file and leaves
the VPN disabled. Routing, activation, and kill-switch tests are a
separate step before using a profile for client traffic.

The RPC methods run on demand in a standalone Rust executable. Build with
Rust 1.100.1 and the armv7-unknown-linux-musleabihf target installed on
the build host. The router uses its existing UCI, ubus, and Wi-Fi commands.
