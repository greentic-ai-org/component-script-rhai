//! Decimal strings keep money out of JSON/Rhai binary floating point. Exact
//! operations reject precision loss; division can round only by explicit policy.
use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive, Zero};
use rhai::{Engine, EvalAltResult, INT};
use rust_decimal::{Decimal, RoundingStrategy};

type Result<T> = std::result::Result<T, Box<EvalAltResult>>;

fn parse(value: &str) -> Result<Decimal> {
    Decimal::from_str_exact(value)
        .map_err(|_| format!("Invalid or out-of-range decimal: {value}").into())
}

fn power(scale: u32) -> BigInt {
    BigInt::from(10).pow(scale)
}

fn decimal(mut mantissa: BigInt, mut scale: u32) -> Result<Decimal> {
    while scale > 0 && (&mantissa % 10u8).is_zero() {
        mantissa /= 10u8;
        scale -= 1;
    }
    if scale > 28 {
        return Err("Decimal precision exceeds 28 places".into());
    }
    let value = mantissa.to_i128().ok_or("Decimal overflow")?;
    Decimal::try_from_i128_with_scale(value, scale).map_err(|_| "Decimal overflow".into())
}

fn arithmetic(a: &str, b: &str, op: char) -> Result<String> {
    let a = parse(a)?.normalize();
    let b = parse(b)?.normalize();
    let value = match op {
        '*' => decimal(
            BigInt::from(a.mantissa()) * BigInt::from(b.mantissa()),
            a.scale() + b.scale(),
        )?,
        '+' | '-' => {
            let scale = a.scale().max(b.scale());
            let left = BigInt::from(a.mantissa()) * power(scale - a.scale());
            let right = BigInt::from(b.mantissa()) * power(scale - b.scale());
            decimal(
                if op == '+' {
                    left + right
                } else {
                    left - right
                },
                scale,
            )?
        }
        '/' => {
            let value = a
                .checked_div(b)
                .ok_or("Decimal overflow or division by zero")?;
            // No silent truncation or rounding of repeating/underflowing division.
            let product = arithmetic(&value.to_string(), &b.to_string(), '*')?;
            if parse(&product)? != a {
                return Err(
                    "Division requires an explicit rounding policy; use decimal_div_round".into(),
                );
            }
            value
        }
        _ => unreachable!(),
    };
    Ok(value.normalize().to_string())
}

fn strategy(mode: &str) -> Result<RoundingStrategy> {
    match mode {
        "half_even" => Ok(RoundingStrategy::MidpointNearestEven),
        "half_away_from_zero" => Ok(RoundingStrategy::MidpointAwayFromZero),
        "toward_zero" => Ok(RoundingStrategy::ToZero),
        _ => Err("Unsupported decimal rounding mode".into()),
    }
}

fn places(places: INT) -> Result<u32> {
    if !(0..=28).contains(&places) {
        return Err("Decimal places must be between 0 and 28".into());
    }
    Ok(places as u32)
}

fn divide_round(a: &str, b: &str, digits: INT, mode: &str) -> Result<String> {
    let digits = places(digits)?;
    strategy(mode)?;
    let a = parse(a)?;
    let b = parse(b)?;
    if b.is_zero() {
        return Err("Division by zero".into());
    }
    let numerator = BigInt::from(a.mantissa()) * power(b.scale() + digits);
    let denominator = BigInt::from(b.mantissa()) * power(a.scale());
    let mut quotient = &numerator / &denominator;
    let remainder = (&numerator % &denominator).abs();
    let comparison = (remainder * 2u8).cmp(&denominator.abs());
    let increment = match mode {
        "toward_zero" => false,
        "half_away_from_zero" => !comparison.is_lt(),
        "half_even" => comparison.is_gt() || (comparison.is_eq() && !(&quotient % 2u8).is_zero()),
        _ => unreachable!(),
    };
    if increment {
        quotient += if numerator.sign() == denominator.sign() {
            1
        } else {
            -1
        };
    }
    let mut value = decimal(quotient, digits)?;
    value.rescale(digits);
    Ok(value.to_string())
}

pub fn register(engine: &mut Engine) {
    for (name, op) in [
        ("decimal_add", '+'),
        ("decimal_sub", '-'),
        ("decimal_mul", '*'),
        ("decimal_div", '/'),
    ] {
        engine.register_fn(name, move |a: &str, b: &str| arithmetic(a, b, op));
    }
    engine.register_fn("decimal_div_round", divide_round);
    engine.register_fn("decimal_cmp", |a: &str, b: &str| -> Result<INT> {
        Ok(match parse(a)?.cmp(&parse(b)?) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        })
    });
    engine.register_fn(
        "decimal_round",
        |value: &str, digits: INT, mode: &str| -> Result<String> {
            let digits = places(digits)?;
            let mut rounded = parse(value)?.round_dp_with_strategy(digits, strategy(mode)?);
            rounded.rescale(digits);
            Ok(rounded.to_string())
        },
    );
}
