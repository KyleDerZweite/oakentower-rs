use oakentower_rng::Random;
use std::collections::BTreeSet;

/// Items whose packs the running game client has already looked up.
///
/// From level 2 on, the first lookup of an item consumes two random words. The
/// client remembers the lookup until it is closed, so a run started right after
/// a restart draws differently from a later one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeReads {
    /// `None` once every item is known.
    pub(crate) known: Option<BTreeSet<String>>,
}

impl TypeReads {
    /// A freshly started client.
    pub fn new_session() -> Self {
        Self {
            known: Some(BTreeSet::new()),
        }
    }

    /// A client that has looked up every item, e.g. in earlier runs.
    pub fn complete() -> Self {
        Self { known: None }
    }

    pub(crate) fn read(&mut self, rng: &mut impl Random, item: &str) {
        if let Some(known) = &mut self.known
            && !known.contains(item)
        {
            known.insert(item.to_owned());
            rng.next_u32();
            rng.next_u32();
        }
    }
}
