//! Integer Rupiah monetary newtype (never use floating-point for money).

use serde::{Deserialize, Serialize};
use std::fmt;
use utoipa::ToSchema;

/// Nominal uang dalam satuan integer Rupiah (mis. `Rupiah(30_000)` = Rp30.000).
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    Serialize,
    Deserialize,
    ToSchema,
)]
#[serde(transparent)]
pub struct Rupiah(pub i64);

impl Rupiah {
    pub const ZERO: Self = Self(0);

    pub const fn new(amount: i64) -> Self {
        Self(amount)
    }

    pub const fn value(self) -> i64 {
        self.0
    }

    pub const fn is_positive(self) -> bool {
        self.0 > 0
    }

    pub const fn checked_add(self, rhs: Self) -> Option<Self> {
        match self.0.checked_add(rhs.0) {
            Some(v) => Some(Self(v)),
            None => None,
        }
    }

    pub const fn checked_sub(self, rhs: Self) -> Option<Self> {
        match self.0.checked_sub(rhs.0) {
            Some(v) => Some(Self(v)),
            None => None,
        }
    }

    pub const fn checked_mul(self, qty: i64) -> Option<Self> {
        match self.0.checked_mul(qty) {
            Some(v) => Some(Self(v)),
            None => None,
        }
    }

    /// Format standar tampilan Indonesia, contoh: `Rp30.000` atau `-Rp137`.
    pub fn format_id(self) -> String {
        let negative = self.0 < 0;
        let abs = self.0.unsigned_abs();
        let digits = abs.to_string();
        let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
        for (idx, ch) in digits.chars().rev().enumerate() {
            if idx > 0 && idx % 3 == 0 {
                grouped.push('.');
            }
            grouped.push(ch);
        }
        let formatted: String = grouped.chars().rev().collect();
        if negative {
            format!("-Rp{formatted}")
        } else {
            format!("Rp{formatted}")
        }
    }
}

impl fmt::Display for Rupiah {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.format_id())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_id_formats_thousands_and_sign() {
        assert_eq!(Rupiah(0).format_id(), "Rp0");
        assert_eq!(Rupiah(137).format_id(), "Rp137");
        assert_eq!(Rupiah(30_000).format_id(), "Rp30.000");
        assert_eq!(Rupiah(1_250_000).format_id(), "Rp1.250.000");
        assert_eq!(Rupiah(-137).format_id(), "-Rp137");
        assert_eq!(format!("{}", Rupiah(59_863)), "Rp59.863");
    }

    #[test]
    fn checked_arithmetic_handles_normal_and_overflow() {
        assert_eq!(Rupiah(30_000).checked_mul(2), Some(Rupiah(60_000)));
        assert_eq!(
            Rupiah(60_000).checked_sub(Rupiah(137)),
            Some(Rupiah(59_863))
        );
        assert_eq!(Rupiah(i64::MAX).checked_add(Rupiah(1)), None);
        assert_eq!(Rupiah(i64::MIN).checked_sub(Rupiah(1)), None);
        assert_eq!(Rupiah(i64::MAX).checked_mul(2), None);
    }

    #[test]
    fn serde_is_transparent_integer() {
        let json = serde_json::to_string(&Rupiah(30_000));
        assert_eq!(json.ok().as_deref(), Some("30000"));
        let parsed: Result<Rupiah, _> = serde_json::from_str("59863");
        assert_eq!(parsed.ok(), Some(Rupiah(59_863)));
    }
}
