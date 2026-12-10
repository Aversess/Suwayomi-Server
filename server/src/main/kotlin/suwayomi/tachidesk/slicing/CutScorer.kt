package suwayomi.tachidesk.slicing

import kotlin.math.abs
import kotlin.math.min

/**
 * Scores every horizontal boundary `y` (the seam between row `y-1` and row `y`) in 0..1, where 1 is a
 * seam that cannot be seen: the middle of a long paper gutter.
 *
 * Seam quality ladder, highest first:
 * 1. paper gutters - flat rows matching the page background, scored 0.60..1.00 by position in the run;
 * 2. other flat runs - solid black panel borders or fills, scored 0.50..0.80, visible only as a seam
 *    through a uniform tone;
 * 3. quiet art rows, capped at [SliceConfig.quietWeight] (0.55);
 * 4. busy art.
 *
 * Busyness is the worst of three signals - horizontal edge energy (lettering, hatching, bubble
 * outlines), ink coverage (solid strokes) and chroma (colour art) - and is grown by two rows on each
 * side so a single clean scan line inside a busy band is not mistaken for a gutter.
 */
class CutScorer(
    private val config: SliceConfig = SliceConfig(),
) {
    fun qualities(strip: RowStrip): DoubleArray {
        val height = strip.height
        val features = strip.features
        val quality = DoubleArray(height + 1)
        if (height < 2) return quality

        val edge = DoubleArray(height) { normalise(features[it].edge, config.edgeSaturation) }
        val ink = DoubleArray(height) { normalise(features[it].ink, config.inkSaturation) }
        val chroma = DoubleArray(height) { normalise(features[it].chroma, config.chromaSaturation) }
        val busyEdge = grow(edge)
        val busyInk = grow(ink)
        val busyChroma = grow(chroma)

        for (y in 1 until height) {
            val top = y - 1
            val busy = maxOf(busyEdge[top], busyEdge[y], busyInk[top], busyInk[y], busyChroma[top], busyChroma[y])
            var score = config.quietWeight * (1.0 - busy)
            if (abs(features[top].luma - features[y].luma) > BORDER_LUMA_STEP) score *= BORDER_GUARD
            quality[y] = score
        }

        var runStart = -1
        for (y in 0..height) {
            val flat = y < height && features[y].flat
            if (flat && runStart < 0) runStart = y
            if (!flat && runStart >= 0) {
                scoreRun(quality, features, runStart, y)
                runStart = -1
            }
        }
        return quality
    }

    private fun scoreRun(
        quality: DoubleArray,
        features: List<RowFeatures>,
        start: Int,
        end: Int,
    ) {
        val length = end - start
        val first = maxOf(start + 1, 1)
        val last = min(end - 1, quality.size - 2)
        if (first > last) return
        for (y in first..last) {
            val paper = features[y - 1].gutter && features[y].gutter
            val depth = min(y - start, end - y)
            val centreness = if (length <= 1) 0.0 else (depth.toDouble() / (length / 2.0)).coerceAtMost(1.0)
            var score = if (paper) GUTTER_FLOOR + GUTTER_SPAN * centreness else FLAT_FLOOR + FLAT_SPAN * centreness
            if (length < config.gutterShortRun) score = min(score, SHORT_RUN_CEILING)
            if (score > quality[y]) quality[y] = score
        }
    }

    private fun grow(values: DoubleArray): DoubleArray {
        val out = DoubleArray(values.size)
        for (i in values.indices) {
            var m = 0.0
            for (j in maxOf(0, i - GROW)..minOf(values.size - 1, i + GROW)) if (values[j] > m) m = values[j]
            out[i] = m
        }
        return out
    }

    private fun normalise(
        value: Double,
        saturation: Double,
    ): Double = if (saturation <= 0) 0.0 else (value / saturation).coerceIn(0.0, 1.0)

    companion object {
        private const val GROW = 2
        private const val GUTTER_FLOOR = 0.60
        private const val GUTTER_SPAN = 0.40
        private const val FLAT_FLOOR = 0.50
        private const val FLAT_SPAN = 0.30
        private const val SHORT_RUN_CEILING = 0.70
        private const val BORDER_LUMA_STEP = 24.0
        private const val BORDER_GUARD = 0.7
    }
}
