//! Validate the numeric limits used by provider catalogs.
use crate::KernelError;

/// Original catalog validation outcome, including the integer source diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogUnsignedPlan {
    Value(u64),
    Empty,
    Whitespace,
    InvalidUnsignedInteger { reason: &'static str },
    TooSmall,
}

/// Validates an unsigned catalog setting greater than one, without trimming.
pub fn catalog_unsigned_value(value: &str) -> Result<CatalogUnsignedPlan, KernelError> {
    if value.is_empty() {
        return Ok(CatalogUnsignedPlan::Empty);
    }
    if value.chars().any(char::is_whitespace) {
        return Ok(CatalogUnsignedPlan::Whitespace);
    }
    Ok(match value.parse::<u64>() {
        Ok(value) if value > 1 => CatalogUnsignedPlan::Value(value),
        Ok(_) => CatalogUnsignedPlan::TooSmall,
        Err(error) => CatalogUnsignedPlan::InvalidUnsignedInteger {
            reason: if *error.kind() == std::num::IntErrorKind::PosOverflow {
                "number too large to fit in target type"
            } else {
                "invalid digit found in string"
            },
        },
    })
}

#[cfg(test)]
#[path = "catalog_unsigned_tests.rs"]
mod tests;
