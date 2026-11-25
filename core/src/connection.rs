//! Connection flow (Stage 3).
//!
//! Fling prefers a direct hotspot when the platform can create one (Android
//! `LocalOnlyHotspot`, Windows Wi-Fi Direct / Mobile Hotspot). When the hotspot
//! cannot be created, or no peer joins before the join window closes, the flow
//! falls back to "same Wi-Fi": the QR code still works, just without the
//! Fling-owned access point.
//!
//! The state machine takes an explicit `now: Instant` so timeouts are
//! deterministic in tests. The same `ConnectionDescriptor` is carried through
//! every state; on fallback only its Wi-Fi fields are cleared.

use std::fmt;
use std::time::{Duration, Instant};

use crate::error::FlingError;
use crate::qr::ConnectionDescriptor;

/// How long a host waits for the first peer before falling back by default.
pub const DEFAULT_JOIN_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionError {
    /// A transition was requested from a state that does not allow it.
    InvalidTransition {
        from: ConnectionStage,
        action: &'static str,
    },
    /// The platform refused to create the hotspot.
    HotspotUnavailable(String),
    /// Descriptor validation failed while building the QR payload.
    Descriptor(String),
    /// The flow was used after it reached a terminal state.
    Finished(ConnectionStage),
}

impl fmt::Display for ConnectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTransition { from, action } => {
                write!(f, "cannot {action} while {from}")
            }
            Self::HotspotUnavailable(msg) => write!(f, "hotspot unavailable: {msg}"),
            Self::Descriptor(msg) => write!(f, "invalid connection descriptor: {msg}"),
            Self::Finished(stage) => write!(f, "connection flow already {stage}"),
        }
    }
}

impl std::error::Error for ConnectionError {}

impl From<FlingError> for ConnectionError {
    fn from(err: FlingError) -> Self {
        ConnectionError::Descriptor(err.to_string())
    }
}

pub type ConnectionResult<T> = std::result::Result<T, ConnectionError>;

/// Coarse stage of the flow, suitable for UI labels and logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionStage {
    Idle,
    StartingHotspot,
    WaitingForPeers,
    PeerJoined,
    SameWifiFallback,
    Failed,
}

impl ConnectionStage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Ready",
            Self::StartingHotspot => "Starting hotspot…",
            Self::WaitingForPeers => "Waiting for a device to join…",
            Self::PeerJoined => "Device connected",
            Self::SameWifiFallback => "Waiting on shared Wi-Fi",
            Self::Failed => "Connection failed",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Failed)
    }
}

impl fmt::Display for ConnectionStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Why the flow stopped using its own hotspot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FallbackReason {
    /// Platform has no hotspot API or the user denied it.
    NotSupported,
    /// The hotspot API returned an error.
    HotspotFailed(String),
    /// Nobody joined within the join window.
    TimedOut,
}

impl fmt::Display for FallbackReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSupported => f.write_str("hotspot not supported"),
            Self::HotspotFailed(msg) => write!(f, "hotspot failed: {msg}"),
            Self::TimedOut => f.write_str("no device joined in time"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    Idle,
    StartingHotspot,
    WaitingForPeers,
    PeerJoined { peers: usize },
    SameWifiFallback { reason: FallbackReason },
    Failed(ConnectionError),
}

impl ConnectionState {
    pub fn stage(&self) -> ConnectionStage {
        match self {
            Self::Idle => ConnectionStage::Idle,
            Self::StartingHotspot => ConnectionStage::StartingHotspot,
            Self::WaitingForPeers => ConnectionStage::WaitingForPeers,
            Self::PeerJoined { .. } => ConnectionStage::PeerJoined,
            Self::SameWifiFallback { .. } => ConnectionStage::SameWifiFallback,
            Self::Failed(_) => ConnectionStage::Failed,
        }
    }
}

/// Drives hotspot creation → waiting → joined, with a same-Wi-Fi fallback.
#[derive(Debug)]
pub struct ConnectionFlow {
    state: ConnectionState,
    descriptor: Option<ConnectionDescriptor>,
    join_timeout: Duration,
    waiting_since: Option<Instant>,
    peers: usize,
    /// Set once the flow stops using its own hotspot.
    fallback: Option<FallbackReason>,
}

impl ConnectionFlow {
    pub fn new(join_timeout: Duration) -> Self {
        Self {
            state: ConnectionState::Idle,
            descriptor: None,
            join_timeout,
            waiting_since: None,
            peers: 0,
            fallback: None,
        }
    }

    pub fn with_default_timeout() -> Self {
        Self::new(DEFAULT_JOIN_TIMEOUT)
    }

    pub fn state(&self) -> &ConnectionState {
        &self.state
    }

    pub fn stage(&self) -> ConnectionStage {
        self.state.stage()
    }

    pub fn descriptor(&self) -> Option<&ConnectionDescriptor> {
        self.descriptor.as_ref()
    }

    /// QR payload for the current descriptor, if one has been set.
    pub fn qr_payload(&self) -> ConnectionResult<Option<String>> {
        match &self.descriptor {
            Some(descriptor) => Ok(Some(descriptor.to_payload()?)),
            None => Ok(None),
        }
    }

    /// Begin hotspot creation with `descriptor` (which carries the credentials).
    ///
    /// When `hotspot_supported` is false the flow goes straight to the
    /// same-Wi-Fi fallback and `descriptor` has its hotspot fields cleared.
    pub fn start(
        &mut self,
        descriptor: ConnectionDescriptor,
        hotspot_supported: bool,
    ) -> ConnectionResult<()> {
        self.ensure_not_finished()?;
        if self.state != ConnectionState::Idle {
            return Err(self.invalid("start"));
        }
        descriptor.validate()?;
        self.descriptor = Some(descriptor);
        if hotspot_supported {
            self.state = ConnectionState::StartingHotspot;
        } else {
            self.enter_same_wifi(FallbackReason::NotSupported);
        }
        Ok(())
    }

    /// The OS confirmed the hotspot is up and the QR code can be shown.
    pub fn hotspot_ready(&mut self, now: Instant) -> ConnectionResult<()> {
        if self.state != ConnectionState::StartingHotspot {
            return Err(self.invalid("mark the hotspot ready"));
        }
        self.state = ConnectionState::WaitingForPeers;
        self.waiting_since = Some(now);
        Ok(())
    }

    /// Hotspot creation failed; degrade to the shared network.
    pub fn hotspot_failed(&mut self, reason: impl Into<String>) -> ConnectionResult<()> {
        if self.state != ConnectionState::StartingHotspot {
            return Err(self.invalid("fail the hotspot"));
        }
        self.enter_same_wifi(FallbackReason::HotspotFailed(reason.into()));
        Ok(())
    }

    /// Reject the join window because the user closed it.
    pub fn give_up(&mut self) -> ConnectionResult<()> {
        if !matches!(
            self.state,
            ConnectionState::StartingHotspot | ConnectionState::WaitingForPeers
        ) {
            return Err(self.invalid("give up"));
        }
        self.enter_same_wifi(FallbackReason::TimedOut);
        Ok(())
    }

    /// A device completed the handshake. Multiple peers are counted.
    pub fn peer_joined(&mut self) -> ConnectionResult<usize> {
        if !matches!(
            self.state,
            ConnectionState::WaitingForPeers
                | ConnectionState::PeerJoined { .. }
                | ConnectionState::SameWifiFallback { .. }
        ) {
            return Err(self.invalid("record a peer"));
        }
        self.peers += 1;
        self.state = ConnectionState::PeerJoined { peers: self.peers };
        Ok(self.peers)
    }

    /// A peer disconnected. Returns the number still connected.
    ///
    /// When the last peer leaves, the join window restarts from `now` so a
    /// device that reconnects still has the full timeout.
    pub fn peer_left(&mut self, now: Instant) -> ConnectionResult<usize> {
        if !matches!(self.state, ConnectionState::PeerJoined { .. }) {
            return Err(self.invalid("remove a peer"));
        }
        self.peers = self.peers.saturating_sub(1);
        if self.peers == 0 {
            self.state = match &self.fallback {
                Some(reason) => ConnectionState::SameWifiFallback {
                    reason: reason.clone(),
                },
                None => ConnectionState::WaitingForPeers,
            };
            self.waiting_since = self.fallback.is_none().then_some(now);
        } else {
            self.state = ConnectionState::PeerJoined { peers: self.peers };
        }
        Ok(self.peers)
    }

    /// Advance the join timer. Returns the new stage when it changed.
    pub fn tick(&mut self, now: Instant) -> Option<ConnectionStage> {
        if self.state != ConnectionState::WaitingForPeers {
            return None;
        }
        let since = self.waiting_since?;
        if now.saturating_duration_since(since) >= self.join_timeout {
            self.enter_same_wifi(FallbackReason::TimedOut);
            Some(ConnectionStage::SameWifiFallback)
        } else {
            None
        }
    }

    /// Time left in the join window; zero when not waiting.
    pub fn time_left(&self, now: Instant) -> Duration {
        match self.waiting_since {
            Some(since) => self
                .join_timeout
                .saturating_sub(now.saturating_duration_since(since)),
            None => Duration::ZERO,
        }
    }

    /// Return to idle so the flow can be reused for another QR code.
    pub fn reset(&mut self) {
        *self = Self::new(self.join_timeout);
    }

    fn enter_same_wifi(&mut self, reason: FallbackReason) {
        if let Some(descriptor) = &mut self.descriptor {
            descriptor.ssid.clear();
            descriptor.password.clear();
        }
        self.state = ConnectionState::SameWifiFallback {
            reason: reason.clone(),
        };
        self.fallback = Some(reason);
        self.waiting_since = None;
    }

    fn invalid(&self, action: &'static str) -> ConnectionError {
        ConnectionError::InvalidTransition {
            from: self.stage(),
            action,
        }
    }

    fn ensure_not_finished(&self) -> ConnectionResult<()> {
        if self.stage().is_terminal() {
            return Err(ConnectionError::Finished(self.stage()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qr::now_unix;

    fn descriptor() -> ConnectionDescriptor {
        ConnectionDescriptor::new(
            "Fling-4242",
            "hunter2hunter2",
            "192.168.43.1",
            53317,
            "b".repeat(64),
            600,
        )
        .unwrap()
    }

    #[test]
    fn happy_path_hotspot_to_peer() {
        let mut flow = ConnectionFlow::new(Duration::from_secs(60));
        let t0 = Instant::now();
        flow.start(descriptor(), true).unwrap();
        assert_eq!(flow.stage(), ConnectionStage::StartingHotspot);
        flow.hotspot_ready(t0).unwrap();
        assert_eq!(flow.stage(), ConnectionStage::WaitingForPeers);
        assert_eq!(flow.time_left(t0), Duration::from_secs(60));
        assert!(flow.qr_payload().unwrap().unwrap().starts_with("fling://"));
        assert_eq!(flow.peer_joined().unwrap(), 1);
        assert_eq!(flow.peer_joined().unwrap(), 2);
        assert_eq!(flow.state(), &ConnectionState::PeerJoined { peers: 2 });
        assert_eq!(flow.peer_left(t0).unwrap(), 1);
        assert_eq!(flow.peer_left(t0).unwrap(), 0);
        assert_eq!(flow.stage(), ConnectionStage::WaitingForPeers);
        // The join window restarts when the last peer leaves.
        assert_eq!(
            flow.time_left(t0 + Duration::from_secs(45)),
            Duration::from_secs(15)
        );
        assert_eq!(flow.tick(t0 + Duration::from_secs(59)), None);
        assert_eq!(
            flow.tick(t0 + Duration::from_secs(61)),
            Some(ConnectionStage::SameWifiFallback)
        );
    }

    #[test]
    fn unsupported_hotspot_falls_back_and_clears_credentials() {
        let mut flow = ConnectionFlow::new(Duration::from_secs(10));
        flow.start(descriptor(), false).unwrap();
        assert_eq!(
            flow.state(),
            &ConnectionState::SameWifiFallback {
                reason: FallbackReason::NotSupported
            }
        );
        let d = flow.descriptor().unwrap();
        assert!(d.ssid.is_empty() && d.password.is_empty());
        assert_eq!(d.host, "192.168.43.1");
        // Same-network peers still count.
        assert_eq!(flow.peer_joined().unwrap(), 1);
        assert_eq!(flow.peer_left(Instant::now()).unwrap(), 0);
        assert_eq!(
            flow.state(),
            &ConnectionState::SameWifiFallback {
                reason: FallbackReason::NotSupported
            }
        );
    }

    #[test]
    fn hotspot_failure_degrades() {
        let mut flow = ConnectionFlow::with_default_timeout();
        flow.start(descriptor(), true).unwrap();
        flow.hotspot_failed("tethering is off").unwrap();
        match flow.state() {
            ConnectionState::SameWifiFallback { reason } => {
                assert_eq!(
                    reason,
                    &FallbackReason::HotspotFailed("tethering is off".into())
                )
            }
            other => panic!("unexpected state: {other:?}"),
        }
    }

    #[test]
    fn join_timeout_is_measured_from_ready_not_start() {
        let mut flow = ConnectionFlow::new(Duration::from_secs(30));
        let t0 = Instant::now();
        flow.start(descriptor(), true).unwrap();
        // Time spent creating the hotspot does not eat the join window.
        let t1 = t0 + Duration::from_secs(25);
        flow.hotspot_ready(t1).unwrap();
        assert_eq!(flow.tick(t1 + Duration::from_secs(29)), None);
        assert_eq!(
            flow.tick(t1 + Duration::from_secs(31)),
            Some(ConnectionStage::SameWifiFallback)
        );
        assert_eq!(flow.time_left(t1 + Duration::from_secs(31)), Duration::ZERO);
    }

    #[test]
    fn ticks_outside_waiting_are_ignored() {
        let mut flow = ConnectionFlow::new(Duration::from_secs(1));
        let t0 = Instant::now();
        assert_eq!(flow.tick(t0), None);
        flow.start(descriptor(), true).unwrap();
        assert_eq!(flow.tick(t0 + Duration::from_secs(5)), None);
    }

    #[test]
    fn invalid_transitions_are_typed_errors() {
        let mut flow = ConnectionFlow::new(Duration::from_secs(10));
        assert!(matches!(
            flow.peer_joined(),
            Err(ConnectionError::InvalidTransition { .. })
        ));
        assert!(matches!(
            flow.hotspot_ready(Instant::now()),
            Err(ConnectionError::InvalidTransition { .. })
        ));
        flow.start(descriptor(), true).unwrap();
        assert!(matches!(
            flow.start(descriptor(), true),
            Err(ConnectionError::InvalidTransition { .. })
        ));
        assert!(matches!(
            flow.peer_left(Instant::now()),
            Err(ConnectionError::InvalidTransition { .. })
        ));
    }

    #[test]
    fn give_up_returns_to_shared_network() {
        let mut flow = ConnectionFlow::new(Duration::from_secs(60));
        flow.start(descriptor(), true).unwrap();
        flow.hotspot_ready(Instant::now()).unwrap();
        flow.give_up().unwrap();
        assert_eq!(flow.stage(), ConnectionStage::SameWifiFallback);
        assert!(flow.descriptor().unwrap().ssid.is_empty());
    }

    #[test]
    fn reset_rearms_the_flow() {
        let mut flow = ConnectionFlow::new(Duration::from_secs(60));
        flow.start(descriptor(), true).unwrap();
        flow.hotspot_ready(Instant::now()).unwrap();
        flow.peer_joined().unwrap();
        flow.reset();
        assert_eq!(flow.stage(), ConnectionStage::Idle);
        assert!(flow.descriptor().is_none());
        assert!(flow.qr_payload().unwrap().is_none());
        flow.start(descriptor(), true).unwrap();
        assert_eq!(flow.stage(), ConnectionStage::StartingHotspot);
    }

    #[test]
    fn payload_carries_a_fresh_token_and_future_expiry() {
        let mut flow = ConnectionFlow::new(Duration::from_secs(60));
        flow.start(descriptor(), true).unwrap();
        let payload = flow.qr_payload().unwrap().unwrap();
        let parsed = ConnectionDescriptor::parse(&payload, now_unix()).unwrap();
        assert_eq!(parsed.token.len(), 32);
        assert!(parsed.expires_unix > now_unix());
    }
}
