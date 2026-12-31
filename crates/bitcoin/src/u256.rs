//! 256-bit unsigned integers on four little-endian 64-bit limbs.

use core::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct U256(pub [u64; 4]);

impl Ord for U256 {
    fn cmp(&self, o: &Self) -> Ordering {
        for i in (0..4).rev() {
            match self.0[i].cmp(&o.0[i]) {
                Ordering::Equal => continue,
                r => return r,
            }
        }
        Ordering::Equal
    }
}

impl PartialOrd for U256 {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl U256 {
    pub const ZERO: U256 = U256([0; 4]);
    pub const ONE: U256 = U256([1, 0, 0, 0]);
    pub const MAX: U256 = U256([u64::MAX; 4]);

    pub fn from_le_bytes(b: &[u8; 32]) -> Self {
        let mut l = [0u64; 4];
        for (i, limb) in l.iter_mut().enumerate() {
            let mut w = [0u8; 8];
            w.copy_from_slice(&b[i * 8..i * 8 + 8]);
            *limb = u64::from_le_bytes(w);
        }
        U256(l)
    }

    pub fn from_be_bytes(b: &[u8; 32]) -> Self {
        let mut l = [0u64; 4];
        for (i, limb) in l.iter_mut().enumerate() {
            let mut w = [0u8; 8];
            w.copy_from_slice(&b[24 - i * 8..32 - i * 8]);
            *limb = u64::from_be_bytes(w);
        }
        U256(l)
    }

    pub fn to_be_bytes(&self) -> [u8; 32] {
        let mut b = [0u8; 32];
        for i in 0..4 {
            b[24 - i * 8..32 - i * 8].copy_from_slice(&self.0[i].to_be_bytes());
        }
        b
    }

    pub fn is_zero(&self) -> bool {
        self.0 == [0; 4]
    }

    /// Number of significant bits.
    #[expect(clippy::cast_possible_truncation, reason = "four limbs")]
    pub fn bits(&self) -> u32 {
        for i in (0..4).rev() {
            if self.0[i] != 0 {
                return 64 * i as u32 + 64 - self.0[i].leading_zeros();
            }
        }
        0
    }

    pub fn overflowing_add(&self, o: &Self) -> (Self, bool) {
        let mut r = [0u64; 4];
        let mut c = 0u64;
        for i in 0..4 {
            let (a, c1) = self.0[i].overflowing_add(o.0[i]);
            let (a, c2) = a.overflowing_add(c);
            r[i] = a;
            c = (c1 | c2) as u64;
        }
        (U256(r), c != 0)
    }

    pub fn wrapping_sub(&self, o: &Self) -> Self {
        let mut r = [0u64; 4];
        let mut b = 0u64;
        for i in 0..4 {
            let (a, b1) = self.0[i].overflowing_sub(o.0[i]);
            let (a, b2) = a.overflowing_sub(b);
            r[i] = a;
            b = (b1 | b2) as u64;
        }
        U256(r)
    }

    pub fn shl(&self, n: u32) -> Self {
        let mut r = [0u64; 4];
        let (w, s) = ((n / 64) as usize, n % 64);
        for i in (w..4).rev() {
            r[i] = self.0[i - w] << s;
            if s > 0 && i > w {
                r[i] |= self.0[i - w - 1] >> (64 - s);
            }
        }
        U256(r)
    }

    pub fn shr(&self, n: u32) -> Self {
        let mut r = [0u64; 4];
        let (w, s) = ((n / 64) as usize, n % 64);
        for i in 0..4usize.saturating_sub(w) {
            r[i] = self.0[i + w] >> s;
            if s > 0 && i + w + 1 < 4 {
                r[i] |= self.0[i + w + 1] << (64 - s);
            }
        }
        U256(r)
    }

    /// Floor division by binary long division. Used once per difficulty period.
    pub fn div(&self, d: &Self) -> Self {
        assert!(!d.is_zero());
        if self < d {
            return U256::ZERO;
        }
        let mut shift = self.bits() - d.bits();
        let mut den = d.shl(shift);
        let mut rem = *self;
        let mut q = U256::ZERO;
        loop {
            if rem >= den {
                rem = rem.wrapping_sub(&den);
                q.0[(shift / 64) as usize] |= 1 << (shift % 64);
            }
            if shift == 0 {
                return q;
            }
            shift -= 1;
            den = den.shr(1);
        }
    }

    /// `floor(self * m / d)`, or `None` if the result does not fit 256 bits.
    /// The product is kept at full width.
    #[expect(clippy::cast_possible_truncation, reason = "the rest is carried on")]
    pub fn mul_div_u32(&self, m: u32, d: u32) -> Option<Self> {
        let mut p = [0u64; 5];
        let mut c = 0u128;
        for i in 0..4 {
            c += self.0[i] as u128 * m as u128;
            p[i] = c as u64;
            c >>= 64;
        }
        p[4] = c as u64;
        let mut r = 0u128;
        for limb in p.iter_mut().rev() {
            let cur = (r << 64) | *limb as u128;
            *limb = (cur / d as u128) as u64;
            r = cur % d as u128;
        }
        if p[4] != 0 {
            return None;
        }
        Some(U256([p[0], p[1], p[2], p[3]]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shifts_and_division() {
        let a = U256([0x1234_5678_9abc_def0, 0x0fed_cba9_8765_4321, 7, 1 << 60]);
        for n in [0u32, 1, 63, 64, 65, 127, 200, 255] {
            let back = a.shr(n).shl(n);
            assert_eq!(back.shr(n), a.shr(n));
        }
        let d = U256([3, 0, 0, 0]);
        let q = a.div(&d);
        // q*3 <= a < q*3+3
        let q3 = q.overflowing_add(&q).0.overflowing_add(&q).0;
        assert!(q3 <= a);
        assert!(a.wrapping_sub(&q3) < d);
        assert_eq!(a.div(&d), a.mul_div_u32(1, 3).unwrap());
        assert_eq!(U256::MAX.mul_div_u32(2, 1), None);
        assert_eq!(U256::MAX.mul_div_u32(4, 4), Some(U256::MAX));
    }
}
