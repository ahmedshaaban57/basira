//! Programs that were made smaller, and open themselves when they start.

/// Gives the name of the packer and the program as it was before, or nothing if
/// it isn't packed in a way that Basira can open.
pub fn unpack(data: &[u8]) -> Option<(&'static str, Vec<u8>)> {
    let upx = || crate::upx::unpack(data).map(|inside| ("UPX", inside));
    let petite = || crate::petite::unpack(data).map(|inside| ("Petite", inside));
    upx().or_else(petite)
}
