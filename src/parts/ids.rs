/// A handle to a part in [`crate::parts::MapParts`]. Objects use it to name
/// their part.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MapPartId(pub(crate) crate::collection::Key);

crate::collection::plain_handle!(MapPartId => crate::parts::MapPart);
