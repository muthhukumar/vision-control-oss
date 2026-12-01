//! Advertises this desktop on the local network so the phone app can find it without an IP.

use crate::protocol::{PORT, SERVICE_TYPE, VERSION};
use mdns_sd::{ServiceDaemon, ServiceInfo};

/// Keep the returned daemon alive for as long as the app should be discoverable.
pub fn advertise(desktop_id: &str, name: &str) -> Option<ServiceDaemon> {
    let daemon = ServiceDaemon::new().map_err(|e| eprintln!("mudra: mDNS unavailable: {e}")).ok()?;
    // Our own host label: reusing the computer's hostname makes macOS see a name conflict and
    // rename the machine ("Muthus-MacBook-Air-2.local").
    let host = format!("mudra-{desktop_id}.local.");
    let version = VERSION.to_string();
    let props = [("id", desktop_id), ("name", name), ("v", version.as_str())];
    let info = ServiceInfo::new(SERVICE_TYPE, name, &host, "", PORT, &props[..])
        .map_err(|e| eprintln!("mudra: mDNS service info: {e}"))
        .ok()?
        .enable_addr_auto();
    daemon.register(info).map_err(|e| eprintln!("mudra: mDNS register: {e}")).ok()?;
    Some(daemon)
}
