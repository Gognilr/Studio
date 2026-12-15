use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BudgetError {
    #[error(
        "budget exhausted: reserved {reserved_cents} + request {requested_cents} > cap {cap_cents}"
    )]
    BudgetExceeded {
        reserved_cents: u64,
        requested_cents: u64,
        cap_cents: u64,
    },
    #[error("max calls cap ({0}) reached")]
    MaxCallsExceeded(u32),
    #[error("unknown cost pricing cannot be treated as zero")]
    UnknownPricingNotZero,
    #[error("in-flight request '{0}' is unresolved and cannot be auto-retried")]
    AmbiguousInFlight(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostEstimate {
    pub worst_case_cents: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageRecord {
    pub request_id: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub actual_cents: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BudgetLedger {
    pub cap_cents: u64,
    pub max_calls: u32,
    pub spent_cents: u64,
    pub reserved_cents: u64,
    pub calls_used: u32,
    pub in_flight_request_id: Option<String>,
    pub unknown_cost_events: u32,
}

impl BudgetLedger {
    pub fn new(cap_cents: u64, max_calls: u32) -> Self {
        Self {
            cap_cents,
            max_calls,
            spent_cents: 0,
            reserved_cents: 0,
            calls_used: 0,
            in_flight_request_id: None,
            unknown_cost_events: 0,
        }
    }

    /// Pre-reserves worst-case cost before dispatching any network call (ZK-15).
    pub fn reserve(&mut self, request_id: &str, est: &CostEstimate) -> Result<u64, BudgetError> {
        if let Some(active) = &self.in_flight_request_id {
            return Err(BudgetError::AmbiguousInFlight(active.clone()));
        }
        if self.calls_used >= self.max_calls {
            return Err(BudgetError::MaxCallsExceeded(self.max_calls));
        }
        let worst = est
            .worst_case_cents
            .ok_or(BudgetError::UnknownPricingNotZero)?;
        if self.spent_cents + self.reserved_cents + worst > self.cap_cents {
            return Err(BudgetError::BudgetExceeded {
                reserved_cents: self.spent_cents + self.reserved_cents,
                requested_cents: worst,
                cap_cents: self.cap_cents,
            });
        }
        self.reserved_cents += worst;
        self.calls_used += 1;
        self.in_flight_request_id = Some(request_id.to_string());
        Ok(worst)
    }

    /// Settles an in-flight call. Unknown actual cost is tracked explicitly, never coerced to $0.
    pub fn settle(&mut self, reserved: u64, usage: &UsageRecord) {
        self.reserved_cents = self.reserved_cents.saturating_sub(reserved);
        self.in_flight_request_id = None;
        match usage.actual_cents {
            Some(c) => self.spent_cents += c,
            None => {
                self.unknown_cost_events += 1;
                // Retain worst-case reservation in spent ceiling conservatively
                self.spent_cents += reserved;
            }
        }
    }
}
