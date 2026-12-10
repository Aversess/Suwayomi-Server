package suwayomi.tachidesk.slicing

/**
 * Tunables for the slicing engine. Heights are preferences: [minSliceHeight] and [maxSliceHeight]
 * are never enforced by dropping content, only by a cost term inside the planner.
 *
 * Costs are commensurate by design: a seam costs `qualityWeight * (1 - quality)` and a slice costs
 * `heightWeight * overshoot^3` in the same units, so the planner's ordering is exactly the agreed
 * ladder - coverage (hard), cut quality, then preferred height.
 */
data class SliceConfig(
    val minSliceHeight: Int = 800,
    val maxSliceHeight: Int = 2400,
    val preferredSliceHeight: Int = 1600,
    /** Hard floor that only prevents degenerate 1-2 px slivers; never a content limit. */
    val minSlicePixels: Int = 32,
    /** Columns are sampled on analysis; gutters are full-width bands, so this loses nothing. */
    val analysisColumnStride: Int = 4,
    val gutterMaxStd: Double = 6.0,
    val gutterMaxEdge: Double = 3.0,
    val gutterMaxPaperDelta: Double = 12.0,
    val gutterMaxChroma: Double = 24.0,
    /** A gutter must be one flat tone across the row; art beside a bubble interior fails this. */
    val gutterMinFlatFraction: Double = 0.97,
    /** Paper runs shorter than this are not trusted as page gutters. */
    val gutterShortRun: Int = 6,
    /** Mean horizontal |dL| at which a row counts as fully busy. */
    val edgeSaturation: Double = 10.0,
    /** Ink fraction at which a row counts as fully inked. */
    val inkSaturation: Double = 0.30,
    /** Mean chroma at which a row counts as fully coloured. */
    val chromaSaturation: Double = 70.0,
    /** Best score a non-gutter row can reach; any gutter (>= 0.60) outranks it. */
    val quietWeight: Double = 0.55,
    val candidatesPerBand: Int = 3,
    val candidateBandHeight: Int = 128,
    val candidateMinSeparation: Int = 24,
    val qualityWeight: Double = 1.0,
    /** Cost of a slice exceeding [maxSliceHeight], per unit of `overshoot / maxSliceHeight` cubed. */
    val heightWeight: Double = 1.0,
    /** Pull toward [preferredSliceHeight] for slices already inside the band; breaks ties only. */
    val balanceWeight: Double = 0.03,
    /** Tiny cost per seam, so equal-quality plans keep fewer files. */
    val cutPenalty: Double = 0.002,
) {
    init {
        require(minSliceHeight > 0) { "minSliceHeight must be positive" }
        require(maxSliceHeight >= minSliceHeight) { "maxSliceHeight must be >= minSliceHeight" }
        require(preferredSliceHeight in minSliceHeight..maxSliceHeight) {
            "preferredSliceHeight must lie inside [minSliceHeight, maxSliceHeight]"
        }
        require(minSlicePixels > 0) { "minSlicePixels must be positive" }
        require(analysisColumnStride >= 1) { "analysisColumnStride must be >= 1" }
        require(candidatesPerBand >= 1) { "candidatesPerBand must be >= 1" }
        require(candidateBandHeight >= 8) { "candidateBandHeight must be >= 8" }
        require(gutterShortRun >= 1) { "gutterShortRun must be >= 1" }
        require(qualityWeight > 0) { "qualityWeight must be positive" }
        require(heightWeight >= 0 && balanceWeight >= 0 && cutPenalty >= 0) { "height weights must not be negative" }
    }

    /** Longest gap the planner will consider in one transition; taller slices stay reachable by chaining. */
    val maxSliceSearch: Int get() = maxOf(maxSliceHeight * 4, minSliceHeight * 4)
}
