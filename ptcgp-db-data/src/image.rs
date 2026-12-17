//! Every image the data references.

/// An image file the data references, such as a card front or a pack logo.
///
/// URLs are pinned to the image repository's commit and end in a `#<hash>` fragment naming the
/// file's content. Browsers never send the fragment, so the URL loads as usual. It lets a cache
/// recognise an image whose content is unchanged even after its URL moves to a newer commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Image {
    pub(crate) url: &'static str,
    pub(crate) bytes: u32,
}

impl Image {
    /// Every image the data references and the repository has, each once, sorted by URL.
    ///
    /// The same URLs the other types return (e.g. [`CardVersion::image`](crate::CardVersion::image)),
    /// except for images not yet added to the repository, which are left out.
    pub const ALL: &[Self] = crate::data::IMAGES;

    /// The image's URL.
    pub const fn url(&self) -> &'static str {
        self.url
    }

    /// The file's size in bytes.
    pub const fn bytes(&self) -> u32 {
        self.bytes
    }
}
