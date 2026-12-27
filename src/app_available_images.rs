//! The list of available images of a document. Files that it has loaded once
//! stand here by address and CORS mode, and an image that asks for one of them
//! again shows it at once, without a request.
use super::*;
use crate::http::image_request::ImageKey;
use crate::image::DecodedImage;

#[cfg(test)]
#[path = "app_available_images_tests.rs"]
mod tests;

struct File { asset: DecodedImage, bytes: usize, used: u64 }

#[derive(Default)]
pub(super) struct List { epoch: u64, files: HashMap<ImageKey, File>, bytes: usize, uses: u64 }

fn copy(asset: &DecodedImage) -> DecodedImage {
    DecodedImage { bitmap: asset.bitmap.clone(), animation: asset.animation.clone(), notice: asset.notice.clone() }
}

impl List {
    /// The files of another document go.
    pub(super) fn begin(&mut self, epoch: u64) {
        if self.epoch != epoch { *self = Self { epoch, ..Self::default() }; }
    }

    /// Those that no image has asked for the longest go if all together are
    /// more than the pictures of a document may be.
    pub(super) fn insert(&mut self, epoch: u64, key: ImageKey, asset: &DecodedImage) {
        let Ok(bytes) = asset.retained_bytes() else { return };
        let bytes = bytes.saturating_add(key.address.len()).saturating_add(std::mem::size_of::<(ImageKey, File)>());
        if self.epoch != epoch || self.files.try_reserve(1).is_err() { return; }
        self.uses += 1;
        self.bytes = self.bytes.saturating_add(bytes);
        if let Some(earlier) = self.files.insert(key, File { asset: copy(asset), bytes, used: self.uses }) { self.bytes -= earlier.bytes; }
        while self.bytes > loader::MAX_DECODED_IMAGE_BYTES {
            let Some(oldest) = self.files.iter().min_by_key(|(_, file)| file.used).map(|(key, _)| key.clone()) else { return };
            if let Some(file) = self.files.remove(&oldest) { self.bytes -= file.bytes; }
        }
    }

    pub(super) fn get(&mut self, epoch: u64, key: &ImageKey) -> Option<DecodedImage> {
        if self.epoch != epoch { return None; }
        let file = self.files.get_mut(key)?;
        self.uses += 1;
        file.used = self.uses;
        Some(copy(&file.asset))
    }

    #[cfg(test)]
    pub(super) fn clear(&mut self) { *self = Self { epoch: self.epoch, ..Self::default() }; }
}

/// What the file of a job is called in the list, and where it is.
pub(super) fn key(job: &Job) -> Option<(ImageKey, Location)> {
    let request = &job.request;
    if !matches!(job.slot, Slot::ScriptImage | Slot::ResponsiveImage) || request.source.trim().is_empty()
        || crate::image_data::is_data(&request.source) { return None; }
    let target = request.policy.upgrade_resource(usize::MAX, &navigation::resolve(&request.source, &request.base).ok()?).ok()?;
    Some((ImageKey::new(&target, request.marks), target))
}

/// Whether the page may still show a file from there. If not, the request
/// goes its usual way and reports the reason.
pub(super) fn permitted(job: &Job, target: &Location) -> bool {
    let (policy, origin) = (&job.request.policy, &job.request.origin);
    job.enabled && match &target.url {
        Some(url) => policy.web_origin(origin).is_some_and(|origin| policy.check_network_image(usize::MAX, &origin, url).is_ok())
            && job.blocking.check(url).is_ok(),
        None => origin.url.is_none() && policy.allows_image(usize::MAX, target).is_ok(),
    }
}
