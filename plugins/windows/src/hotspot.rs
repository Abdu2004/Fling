//! Mobile Hotspot control via `NetworkOperatorTetheringManager`.
//!
//! Not compiled in this repository (no Windows toolchain). API shape is taken
//! from the `windows` 0.58 WinRT bindings; expect small fixes on first build.

use windows::core::HSTRING;
use windows::Networking::NetworkOperators::{
    NetworkOperatorTetheringAccessPointConfiguration, NetworkOperatorTetheringManager,
};
use windows::Networking::Connectivity::NetworkInformation;

use crate::{WinError, WinResult};

/// Credentials shown in the QR payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotspotCredentials {
    pub ssid: String,
    pub password: String,
}

/// A live hotspot. The OS owns the access point; dropping this stops it.
pub struct MobileHotspot {
    manager: NetworkOperatorTetheringManager,
    credentials: HotspotCredentials,
}

impl MobileHotspot {
    /// Start the hotspot with Fling's generated SSID/password.
    ///
    /// Returns [`WinError::TetheringUnsupported`] when the OS reports no
    /// tethering capability (Wi-Fi off, no adapter, policy-restricted), which
    /// the UI turns into the shared-Wi-Fi fallback.
    pub fn start(ssid: &str, password: &str) -> WinResult<Self> {
        if ssid.is_empty() || password.len() < 8 {
            return Err(WinError::HotspotStart(
                "SSID must be non-empty and password at least 8 characters".into(),
            ));
        }
        let profile = NetworkInformation::GetInternetConnectionProfile()?;
        let manager = NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile)?;
        if manager.IsTetheringSupported()? == false {
            return Err(WinError::TetheringUnsupported);
        }
        let config = NetworkOperatorTetheringAccessPointConfiguration::new()?;
        config.SetSsid(&HSTRING::from(ssid))?;
        config.SetPassphrase(&HSTRING::from(password))?;
        manager
            .ConfigureAccessPointAsync(&config)?
            .get()
            .map_err(|e| WinError::HotspotStart(e.message().to_string()))?;
        manager
            .StartTetheringAsync()?
            .get()
            .map_err(|e| WinError::HotspotStart(e.message().to_string()))?;
        Ok(Self {
            manager,
            credentials: HotspotCredentials {
                ssid: ssid.to_string(),
                password: password.to_string(),
            },
        })
    }

    pub fn credentials(&self) -> &HotspotCredentials {
        &self.credentials
    }

    /// How many devices the OS reports as connected (includes non-Fling ones).
    pub fn client_count(&self) -> WinResult<u32> {
        Ok(self.manager.ClientCount()?)
    }

    /// Stop the access point and release the radio.
    pub fn stop(&self) -> WinResult<()> {
        self.manager
            .StopTetheringAsync()?
            .get()
            .map_err(|e| WinError::HotspotStart(e.message().to_string()))?;
        Ok(())
    }
}

impl Drop for MobileHotspot {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
