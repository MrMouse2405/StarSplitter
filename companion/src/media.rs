use gpui::*;
use lofty::file::{AudioFile, TaggedFileExt};
use std::{sync::Arc, time::Duration};
use windows::{Storage::StorageFile, core::HSTRING};

#[derive(Default)]
pub struct Metadata {
    pub cover: Option<Arc<Image>>,
    pub duration: Option<Duration>,
}

// Windows provides metadata for formats Lofty doesn't parse, notably WMA.
fn windows_duration(path: &str) -> Option<Duration> {
    let path = HSTRING::from(path.replace('/', "\\"));
    let file = StorageFile::GetFileFromPathAsync(&path).ok()?.get().ok()?;
    let props = file
        .Properties()
        .ok()?
        .GetMusicPropertiesAsync()
        .ok()?
        .get()
        .ok()?;
    let ticks = u64::try_from(props.Duration().ok()?.Duration).ok()?;
    Some(Duration::from_nanos(ticks.checked_mul(100)?))
}

pub fn read(path: &str) -> Metadata {
    let mut result = Metadata::default();
    if let Ok(file) = lofty::read_from_path(path) {
        result.duration = Some(file.properties().duration()).filter(|d| !d.is_zero());
        for picture in file.tags().iter().flat_map(|t| t.pictures()) {
            let data = picture.data();
            let format = if data.starts_with(&[255, 216]) {
                ImageFormat::Jpeg
            } else if data.starts_with(b"\x89PNG") {
                ImageFormat::Png
            } else {
                continue;
            };
            result.cover = Some(Arc::new(Image::from_bytes(format, data.to_vec())));
            break;
        }
    }
    if result.duration.is_none() {
        result.duration = windows_duration(path).filter(|d| !d.is_zero());
    }
    result
}

pub fn cover(image: Option<Arc<Image>>, side: f32) -> Option<Div> {
    let image = image?;
    Some(
        div()
            .size(px(side))
            .flex_shrink_0()
            .rounded(px(if side > 60. { 14. } else { 5. }))
            .overflow_hidden()
            .child(img(image).size_full().object_fit(ObjectFit::Cover)),
    )
}
