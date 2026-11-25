# Privacy

**Fling collects no data. Nothing is sent anywhere except the devices you
share files with, on your own local network.**

- No accounts, no sign-up.
- No analytics, telemetry, crash reporting, or advertising.
- No external network requests during normal use. The only sockets opened are
  local: multicast UDP for discovery and TCP/TLS to peers you choose.
- Files travel device-to-device and are not copied to any server.
- The device certificate and settings are stored locally. The private key is
  never transmitted; only the certificate (and its fingerprint) is shared with
  peers as protocol identity.
- Logs contain device names, addresses, and transfer sizes — never file
  contents or secrets.

If this changes in a future version, this document will say so before the
change ships.
