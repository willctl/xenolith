//! Filing states shared by the service and the Wasm window. This module
//! deliberately has no storage or platform dependencies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditState {
    Pending,
    Rejected,
    Refiled,
    Approved,
    Undone,
    Filed,
    Unknown,
}

impl EditState {
    pub fn parse(value: &str) -> Self {
        match value {
            "pending" => Self::Pending,
            "rejected" => Self::Rejected,
            "refiled" => Self::Refiled,
            "approved" => Self::Approved,
            "undone" => Self::Undone,
            "filed" => Self::Filed,
            _ => Self::Unknown,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Rejected => "rejected",
            Self::Refiled => "refiled",
            Self::Approved => "approved",
            Self::Undone => "undone",
            Self::Filed => "filed",
            Self::Unknown => "unknown",
        }
    }
}

#[cfg(test)]
#[test]
fn window_states_round_trip_through_json() {
    for name in ["pending", "rejected", "refiled", "approved", "undone", "filed", "unknown"] {
        let page = serde_json::json!({"state": EditState::parse(name).as_str()});
        assert_eq!(page["state"], name);
    }
    assert_eq!(EditState::parse("unexpected"), EditState::Unknown);
}
