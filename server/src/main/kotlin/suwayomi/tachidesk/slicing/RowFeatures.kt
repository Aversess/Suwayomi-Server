package suwayomi.tachidesk.slicing

/**
 * Per-row visual statistics, all measured on the sampled columns of the source row.
 *
 * [luma] is Rec.601 luminance in 0..255, [std] the luminance standard deviation, [chroma] the mean
 * (max channel - min channel), [edge] the mean |luma(x) - luma(x + stride)| horizontally, [ink] the
 * fraction of pixels darker than 96, and [marginLuma] the mean luminance of the row's left and right
 * page margins. [gutter] marks a row that is flat paper: low spread, no edges, tone equal to the page
 * background and little colour.
 */
data class RowFeatures(
    val y: Int,
    val luma: Double,
    val std: Double,
    val chroma: Double,
    val edge: Double,
    val ink: Double,
    val marginLuma: Double,
    /** Fraction of the row within +/-[FLAT_DELTA] of the row's median tone. */
    val flatFraction: Double,
    /** One flat tone across the row: paper gutter, solid black border, or a solid panel fill. */
    val flat: Boolean = false,
    /** Flat and matching the page background: a real paper gutter. */
    val gutter: Boolean = false,
) {
    companion object {
        const val FLAT_DELTA = 10
    }
}
