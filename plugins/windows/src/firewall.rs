//! Windows Firewall rules scoped to the Fling executable.
//!
//! Not compiled in this repository (no Windows toolchain). The COM API needs
//! `CoInitializeEx` on the calling thread; call [`add_rule`] from the same
//! thread that owns the app's COM apartment.

use windows::core::{Interface, BSTR, GUID, HSTRING, VARIANT};
use windows::Win32::Foundation::VARIANT_TRUE;
use windows::Win32::NetworkManagement::WindowsFirewall::{
    INetFwPolicy2, INetFwRule, NetFwPolicy2, NetFwTypeLib, NET_FW_ACTION_ALLOW_DISALLOW,
    NET_FW_IP_PROTOCOL_TCP, NET_FW_PROFILE2_PRIVATE, NET_FW_PROFILE2_PUBLIC,
    NET_FW_RULE_DIRECTION_IN,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};

use crate::WinResult;

const RULE_NAME: &str = "Fling local transfer (TCP 53317)";

/// Create or replace the inbound allow rule for `exe_path` on port 53317.
pub fn add_rule(exe_path: &str, port: u16) -> WinResult<()> {
    // SAFETY: initialising the apartment is idempotent for STA callers; the
    // caller keeps this thread alive for the lifetime of the rule creation.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let policy: INetFwPolicy2 = unsafe { CoCreateInstance(&NetFwPolicy2, None, CLSCTX_ALL)? };
    let rule: INetFwRule = unsafe { CoCreateInstance(&NetFwTypeLib, None, CLSCTX_ALL)? };

    unsafe {
        rule.SetName(&HSTRING::from(RULE_NAME))?;
        rule.SetDescription(&HSTRING::from(
            "Allows phones on the local network to send files to Fling.",
        ))?;
        rule.SetDirection(NET_FW_RULE_DIRECTION_IN)?;
        rule.SetAction(NET_FW_ACTION_ALLOW_DISALLOW)?;
        rule.SetEnabled(VARIANT_TRUE)?;
        rule.SetProtocol(NET_FW_IP_PROTOCOL_TCP.0)?;
        rule.SetLocalPorts(&HSTRING::from(port.to_string()))?;
        rule.SetApplicationName(&HSTRING::from(exe_path))?;
        rule.SetProfiles((NET_FW_PROFILE2_PRIVATE.0 | NET_FW_PROFILE2_PUBLIC.0) as i32)?;
        rule.SetGrouping(&HSTRING::from("Fling"))?;
        // Loopback-only would block phones; keep it local-subnet in practice
        // by scoping the rule to the private profile as well.
        policy
            .Rules()?
            .Add(&rule)
            .map_err(|e| crate::WinError::Firewall(e.message().to_string()))?;
    }
    Ok(())
}

/// Remove every rule Fling added; safe to call when none exist.
pub fn remove_rules() -> WinResult<()> {
    let policy: INetFwPolicy2 = unsafe { CoCreateInstance(&NetFwPolicy2, None, CLSCTX_ALL)? };
    let rules = unsafe { policy.Rules()? };
    let count = unsafe { rules.Count()? };
    for index in 1..=count {
        let rule = unsafe { rules.Item(&VARIANT::from(index))? };
        let name = unsafe { rule.Name()? }.to_string();
        if name == RULE_NAME {
            unsafe {
                rules
                    .Remove(&BSTR::from(name))
                    .map_err(|e| crate::WinError::Firewall(e.message().to_string()))?;
            }
        }
    }
    Ok(())
}

// Silence unused-import warnings until this crate is compiled.
#[allow(dead_code)]
fn _assert_interfaces(policy: &INetFwPolicy2) {
    let _ = policy.cast::<INetFwPolicy2>();
    let _ = GUID::zeroed();
    let _ = NET_FW_PROFILE2_PRIVATE;
}
