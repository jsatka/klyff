//! Stable signed-distance encoding parameters shared by CPU and GPU generators.

/// Generator ABI version used by persistent atlas/cache keys.
///
/// Bump this when public binary data layouts or the meaning of public fields change.
pub const GENERATOR_ABI_VERSION: u32 = 1;

/// Generator algorithm version used by persistent atlas/cache keys.
///
/// Bump this whenever identical inputs may produce materially different texels.
pub const GENERATOR_ALGORITHM_VERSION: u32 = 2;

/// Canonical outline sampling density used by the Poker Director effects atlas.
pub const CANONICAL_TEXELS_PER_EM: u32 = 64;

/// Supported one-sided signed-distance range tiers at the canonical density.
pub const CANONICAL_RANGE_TIERS_TEXELS: [u32; 5] = [4, 8, 16, 32, 64];

/// Parameters for mapping signed distances to an unsigned normalized texture channel.
///
/// A signed distance of zero maps to `0.5`. Positive distances are inside the outline and
/// negative distances are outside. `range_texels` is a *one-sided* range: both
/// `-range_texels` and `+range_texels` are representable, mapping to 0 and 1 respectively.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MtsdfEncoding {
    texels_per_em: u32,
    range_texels: u32,
}

impl MtsdfEncoding {
    /// Creates a validated signed-distance encoding.
    pub fn new(texels_per_em: u32, range_texels: u32) -> Result<Self, MtsdfEncodingError> {
        if texels_per_em == 0 {
            return Err(MtsdfEncodingError::ZeroTexelsPerEm);
        }
        if range_texels == 0 {
            return Err(MtsdfEncodingError::ZeroRange);
        }
        Ok(Self {
            texels_per_em,
            range_texels,
        })
    }

    /// Creates an encoding for one of [`CANONICAL_RANGE_TIERS_TEXELS`].
    pub fn canonical(range_texels: u32) -> Result<Self, MtsdfEncodingError> {
        if !CANONICAL_RANGE_TIERS_TEXELS.contains(&range_texels) {
            return Err(MtsdfEncodingError::UnsupportedCanonicalRange { range_texels });
        }
        Self::new(CANONICAL_TEXELS_PER_EM, range_texels)
    }

    /// Picks the smallest canonical tier that covers `required_range_em`.
    pub fn canonical_for_required_range_em(
        required_range_em: f32,
    ) -> Result<Self, MtsdfEncodingError> {
        if !required_range_em.is_finite() || required_range_em < 0.0 {
            return Err(MtsdfEncodingError::InvalidRequiredRangeEm);
        }
        let required_texels = required_range_em * CANONICAL_TEXELS_PER_EM as f32;
        let Some(range_texels) = CANONICAL_RANGE_TIERS_TEXELS
            .into_iter()
            .find(|tier| *tier as f32 >= required_texels)
        else {
            return Err(MtsdfEncodingError::RequiredRangeTooLarge);
        };
        Self::canonical(range_texels)
    }

    pub const fn texels_per_em(self) -> u32 {
        self.texels_per_em
    }

    pub const fn range_texels(self) -> u32 {
        self.range_texels
    }

    /// One-sided signed-distance range in em.
    pub fn range_em(self) -> f32 {
        self.range_texels as f32 / self.texels_per_em as f32
    }

    /// Maps a signed em distance into the normalized texture representation.
    pub fn encode_distance_em(self, distance_em: f32) -> f32 {
        (0.5 + distance_em / (2.0 * self.range_em())).clamp(0.0, 1.0)
    }

    /// Reconstructs a signed em distance from the normalized texture representation.
    pub fn decode_distance_em(self, encoded: f32) -> f32 {
        (encoded - 0.5) * (2.0 * self.range_em())
    }

    pub(crate) fn encode_font_units(self, distance: f32, units_per_em: f32) -> f32 {
        self.encode_distance_em(distance / units_per_em)
    }

    pub(crate) fn distance_scale_for_font_units(self, units_per_em: f32) -> f32 {
        1.0 / (2.0 * self.range_em() * units_per_em)
    }
}

impl Default for MtsdfEncoding {
    fn default() -> Self {
        // This is equivalent to the original generator's +/-0.5 em encoding.
        Self {
            texels_per_em: CANONICAL_TEXELS_PER_EM,
            range_texels: 32,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MtsdfEncodingError {
    ZeroTexelsPerEm,
    ZeroRange,
    UnsupportedCanonicalRange { range_texels: u32 },
    InvalidRequiredRangeEm,
    RequiredRangeTooLarge,
}

impl std::fmt::Display for MtsdfEncodingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ZeroTexelsPerEm => write!(f, "texels_per_em must be greater than zero"),
            Self::ZeroRange => write!(f, "range_texels must be greater than zero"),
            Self::UnsupportedCanonicalRange { range_texels } => write!(
                f,
                "{range_texels} is not one of the supported canonical range tiers"
            ),
            Self::InvalidRequiredRangeEm => {
                write!(f, "required range must be finite and non-negative")
            }
            Self::RequiredRangeTooLarge => write!(
                f,
                "required range exceeds the largest supported canonical tier"
            ),
        }
    }
}

impl std::error::Error for MtsdfEncodingError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_encoding_has_expected_endpoints() {
        let encoding = MtsdfEncoding::canonical(8).unwrap();
        assert_eq!(encoding.range_em(), 0.125);
        assert_eq!(encoding.encode_distance_em(-0.125), 0.0);
        assert_eq!(encoding.encode_distance_em(0.0), 0.5);
        assert_eq!(encoding.encode_distance_em(0.125), 1.0);
        assert_eq!(encoding.decode_distance_em(0.0), -0.125);
        assert_eq!(encoding.decode_distance_em(0.5), 0.0);
        assert_eq!(encoding.decode_distance_em(1.0), 0.125);
    }

    #[test]
    fn canonical_tier_selection_rounds_up() {
        assert_eq!(
            MtsdfEncoding::canonical_for_required_range_em(0.126)
                .unwrap()
                .range_texels(),
            16
        );
        assert!(MtsdfEncoding::canonical_for_required_range_em(1.01).is_err());
    }
}
