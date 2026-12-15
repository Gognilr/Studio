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
    #[error("usage must match the active request and its original reservation")]
    InvalidReservation,
    #[error("cost is not representable")]
    CostOverflow,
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
        if request_id.trim().is_empty() || self.reserved_cents != 0 {
            return Err(BudgetError::InvalidReservation);
        }
        if self.calls_used >= self.max_calls {
            return Err(BudgetError::MaxCallsExceeded(self.max_calls));
        }
        let worst = est
            .worst_case_cents
            .ok_or(BudgetError::UnknownPricingNotZero)?;
        if self.spent_cents > self.cap_cents || worst > self.cap_cents - self.spent_cents {
            return Err(BudgetError::BudgetExceeded {
                reserved_cents: self.spent_cents,
                requested_cents: worst,
                cap_cents: self.cap_cents,
            });
        }
        self.reserved_cents = worst;
        self.calls_used += 1;
        self.in_flight_request_id = Some(request_id.to_string());
        Ok(worst)
    }

    /// Settles an in-flight call. Unknown actual cost is tracked explicitly, never coerced to $0.
    pub fn settle(&mut self, reserved: u64, usage: &UsageRecord) -> Result<(), BudgetError> {
        if self.in_flight_request_id.as_deref() != Some(usage.request_id.as_str())
            || reserved != self.reserved_cents
        {
            return Err(BudgetError::InvalidReservation);
        }
        // Do not release the hold on an ambiguous or overflowing settlement.
        let spent = self
            .spent_cents
            .checked_add(usage.actual_cents.unwrap_or(reserved))
            .ok_or(BudgetError::CostOverflow)?;
        if usage.actual_cents.is_none() {
            self.unknown_cost_events = self
                .unknown_cost_events
                .checked_add(1)
                .ok_or(BudgetError::CostOverflow)?;
        }
        self.spent_cents = spent;
        self.reserved_cents = 0;
        self.in_flight_request_id = None;
        Ok(())
    }
}
