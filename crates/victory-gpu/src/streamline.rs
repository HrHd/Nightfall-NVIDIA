//! What DLSS frame generation would show (none in this tree): the panel and
//! the menu ask for these, so their shape is kept until it is ported.
pub(crate) fn shown_per_frame() -> u32 {
    1
}

/// Whether frame generation is generating now.
pub(crate) fn framegen_live() -> bool {
    false
}

/// Frame generation is not ported: the menu's switch is kept only.
pub(crate) fn set_framegen(_value: u32) {}
