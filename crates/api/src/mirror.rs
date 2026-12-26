//! Types of the contract that repeat a simulator type with the same names.

/// An enum without fields, converted in both directions.
macro_rules! mirror_enum {
    ($(#[$meta:meta])* $name:ident = $other:path { $($(#[$doc:meta])* $variant:ident),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
        )]
        #[serde(rename_all = "snake_case")]
        pub enum $name {
            $($(#[$doc])* $variant,)+
        }

        impl From<$other> for $name {
            fn from(value: $other) -> Self {
                use $other as Other;
                match value {
                    $(Other::$variant => Self::$variant,)+
                }
            }
        }

        impl From<$name> for $other {
            fn from(value: $name) -> Self {
                match value {
                    $($name::$variant => Self::$variant,)+
                }
            }
        }
    };
}

/// A struct of numbers, converted in both directions. Fields that are left out are 0.
macro_rules! mirror_stats {
    (
        $(#[$meta:meta])* $name:ident = $other:path { $($field:ident),+ $(,)? }
        $(optional { $($(#[$doc:meta])* $optional:ident),+ })?
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
        #[serde(deny_unknown_fields, default)]
        pub struct $name {
            $(pub $field: f64,)+
            $($($(#[$doc])* pub $optional: Option<f64>,)+)?
        }

        impl $name {
            pub(crate) fn check(&self) -> Result<(), $crate::ApiError> {
                $($crate::error::amount(stringify!($field), self.$field)?;)+
                $($($crate::error::amount(stringify!($optional), self.$optional.unwrap_or(0.0))?;)+)?
                Ok(())
            }
        }

        impl From<$other> for $name {
            fn from(value: $other) -> Self {
                Self { $($field: value.$field,)+ $($($optional: value.$optional,)+)? }
            }
        }

        impl From<$name> for $other {
            fn from(value: $name) -> Self {
                Self { $($field: value.$field,)+ $($($optional: value.$optional,)+)? }
            }
        }
    };
}

pub(crate) use {mirror_enum, mirror_stats};
