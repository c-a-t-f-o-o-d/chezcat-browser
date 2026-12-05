//! Original checked numeric staging for Math.min, Math.max and Math.hypot.
//! Existing numerical calculations and special-value precedence are retained.
use super::{Fault, Host, Runtime, Value, WorkKind};
impl Runtime {
    fn math_variadic_workspace(&mut self, bytes: usize, owned: &mut usize) -> Result<(), Fault> {
        let next = self.value_bytes.checked_add(bytes).filter(|n| *n <= self.limits.heap.retained_values)
            .ok_or_else(|| Fault::new("Variadic Math workspace limit reached."))?;
        let total = owned.checked_add(bytes).ok_or_else(|| Fault::new("Variadic Math accounting overflow."))?;
        self.value_bytes = next; *owned = total; Ok(())
    }
    pub(super) fn math_variadic_value(&mut self, name: &str, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        if args.len() > self.limits.capacity.arguments { return Err(self.argument_limit_fault()); }
        let bytes = args.len().checked_mul(std::mem::size_of::<f64>())
            .ok_or_else(|| Fault::new("Variadic Math scratch size overflow."))?;
        // The write and all existing numeric passes (at most four for hypot)
        // spend the job's real scratch-work allowance before allocation.
        self.work_as(bytes.checked_mul(6).ok_or_else(|| Fault::new("Variadic Math work size overflow."))?, WorkKind::NumberScratch)?;
        let mut owned = 0usize;
        let result = (|| {
            // This backing survives every numeric hook, including nested Math
            // calls, so its actual capacity shares retained admission with
            // callback publications until this operation exits.
            self.math_variadic_workspace(bytes, &mut owned)?;
            let mut values = Vec::<f64>::new();
            values.try_reserve_exact(args.len()).map_err(|_| Fault::new("Variadic Math scratch reservation failed."))?;
            let actual = values.capacity().checked_mul(std::mem::size_of::<f64>())
                .ok_or_else(|| Fault::new("Variadic Math allocation size overflow."))?;
            if actual > bytes { self.math_variadic_workspace(actual - bytes, &mut owned)?; }
            for value in args {
                self.step()?;
                values.push(self.binary_number(value, host)?);
            }
            self.step()?;
            // Convert every argument before applying result precedence. Keep
            // the existing scaled hypot calculation and signed-zero ties.
            let result = match name {
            "min" | "max" => {
                let minimum = name == "min";
                let mut result = if minimum {
                    f64::INFINITY
                } else {
                    f64::NEG_INFINITY
                };
                for value in values {
                    if value.is_nan() {
                        result = f64::NAN;
                        break;
                    }
                    if if minimum {
                        value < result
                    } else {
                        value > result
                    } || value == 0.0 && result == 0.0 && value.is_sign_negative() == minimum
                    {
                        result = value;
                    }
                }
                result
            }
            "hypot" => {
                if values.iter().any(|value| value.is_infinite()) {
                    f64::INFINITY
                } else if values.iter().any(|value| value.is_nan()) {
                    f64::NAN
                } else {
                    let scale = values
                        .iter()
                        .fold(0.0f64, |largest, value| largest.max(value.abs()));
                    if scale == 0.0 {
                        0.0
                    } else {
                        let sum: f64 = values.iter().map(|value| (value / scale).powi(2)).sum();
                        scale * sum.sqrt()
                    }
                }
            }
                _ => return Err(Fault::new("Unsupported variadic Math method.")),
            };
            Ok(Value::Number(result))
        })();
        self.value_bytes = self.value_bytes.checked_sub(owned)
            .ok_or_else(|| Fault::new("Variadic Math workspace refund failed."))?;
        result
    }
}
