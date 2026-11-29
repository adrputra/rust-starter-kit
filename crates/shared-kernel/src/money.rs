use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// ISO 4217 currency codes supported by [`Money`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Currency {
    #[serde(rename = "IDR")]
    Idr,
    #[serde(rename = "USD")]
    Usd,
    #[serde(rename = "EUR")]
    Eur,
}

impl Currency {
    /// ISO 4217 alphabetic code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Idr => "IDR",
            Self::Usd => "USD",
            Self::Eur => "EUR",
        }
    }
}

/// An amount in integer minor units. Floating point money is never used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Money {
    minor: i64,
    currency: Currency,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum MoneyError {
    #[error("cannot combine amounts in different currencies")]
    CurrencyMismatch,
    #[error("amount is outside the representable range")]
    Overflow,
}

impl Money {
    #[must_use]
    pub const fn new(minor: i64, currency: Currency) -> Self {
        Self { minor, currency }
    }

    #[must_use]
    pub const fn minor(self) -> i64 {
        self.minor
    }

    #[must_use]
    pub const fn currency(self) -> Currency {
        self.currency
    }

    pub fn checked_add(self, other: Self) -> Result<Self, MoneyError> {
        if self.currency != other.currency {
            return Err(MoneyError::CurrencyMismatch);
        }

        let minor = self
            .minor
            .checked_add(other.minor)
            .ok_or(MoneyError::Overflow)?;

        Ok(Self::new(minor, self.currency))
    }

    pub fn checked_sub(self, other: Self) -> Result<Self, MoneyError> {
        if self.currency != other.currency {
            return Err(MoneyError::CurrencyMismatch);
        }

        let minor = self
            .minor
            .checked_sub(other.minor)
            .ok_or(MoneyError::Overflow)?;

        Ok(Self::new(minor, self.currency))
    }
}

impl fmt::Display for Money {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} {}", self.minor, self.currency.code())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_and_subtracts_same_currency() {
        let price = Money::new(1_500, Currency::Usd);
        let tax = Money::new(375, Currency::Usd);

        assert_eq!(price.checked_add(tax), Ok(Money::new(1_875, Currency::Usd)));
        assert_eq!(price.checked_sub(tax), Ok(Money::new(1_125, Currency::Usd)));
    }

    #[test]
    fn rejects_currency_mismatch() {
        let usd = Money::new(100, Currency::Usd);
        let idr = Money::new(100, Currency::Idr);

        assert_eq!(usd.checked_add(idr), Err(MoneyError::CurrencyMismatch));
        assert_eq!(usd.checked_sub(idr), Err(MoneyError::CurrencyMismatch));
    }

    #[test]
    fn rejects_overflow() {
        let max = Money::new(i64::MAX, Currency::Usd);
        let one = Money::new(1, Currency::Usd);

        assert_eq!(max.checked_add(one), Err(MoneyError::Overflow));
    }

    #[test]
    fn renders_iso_code() {
        assert_eq!(Money::new(2_000, Currency::Idr).to_string(), "2000 IDR");
    }
}
