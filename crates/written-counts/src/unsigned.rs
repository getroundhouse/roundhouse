use std::fmt::Display;

pub trait Unsigned: Copy + Display + sealed::Sealed {}

pub(crate) mod sealed {
    pub trait Sealed {
        fn widened(self) -> u128;
    }
}

macro_rules! unsigned {
    ($($integer:ty),*) => {
        $(
            impl sealed::Sealed for $integer {
                fn widened(self) -> u128 {
                    // No integer is wider than `u128`, so this never saturates.
                    u128::try_from(self).unwrap_or(u128::MAX)
                }
            }
            impl Unsigned for $integer {}
        )*
    };
}

unsigned!(u8, u16, u32, u64, u128, usize);
