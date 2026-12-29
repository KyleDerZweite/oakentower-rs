//! Derives the wire codec and field-by-field diff of a type from one list of its fields.

/// Implements `BinaryEncode` and `BinaryDecode` for a struct without deriving `DiffValue`.
///
/// Use when a struct has capture-session metadata that [`crate::run::diff::diff_runs`] skips.
macro_rules! record_struct_wire {
    ($name:ident { $($field:ident),+ $(,)? }) => {
        impl $crate::wire::BinaryEncode for $name {
            fn encode(
                &self,
                writer: &mut $crate::wire::BinaryWriter,
            ) -> Result<(), $crate::wire::WireError> {
                let Self { $($field),+ } = self;
                $($field.encode(writer)?;)+
                Ok(())
            }
        }

        impl $crate::wire::BinaryDecode for $name {
            fn decode(
                reader: &mut $crate::wire::BinaryReader<'_>,
            ) -> Result<Self, $crate::wire::WireError> {
                Ok(Self {
                    $($field: $crate::wire::BinaryDecode::decode(reader)?,)+
                })
            }
        }
    };
}

/// Implements `BinaryEncode`, `BinaryDecode` and `DiffValue` for a struct.
///
/// The fields are stored in the listed order. A missing field does not compile.
macro_rules! record_struct {
    ($name:ident { $($field:ident),+ $(,)? }) => {
        $crate::run::codec::record_struct_wire!($name { $($field),+ });
        $crate::run::diff::diff_struct!($name { $($field),+ });
    };
}

/// Implements `variant_name`, `BinaryEncode`, `BinaryDecode` and `DiffValue` for an enum.
///
/// Each variant is stored as its `u8` tag followed by its fields in the listed order.
macro_rules! record_enum {
    ($name:ident { $($tag:literal => $variant:ident { $($field:ident),* }),+ $(,)? }) => {
        impl $name {
            pub const fn variant_name(&self) -> &'static str {
                match self {
                    $(Self::$variant { .. } => stringify!($variant),)+
                }
            }
        }

        impl $crate::wire::BinaryEncode for $name {
            fn encode(
                &self,
                writer: &mut $crate::wire::BinaryWriter,
            ) -> Result<(), $crate::wire::WireError> {
                match self {
                    $(Self::$variant { $($field),* } => {
                        writer.write_u8($tag);
                        $($field.encode(writer)?;)*
                    })+
                }
                Ok(())
            }
        }

        impl $crate::wire::BinaryDecode for $name {
            fn decode(
                reader: &mut $crate::wire::BinaryReader<'_>,
            ) -> Result<Self, $crate::wire::WireError> {
                match reader.read_u8()? {
                    $($tag => Ok(Self::$variant {
                        $($field: $crate::wire::BinaryDecode::decode(reader)?,)*
                    }),)+
                    tag => Err($crate::wire::WireError::InvalidEnumTag {
                        kind: stringify!($name),
                        tag,
                    }),
                }
            }
        }

        impl $crate::run::diff::DiffValue for $name {
            fn diff(
                &self,
                actual: &Self,
                ctx: &$crate::run::diff::DiffCtx,
                path: &str,
            ) -> Result<(), $crate::run::diff::RunDivergence> {
                let (expected_name, actual_name) = (self.variant_name(), actual.variant_name());
                if expected_name != actual_name {
                    return Err($crate::check::Divergence::new(
                        ctx.location,
                        path,
                        expected_name,
                        actual_name,
                    ));
                }
                match self {
                    $(Self::$variant { $($field),* } => {
                        $(
                            let expected = $field;
                            if let Self::$variant { $field: found, .. } = actual {
                                let path = format!("{path}.{}", stringify!($field));
                                $crate::run::diff::DiffValue::diff(expected, found, ctx, &path)?;
                            }
                        )*
                    })+
                }
                Ok(())
            }
        }
    };
}

pub(super) use {record_enum, record_struct, record_struct_wire};
