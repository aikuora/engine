//! What opening sealed bytes needs.

/// Sealed bytes to open: the key they name, HPKE's encapsulated key and ciphertext, and the `info`
/// they must have been sealed with.
pub struct Sealing<'a> {
    pub key: &'a str,
    pub enc: &'a [u8],
    pub ciphertext: &'a [u8],
    pub info: &'a [u8],
}
