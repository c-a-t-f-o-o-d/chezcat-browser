//! Original exact binary64 significant-decimal rounding and emission.
//! https://262.ecma-international.org/17.0/#sec-number.prototype.toexponential
//! https://262.ecma-international.org/17.0/#sec-number.prototype.toprecision
use super::{number_to_fixed::Coefficient, Fault, Runtime, Value, WorkKind};

// At most 53 significand bits times 5^1074: below 2^2548, or 768
// decimal digits. Positive binary exponents need at most 1024 bits.
const COEFFICIENT_WORDS: usize = 81;
const EXACT_DIGITS: usize = 768;
const SIGNIFICANT_DIGITS: usize = 101; // toExponential(100)

fn bound() -> Fault { Fault::new("Number significant formatting exceeded binary64 representation storage.") }

impl Runtime {
    #[inline(never)]
    fn number_rounded_significand(&mut self, value: f64, precision: usize) -> Result<([u8; SIGNIFICANT_DIGITS], i32), Fault> {
        // Zero has no binary scaling or rounding work. Retain the small digit
        // scratch charge and the common output admission/emission checks.
        if value == 0.0 {
            self.work_as(SIGNIFICANT_DIGITS, WorkKind::NumberScratch)?;
            return Ok(([b'0'; SIGNIFICANT_DIGITS], 0));
        }
        self.work_as(std::mem::size_of::<Coefficient<COEFFICIENT_WORDS>>() + EXACT_DIGITS + SIGNIFICANT_DIGITS, WorkKind::NumberScratch)?;
        let bits=value.abs().to_bits();let raw_exponent=((bits>>52)&2047) as i32;
        let fraction=bits&((1u64<<52)-1);
        let significand=if raw_exponent==0 {fraction} else {fraction|(1u64<<52)};
        let binary_exponent=if raw_exponent==0 {-1074} else {raw_exponent-1075};
        let mut coefficient=Coefficient::<COEFFICIENT_WORDS>::new(significand);
        let scale=if binary_exponent<0 {-binary_exponent} else {0};
        for _ in 0..scale { self.step()?;coefficient.multiply_five(self)?; }
        if binary_exponent>0 {coefficient.shift_left(binary_exponent as usize,self)?;}
        let mut reversed=[b'0';EXACT_DIGITS];let mut count=0;
        loop {
            self.step()?;if count==EXACT_DIGITS {return Err(bound());}
            reversed[count]=coefficient.decimal_digit(self)?;count+=1;
            if coefficient.len==0 {break;}
        }
        let mut exponent=if significand==0 {0} else {count as i32-scale-1};
        let mut digits=[b'0';SIGNIFICANT_DIGITS];
        for i in 0..precision.min(count) {self.step()?;digits[i]=reversed[count-1-i];}
        // Exact decimal remainder: the first discarded digit >=5 rounds the
        // positive magnitude upward, including a tie. No floating scaling.
        if count>precision && reversed[count-1-precision]>=b'5' {
            let mut i=precision;
            loop {
                self.step()?;
                if i==0 {digits[0]=b'1';exponent+=1;break;}
                i-=1;
                if digits[i]!=b'9' {digits[i]+=1;break;}
                digits[i]=b'0';
            }
        }
        Ok((digits,exponent))
    }

    #[inline(never)]
    fn number_shortest_significand(&mut self, value: f64) -> Result<([u8; SIGNIFICANT_DIGITS],usize,i32),Fault> {
        self.work_as(64+SIGNIFICANT_DIGITS,WorkKind::NumberScratch)?;
        let text=super::number_text(value.abs());
        let (mantissa,exponent)=if let Some((m,e))=text.split_once('e') {(m,e.parse::<i32>().map_err(|_|bound())?)} else {(text.as_str(),0)};
        let point=mantissa.find('.').unwrap_or(mantissa.len());
        let mut digits=[b'0';SIGNIFICANT_DIGITS];let mut count=0;
        for b in mantissa.bytes().filter(|b|*b!=b'.') {
            self.step()?;if count==SIGNIFICANT_DIGITS||!b.is_ascii_digit(){return Err(bound());}
            digits[count]=b;count+=1;
        }
        let Some(first)=digits[..count].iter().position(|b|*b!=b'0') else {return Ok((digits,1,0));};
        let exponent=exponent+point as i32-first as i32-1;
        while count>first+1&&digits[count-1]==b'0' {self.step()?;count-=1;}
        digits.copy_within(first..count,0);
        Ok((digits,count-first,exponent))
    }

    #[inline(never)]
    pub(super) fn number_significant_format(&mut self,value:f64,precision:Option<usize>,exponential:bool)->Result<Value,Fault> {
        self.step()?;
        let (digits,width,exponent)=if let Some(precision)=precision {
            if !(1..=SIGNIFICANT_DIGITS).contains(&precision) {return Err(bound());}
            let (digits,exponent)=self.number_rounded_significand(value,precision)?;(digits,precision,exponent)
        } else {self.number_shortest_significand(value)?};
        let scientific=exponential||exponent< -6||exponent>=width as i32;
        let negative=usize::from(value<0.0);
        let magnitude=exponent.unsigned_abs();
        let exponent_width=if magnitude>=100 {3} else if magnitude>=10 {2} else {1};
        let length=negative+if scientific {width+usize::from(width>1)+2+exponent_width}
            else if exponent<0 {2+(-exponent-1) as usize+width}
            else {width+usize::from(exponent as usize+1<width)};
        if length>self.limits.capacity.string_bytes {return Err(Fault::new("Number significant output exceeds the string limit."));}
        self.work_as(length,WorkKind::ConversionOutput)?;
        for _ in 0..length {self.step()?;}
        let mut text=String::new();text.try_reserve_exact(length).map_err(|_|Fault::new("Cannot allocate Number significant output."))?;
        if negative!=0 {text.push('-');}
        if scientific {
            text.push(digits[0] as char);
            if width>1 {text.push('.');for b in &digits[1..width] {text.push(*b as char);}}
            text.push('e');text.push(if exponent<0 {'-'} else {'+'});
            if exponent_width==3 {text.push((b'0'+(magnitude/100) as u8) as char);}
            if exponent_width>=2 {text.push((b'0'+((magnitude/10)%10) as u8) as char);}
            text.push((b'0'+(magnitude%10) as u8) as char);
        } else if exponent<0 {
            text.push_str("0.");for _ in 0..(-exponent-1) {text.push('0');}
            for b in &digits[..width] {text.push(*b as char);}
        } else {
            for (i,b) in digits[..width].iter().enumerate() {if i==exponent as usize+1 {text.push('.');}text.push(*b as char);}
        }
        debug_assert_eq!(text.len(),length);
        self.checked_value(Value::String(text))
    }
}
