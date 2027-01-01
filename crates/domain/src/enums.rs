//! Domain enums and finite-state machine transition rules.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum UserRole {
    Customer,
    Courier,
    Manager,
    Admin,
}

impl UserRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Customer => "customer",
            Self::Courier => "courier",
            Self::Manager => "manager",
            Self::Admin => "admin",
        }
    }

    pub const fn requires_totp(self) -> bool {
        matches!(self, Self::Manager | Self::Admin)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProgramStatus {
    Draft,
    ComingSoon,
    Active,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrderStatus {
    Pending,
    Paid,
    Allocated,
    Delivered,
    Expired,
    Refunded,
}

impl OrderStatus {
    /// State machine resmi pesanan (lihat `docs/02-database-erd.md` §5).
    pub const fn can_transition_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Pending, Self::Paid | Self::Expired)
                | (Self::Paid, Self::Allocated | Self::Refunded)
                | (Self::Allocated, Self::Delivered | Self::Paid)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaymentStatus {
    Pending,
    Paid,
    Expired,
    LateReview,
    Failed,
}

impl PaymentStatus {
    pub const fn can_transition_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Pending, Self::Paid | Self::Expired | Self::Failed)
                | (Self::Expired, Self::LateReview)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaymentMethod {
    Qris,
    Va,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DistributionStatus {
    Scheduled,
    InTransit,
    HandedOver,
    Verified,
    Rejected,
    Cancelled,
}

impl DistributionStatus {
    /// State machine resmi pengantaran (lihat `docs/02-database-erd.md` §5).
    pub const fn can_transition_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Scheduled, Self::InTransit | Self::Cancelled)
                | (Self::InTransit, Self::HandedOver)
                | (Self::HandedOver, Self::Verified | Self::Rejected)
                | (Self::Rejected, Self::HandedOver)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProofStatus {
    Pending,
    Verified,
    Rejected,
}

impl ProofStatus {
    pub const fn can_transition_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Pending, Self::Verified | Self::Rejected)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RefundStatus {
    Requested,
    Approved,
    Rejected,
    Completed,
}

impl RefundStatus {
    pub const fn can_transition_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Requested, Self::Approved | Self::Rejected) | (Self::Approved, Self::Completed)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MessageModerationStatus {
    None,
    PendingModeration,
    Approved,
    Rejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustomRequestStatus {
    New,
    Quoted,
    Approved,
    Rejected,
    Expired,
}

impl CustomRequestStatus {
    /// State machine resmi permintaan khusus (Board 6, 9, 11).
    pub const fn can_transition_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::New, Self::Quoted | Self::Rejected)
                | (
                    Self::Quoted,
                    Self::Approved | Self::Rejected | Self::Expired
                )
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TxDirection {
    In,
    Out,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FinancialTxType {
    RevenueOrder,
    MdrFee,
    RefundOut,
    ExpenseOut,
    CapitalIn,
    CapitalOut,
}

impl FinancialTxType {
    pub const fn direction(self) -> TxDirection {
        match self {
            Self::RevenueOrder | Self::CapitalIn => TxDirection::In,
            Self::MdrFee | Self::RefundOut | Self::ExpenseOut | Self::CapitalOut => {
                TxDirection::Out
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_role_totp_requirement() {
        assert!(!UserRole::Customer.requires_totp());
        assert!(!UserRole::Courier.requires_totp());
        assert!(UserRole::Manager.requires_totp());
        assert!(UserRole::Admin.requires_totp());
    }

    #[test]
    fn order_status_transitions() {
        assert!(OrderStatus::Pending.can_transition_to(OrderStatus::Paid));
        assert!(OrderStatus::Pending.can_transition_to(OrderStatus::Expired));
        assert!(OrderStatus::Paid.can_transition_to(OrderStatus::Allocated));
        assert!(OrderStatus::Paid.can_transition_to(OrderStatus::Refunded));
        assert!(OrderStatus::Allocated.can_transition_to(OrderStatus::Delivered));
        assert!(OrderStatus::Allocated.can_transition_to(OrderStatus::Paid));

        assert!(!OrderStatus::Pending.can_transition_to(OrderStatus::Delivered));
        assert!(!OrderStatus::Expired.can_transition_to(OrderStatus::Paid));
        assert!(!OrderStatus::Delivered.can_transition_to(OrderStatus::Refunded));
        assert!(!OrderStatus::Refunded.can_transition_to(OrderStatus::Paid));
    }

    #[test]
    fn payment_status_transitions() {
        assert!(PaymentStatus::Pending.can_transition_to(PaymentStatus::Paid));
        assert!(PaymentStatus::Pending.can_transition_to(PaymentStatus::Expired));
        assert!(PaymentStatus::Expired.can_transition_to(PaymentStatus::LateReview));
        assert!(!PaymentStatus::Expired.can_transition_to(PaymentStatus::Paid));
        assert!(!PaymentStatus::Paid.can_transition_to(PaymentStatus::Expired));
    }

    #[test]
    fn distribution_status_transitions() {
        assert!(DistributionStatus::Scheduled.can_transition_to(DistributionStatus::InTransit));
        assert!(DistributionStatus::Scheduled.can_transition_to(DistributionStatus::Cancelled));
        assert!(DistributionStatus::InTransit.can_transition_to(DistributionStatus::HandedOver));
        assert!(DistributionStatus::HandedOver.can_transition_to(DistributionStatus::Verified));
        assert!(DistributionStatus::HandedOver.can_transition_to(DistributionStatus::Rejected));
        assert!(DistributionStatus::Rejected.can_transition_to(DistributionStatus::HandedOver));

        assert!(!DistributionStatus::Scheduled.can_transition_to(DistributionStatus::Verified));
        assert!(!DistributionStatus::Verified.can_transition_to(DistributionStatus::Rejected));
        assert!(!DistributionStatus::Cancelled.can_transition_to(DistributionStatus::InTransit));
    }

    #[test]
    fn proof_and_refund_transitions() {
        assert!(ProofStatus::Pending.can_transition_to(ProofStatus::Verified));
        assert!(ProofStatus::Pending.can_transition_to(ProofStatus::Rejected));
        assert!(!ProofStatus::Verified.can_transition_to(ProofStatus::Pending));

        assert!(RefundStatus::Requested.can_transition_to(RefundStatus::Approved));
        assert!(RefundStatus::Requested.can_transition_to(RefundStatus::Rejected));
        assert!(RefundStatus::Approved.can_transition_to(RefundStatus::Completed));
        assert!(!RefundStatus::Requested.can_transition_to(RefundStatus::Completed));
    }

    #[test]
    fn custom_request_and_financial_tx_rules() {
        assert!(CustomRequestStatus::New.can_transition_to(CustomRequestStatus::Quoted));
        assert!(CustomRequestStatus::New.can_transition_to(CustomRequestStatus::Rejected));
        assert!(CustomRequestStatus::Quoted.can_transition_to(CustomRequestStatus::Approved));
        assert!(CustomRequestStatus::Quoted.can_transition_to(CustomRequestStatus::Expired));
        assert!(!CustomRequestStatus::New.can_transition_to(CustomRequestStatus::Approved));
        assert!(!CustomRequestStatus::Expired.can_transition_to(CustomRequestStatus::Approved));

        assert_eq!(FinancialTxType::RevenueOrder.direction(), TxDirection::In);
        assert_eq!(FinancialTxType::CapitalIn.direction(), TxDirection::In);
        assert_eq!(FinancialTxType::MdrFee.direction(), TxDirection::Out);
        assert_eq!(FinancialTxType::RefundOut.direction(), TxDirection::Out);
        assert_eq!(FinancialTxType::ExpenseOut.direction(), TxDirection::Out);
        assert_eq!(FinancialTxType::CapitalOut.direction(), TxDirection::Out);
    }
}
