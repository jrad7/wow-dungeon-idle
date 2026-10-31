// expect: use of a disallowed type `serde::de::Unexpected`
// deps: serde
// [ARCH-060] Review of 1.0.5: `Unexpected::Float` binds a float with no
// written type or literal, so only the type ban catches it.
pub struct E;
impl core::fmt::Display for E {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("e")
    }
}
impl core::fmt::Debug for E {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("e")
    }
}
impl std::error::Error for E {}
impl serde::de::Error for E {
    fn custom<T: core::fmt::Display>(_: T) -> Self {
        E
    }
    fn invalid_value(u: serde::de::Unexpected<'_>, _: &dyn serde::de::Expected) -> Self {
        if let serde::de::Unexpected::Float(x) = u
            && x.is_sign_negative()
        {
            return E;
        }
        E
    }
}
