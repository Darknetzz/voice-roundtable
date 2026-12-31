//! Sums worked out for seats, whose models are unsure at them: `(3 + 4.5) * 12% of 80` is not read, but what a
//! pocket calculator takes is. Whole numbers and fractions are kept exact as long as they fit. Pure.

/// The longest sum, and how deep its brackets go.
const MAX_CHARS: usize = 500;
const MAX_DEPTH: usize = 50;

/// A number: as a fraction where it is known exactly, and always as a decimal.
#[derive(Clone, Copy, Debug)]
struct Number {
    exact: Option<(i128, i128)>,
    near: f64,
}

type Said<T> = Result<T, String>;

impl Number {
    fn near(near: f64) -> Number {
        Number { exact: None, near }
    }

    fn whole(whole: i128) -> Number {
        Number { exact: Some((whole, 1)), near: whole as f64 }
    }

    /// A fraction brought down to its smallest, or the decimal where it does not fit.
    fn over(top: Option<i128>, under: Option<i128>, near: f64) -> Number {
        let (Some(top), Some(under)) = (top, under) else { return Number::near(near) };
        let (mut a, mut b) = (top.unsigned_abs(), under.unsigned_abs());
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let Some(by) = i128::try_from(a).ok().filter(|by| *by != 0) else { return Number::near(near) };
        let sign = if under < 0 { -1 } else { 1 };
        match ((top / by).checked_mul(sign), (under / by).checked_mul(sign)) {
            (Some(top), Some(under)) => Number { exact: Some((top, under)), near: top as f64 / under as f64 },
            _ => Number::near(near),
        }
    }

    fn plus(self, other: Number) -> Number {
        let near = self.near + other.near;
        let (Some((a, b)), Some((c, d))) = (self.exact, other.exact) else { return Number::near(near) };
        let top = a.checked_mul(d).zip(c.checked_mul(b)).and_then(|(one, two)| one.checked_add(two));
        Number::over(top, b.checked_mul(d), near)
    }

    fn times(self, other: Number) -> Number {
        let near = self.near * other.near;
        let (Some((a, b)), Some((c, d))) = (self.exact, other.exact) else { return Number::near(near) };
        Number::over(a.checked_mul(c), b.checked_mul(d), near)
    }

    fn less(self) -> Number {
        self.times(Number::whole(-1))
    }

    fn by(self, other: Number) -> Said<Number> {
        if other.near == 0.0 {
            return Err("nothing can be divided by zero".into());
        }
        let turned = match other.exact {
            Some((top, under)) => Number::over(Some(under), Some(top), 1.0 / other.near),
            None => Number::near(1.0 / other.near),
        };
        Ok(match (self.exact, turned.exact) {
            (Some(_), Some(_)) => self.times(turned),
            _ => Number::near(self.near / other.near),
        })
    }

    /// What is left after dividing, with the sign of what was divided.
    fn left(self, other: Number) -> Said<Number> {
        let times = self.by(other)?;
        let times = match times.exact {
            Some((top, under)) => Number::whole(top / under),
            None => Number::near(times.near.trunc()),
        };
        Ok(self.plus(times.times(other).less()))
    }

    fn to_the(self, power: Number) -> Said<Number> {
        let near = self.near.powf(power.near);
        let Some((times, 1)) = power.exact.filter(|(times, _)| times.unsigned_abs() <= 512) else {
            return Ok(Number::near(near));
        };
        let mut all = Number::whole(1);
        for _ in 0..times.unsigned_abs() {
            all = all.times(self);
            if all.exact.is_none() {
                return if times < 0 && self.near == 0.0 { Number::whole(1).by(self) } else { Ok(Number::near(near)) };
            }
        }
        if times < 0 { Number::whole(1).by(all) } else { Ok(all) }
    }

    /// To a whole number: `how` for the decimal, and what is added to the fraction before it is cut down.
    fn round(self, how: fn(f64) -> f64, add: (i128, i128)) -> Number {
        match self.plus(Number::over(Some(add.0), Some(add.1), 0.0)).exact {
            Some((top, under)) => Number::whole(top.div_euclid(under)),
            None => Number::near(how(self.near)),
        }
    }

    fn shown(self) -> Said<String> {
        if !self.near.is_finite() {
            return Err("that is too large, or no number at all".into());
        }
        if let Some((top, under)) = self.exact {
            if under == 1 {
                return Ok(top.to_string());
            }
            // Exact as a decimal when it ends within a few places.
            let mut places = 0;
            let mut scale = 1i128;
            while places < 12 && scale % under != 0 {
                scale *= 10;
                places += 1;
            }
            if scale % under == 0
                && let Some(all) = top.checked_mul(scale / under)
            {
                let (sign, all) = (if all < 0 { "-" } else { "" }, all.unsigned_abs());
                let scale = scale.unsigned_abs();
                return Ok(format!("{sign}{}.{:0places$}", all / scale, all % scale));
            }
        }
        let size = self.near.abs();
        if size != 0.0 && !(1e-6..1e15).contains(&size) {
            return Ok(format!("about {:.11e}", self.near));
        }
        let places = 12usize.saturating_sub(size.max(1.0).log10() as usize);
        let text = format!("{:.places$}", self.near);
        let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
        Ok(format!("about {text}"))
    }
}

struct Reader<'a> {
    left: &'a str,
    depth: usize,
}

impl Reader<'_> {
    fn takes(&mut self, signs: &[char]) -> Option<char> {
        self.left = self.left.trim_start();
        let sign = self.left.chars().next().filter(|c| signs.contains(c))?;
        self.left = &self.left[sign.len_utf8()..];
        Some(sign)
    }

    fn sum(&mut self) -> Said<Number> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("too many brackets inside each other".into());
        }
        let mut all = self.product()?;
        while let Some(sign) = self.takes(&['+', '-', '−', '–']) {
            let next = self.product()?;
            all = all.plus(if sign == '+' { next } else { next.less() });
        }
        self.depth -= 1;
        Ok(all)
    }

    fn product(&mut self) -> Said<Number> {
        let mut all = self.signed()?;
        loop {
            // `**` is a power, and read by `power`.
            match self.takes(&['*', '×', '·', '/', '÷', ':', '%']) {
                Some('/' | '÷' | ':') => all = all.by(self.signed()?)?,
                Some('%') => all = all.left(self.signed()?)?,
                Some(_) => all = all.times(self.signed()?),
                None => return Ok(all),
            }
        }
    }

    /// `-2^2` is -4, as in every book.
    fn signed(&mut self) -> Said<Number> {
        let mut less = false;
        while let Some(sign) = self.takes(&['+', '-', '−', '–']) {
            less ^= sign != '+';
        }
        let number = self.power()?;
        Ok(if less { number.less() } else { number })
    }

    fn power(&mut self) -> Said<Number> {
        let base = self.value()?;
        let rest = self.left.trim_start();
        let Some(rest) = rest.strip_prefix("**").or_else(|| rest.strip_prefix('^')) else { return Ok(base) };
        self.left = rest;
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("too many powers of each other".into());
        }
        let power = self.signed()?;
        self.depth -= 1;
        base.to_the(power)
    }

    fn value(&mut self) -> Said<Number> {
        if self.takes(&['(']).is_some() {
            let inside = self.sum()?;
            return self.takes(&[')']).map(|_| inside).ok_or("a bracket is not closed".into());
        }
        self.left = self.left.trim_start();
        let end = |of: fn(char) -> bool| self.left.find(|c| !of(c)).unwrap_or(self.left.len());
        let (name, rest) = self.left.split_at(end(|c| c.is_ascii_alphabetic()));
        if !name.is_empty() {
            self.left = rest;
            return self.named(&name.to_lowercase());
        }
        let (digits, rest) = self.left.split_at(end(|c| c.is_ascii_digit() || c == '.' || c == '_'));
        if digits.is_empty() {
            let next: String = self.left.chars().take(10).collect();
            return Err(if next.is_empty() {
                "the sum ends too early".into()
            } else {
                format!("a number has to stand before {next:?}")
            });
        }
        self.left = rest;
        number(&digits.replace('_', "")).ok_or_else(|| format!("{digits} is no number"))
    }

    fn named(&mut self, name: &str) -> Said<Number> {
        match name {
            "pi" => return Ok(Number::near(std::f64::consts::PI)),
            "e" => return Ok(Number::near(std::f64::consts::E)),
            _ => {}
        }
        if self.takes(&['(']).is_none() {
            return Err(format!("{name} is not known here: write numbers alone"));
        }
        let mut all = vec![self.sum()?];
        while self.takes(&[',', ';']).is_some() {
            all.push(self.sum()?);
        }
        if self.takes(&[')']).is_none() {
            return Err("a bracket is not closed".into());
        }
        let least = |all: Vec<Number>, sign: f64| {
            all.into_iter().min_by(|a, b| (a.near * sign).total_cmp(&(b.near * sign))).unwrap_or(Number::whole(0))
        };
        match (name, &all[..]) {
            ("min", _) => return Ok(least(all, 1.0)),
            ("max", _) => return Ok(least(all, -1.0)),
            ("round", [number, places]) => {
                let scale = Number::whole(10).to_the(*places)?;
                return number.times(scale).round(f64::round, (1, 2)).by(scale);
            }
            _ => {}
        }
        let [x] = all[..] else { return Err(format!("{name} takes one number")) };
        Ok(match name {
            "abs" if x.near < 0.0 => x.less(),
            "abs" => x,
            "round" => x.round(f64::round, (1, 2)),
            "floor" => x.round(f64::floor, (0, 1)),
            "ceil" => x.less().round(f64::floor, (0, 1)).less(),
            "sqrt" => {
                let root = x.near.sqrt();
                let whole = Number::whole(root.round() as i128);
                let is_it = |exact| exact == whole.times(whole).exact && root < 1e15;
                if x.exact.is_some_and(|exact| is_it(Some(exact))) { whole } else { Number::near(root) }
            }
            "ln" => Number::near(x.near.ln()),
            "log" => Number::near(x.near.log10()),
            "exp" => Number::near(x.near.exp()),
            "sin" => Number::near(x.near.sin()),
            "cos" => Number::near(x.near.cos()),
            "tan" => Number::near(x.near.tan()),
            _ => return Err(format!("{name} is not known here")),
        })
    }
}

/// `12` or `3.5`, exact while it fits.
fn number(digits: &str) -> Option<Number> {
    let near = digits.parse().ok()?;
    let (whole, part) = digits.split_once('.').unwrap_or((digits, ""));
    let under = u32::try_from(part.len()).ok().and_then(|places| 10i128.checked_pow(places));
    Some(Number::over(format!("{whole}{part}").parse().ok(), under, near))
}

/// Work out a sum: the answer, with "about" before one that is rounded, or what is wrong with it.
pub fn work_out(sum: &str) -> Result<String, String> {
    if sum.chars().count() > MAX_CHARS {
        return Err(format!("the sum is longer than {MAX_CHARS} characters"));
    }
    let mut reader = Reader { left: sum, depth: 0 };
    let answer = reader.sum()?;
    match reader.left.trim() {
        "" => answer.shown(),
        left => Err(format!("{left:?} cannot be read: write it as 2 * (3 + 4) / 5")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_are_worked_out_exactly_where_they_can_be() {
        for (sum, answer) in [
            ("2 + 3 * 4", "14"),
            ("(2 + 3) * 4", "20"),
            ("0.1 + 0.2", "0.3"),
            ("1/3 * 3", "1"),
            ("7 / 4", "1.75"),
            ("-7 / 4", "-1.75"),
            ("-0.5", "-0.5"),
            ("-2^2", "-4"),
            ("2^3^2", "512"),
            ("2**-2", "0.25"),
            ("2 ^ 100", "1267650600228229401496703205376"),
            ("123456789 * 987654321", "121932631112635269"),
            ("17 % 5", "2"),
            ("-7 % 3", "-1"),
            ("3 × 4 ÷ 6 − 1", "1"),
            ("1_000 * 1.25", "1250"),
            ("sqrt(144) + abs(-3)", "15"),
            ("round(2.5) + floor(-1.5) + ceil(1.2)", "3"),
            ("round(3.14159, 2)", "3.14"),
            ("max(3, 9, 4) - min(2; 1)", "8"),
            ("0 * -1", "0"),
        ] {
            assert_eq!(work_out(sum).as_deref(), Ok(answer), "{sum}");
        }
    }

    #[test]
    fn what_is_rounded_says_so() {
        for (sum, answer) in [
            ("2 / 3", "about 0.666666666667"),
            ("sqrt(2)", "about 1.414213562373"),
            ("2 * pi", "about 6.28318530718"),
            ("10 ^ 60", "about 1.00000000000e60"),
            ("1 / 10^30", "about 1.00000000000e-30"),
        ] {
            assert_eq!(work_out(sum).as_deref(), Ok(answer), "{sum}");
        }
    }

    #[test]
    fn what_is_no_sum_is_refused() {
        let deep = format!("{}1{}", "(".repeat(60), ")".repeat(60));
        let long = "1+".repeat(300) + "1";
        let powers = "2^".repeat(200) + "2";
        for sum in [
            "",
            "2 +",
            "(2",
            "2)",
            "1/0",
            "5 % 0",
            "0^-1",
            "x + 1",
            "2 3",
            "1.2.3",
            "sqrt(-1)",
            "10^400",
            "fly(2)",
            "sqrt(1, 2)",
            "$5",
            "7 & 8",
            &deep,
            &long,
            &powers,
        ] {
            assert!(work_out(sum).is_err(), "{sum}: {:?}", work_out(sum));
        }
    }
}
