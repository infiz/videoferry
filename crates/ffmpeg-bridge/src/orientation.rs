use ffmpeg_next as ffmpeg;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Orientation {
    Normal,
    FlipHorizontal,
    Rotate180,
    FlipVertical,
    Transpose,
    RotateClockwise,
    Transverse,
    RotateCounterClockwise,
}

impl Orientation {
    pub(super) const fn filter_prefix(self) -> &'static str {
        match self {
            Self::Normal => "",
            Self::FlipHorizontal => "hflip,",
            Self::Rotate180 => "hflip,vflip,",
            Self::FlipVertical => "vflip,",
            Self::Transpose => "transpose=clock,hflip,",
            Self::RotateClockwise => "transpose=clock,",
            Self::Transverse => "transpose=clock,vflip,",
            Self::RotateCounterClockwise => "transpose=cclock,",
        }
    }

    pub(super) const fn swaps_axes(self) -> bool {
        matches!(
            self,
            Self::Transpose
                | Self::RotateClockwise
                | Self::Transverse
                | Self::RotateCounterClockwise
        )
    }

    pub(super) fn dimensions<T>(self, width: T, height: T) -> (T, T) {
        if self.swaps_axes() {
            (height, width)
        } else {
            (width, height)
        }
    }

    pub(super) fn from_frame(frame: &ffmpeg::frame::Video) -> Self {
        frame
            .side_data(ffmpeg::util::frame::side_data::Type::DisplayMatrix)
            .map_or(Self::Normal, |matrix| Self::from_matrix(matrix.data()))
    }

    // A container display matrix belongs to the stream, not necessarily to
    // individual decoded frames. Read it before sizing the encoder.
    pub(super) fn from_stream(stream: &ffmpeg::Stream<'_>) -> Self {
        stream
            .side_data()
            .find(|data| data.kind() == ffmpeg::codec::packet::side_data::Type::DisplayMatrix)
            .map_or(Self::Normal, |matrix| Self::from_matrix(matrix.data()))
    }

    fn from_matrix(matrix: &[u8]) -> Self {
        match [0, 1, 3, 4].map(|index| matrix_axis(matrix, index)) {
            [Some(a), Some(b), Some(d), Some(e)] => orientation_from_axes(a, b, d, e),
            _ => Self::Normal,
        }
    }
}

fn matrix_axis(matrix: &[u8], index: usize) -> Option<i8> {
    let start = index.checked_mul(size_of::<i32>())?;
    let bytes: [u8; 4] = matrix
        .get(start..start + size_of::<i32>())?
        .try_into()
        .ok()?;
    let value = i32::from_ne_bytes(bytes);
    Some(match value {
        ..=-32_768 => -1,
        32_768.. => 1,
        _ => 0,
    })
}

const fn orientation_from_axes(a: i8, b: i8, d: i8, e: i8) -> Orientation {
    match (a, b, d, e) {
        (-1, 0, 0, 1) => Orientation::FlipHorizontal,
        (-1, 0, 0, -1) => Orientation::Rotate180,
        (1, 0, 0, -1) => Orientation::FlipVertical,
        (0, 1, 1, 0) => Orientation::Transpose,
        (0, 1, -1, 0) => Orientation::RotateClockwise,
        (0, -1, -1, 0) => Orientation::Transverse,
        (0, -1, 1, 0) => Orientation::RotateCounterClockwise,
        _ => Orientation::Normal,
    }
}

#[cfg(test)]
mod tests {
    use super::{Orientation, orientation_from_axes};

    #[test]
    fn maps_all_exif_display_matrices_to_python_transforms() {
        let cases = [
            ((1, 0, 0, 1), Orientation::Normal),
            ((-1, 0, 0, 1), Orientation::FlipHorizontal),
            ((-1, 0, 0, -1), Orientation::Rotate180),
            ((1, 0, 0, -1), Orientation::FlipVertical),
            ((0, 1, 1, 0), Orientation::Transpose),
            ((0, 1, -1, 0), Orientation::RotateClockwise),
            ((0, -1, -1, 0), Orientation::Transverse),
            ((0, -1, 1, 0), Orientation::RotateCounterClockwise),
        ];
        for ((a, b, d, e), expected) in cases {
            assert_eq!(orientation_from_axes(a, b, d, e), expected);
        }
    }

    #[test]
    fn rotated_exif_orientations_swap_layout_axes() {
        assert!(Orientation::Transpose.swaps_axes());
        assert!(Orientation::RotateClockwise.swaps_axes());
        assert!(Orientation::Transverse.swaps_axes());
        assert!(Orientation::RotateCounterClockwise.swaps_axes());
        assert!(!Orientation::Rotate180.swaps_axes());
    }

    #[test]
    fn translated_camera_matrix_rotates_pixels_counterclockwise() {
        let matrix = [0_i32, -65536, 0, 65536, 0, 0, 0, 251_658_240, 1 << 30];
        let bytes = matrix.map(i32::to_ne_bytes);
        let orientation = Orientation::from_matrix(bytes.as_flattened());
        assert_eq!(orientation.filter_prefix(), "transpose=cclock,");
        assert_eq!(orientation.dimensions(3840, 2160), (2160, 3840));
        assert_eq!(Orientation::from_matrix(&[0; 8]), Orientation::Normal);
    }
}
