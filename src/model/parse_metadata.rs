use std::time;

use metaflac::{Tag, block::{StreamInfo, VorbisComment}};

use crate::model::new_types::Duration;

pub trait FromFlacMeta: Sized {
    fn from_vorbis_comment(vorbis: &VorbisComment) -> Option<Self>;
}

pub fn calculate_duration(tag: &Tag) -> Option<Duration> {
    let StreamInfo { total_samples, sample_rate, .. } = tag.get_streaminfo()?;
    total_samples.checked_mul(1000)
        .and_then(|s| s.checked_mul(*sample_rate as u64))
        .map(time::Duration::from_millis)
        .map(Duration::from)
}