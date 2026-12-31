//! SHA-256 based hashes used by Bitcoin.

pub type H256 = [u8; 32];

/// SHA-256 provider: the host function in a contract, a native crate outside.
pub trait Sha256 {
    fn sha256(&self, data: &[u8]) -> H256;
}

pub fn sha256d<S: Sha256>(s: &S, data: &[u8]) -> H256 {
    s.sha256(&s.sha256(data))
}

/// SHA256d of the concatenation of two 32-byte nodes.
pub fn node<S: Sha256>(s: &S, left: &H256, right: &H256) -> H256 {
    let mut pair = [0u8; 64];
    pair[..32].copy_from_slice(left);
    pair[32..].copy_from_slice(right);
    sha256d(s, &pair)
}

#[cfg(any(test, feature = "native"))]
pub struct Native;

#[cfg(any(test, feature = "native"))]
impl Sha256 for Native {
    fn sha256(&self, data: &[u8]) -> H256 {
        use sha2::Digest;
        sha2::Sha256::digest(data).into()
    }
}
