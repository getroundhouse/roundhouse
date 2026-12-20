/// An enum of `$name`, with a variant for each name after it, and `ALL`, in the order they're declared, which is the
/// spec table's. The enum and every variant take a doc.
macro_rules! named {
    ($(#[doc = $doc:literal])+ $name:ident { $($(#[doc = $each:literal])+ $variant:ident,)+ }) => {
        $(#[doc = $doc])+
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name {
            $($(#[doc = $each])+ $variant,)+
        }

        impl $name {
            #[cfg(any(test, feature = "testing"))]
            pub const ALL: &[$name] = &[$($name::$variant,)+];
        }
    };
}

pub(crate) use named;
