package suwayomi.tachidesk.slicing

import kotlin.math.abs
import kotlin.math.sqrt

/** A measured page: per-row features plus the page background tone. */
class RowStrip(
    val width: Int,
    val height: Int,
    val paperLuma: Double,
    /** Median tone of the side margins; the second paper reference for full-bleed pages. */
    val marginPaper: Double,
    val features: List<RowFeatures>,
) {
    fun featureAt(y: Int): RowFeatures = features[y]
}

class RowAnalyzer(
    private val config: SliceConfig = SliceConfig(),
) {
    fun analyze(source: RowSource): RowStrip {
        val width = source.width
        val height = source.height
        require(width > 0 && height > 0) { "empty image" }
        val margin = maxOf(1, width / 25)
        val raw = ArrayList<RowFeatures>(height)
        val histogram = IntArray(256)
        val global = IntArray(256)
        var y = 0
        while (y < height) {
            val rows = minOf(BAND_ROWS, height - y)
            val pixels = source.readRows(y, y + rows)
            for (r in 0 until rows) {
                java.util.Arrays.fill(histogram, 0)
                raw += measureRow(y + r, pixels, r * width, width, margin, histogram)
                for (tone in 0..255) global[tone] += histogram[tone]
            }
            y += rows
        }

        var modeTone = 0
        for (tone in 1..255) if (global[tone] > global[modeTone]) modeTone = tone
        val paper = modeTone.toDouble()
        val marginPaper = median(raw.map { it.marginLuma })
        val features =
            raw.map { f ->
                val flat =
                    f.std <= config.gutterMaxStd &&
                        f.edge <= config.gutterMaxEdge &&
                        f.flatFraction >= config.gutterMinFlatFraction &&
                        f.chroma <= config.gutterMaxChroma
                val paper =
                    abs(f.luma - paper) <= config.gutterMaxPaperDelta ||
                        abs(f.luma - marginPaper) <= config.gutterMaxPaperDelta
                when {
                    !flat -> f
                    paper -> f.copy(flat = true, gutter = true)
                    else -> f.copy(flat = true)
                }
            }
        return RowStrip(width, height, paper, marginPaper, features)
    }

    private fun measureRow(
        y: Int,
        pixels: IntArray,
        base: Int,
        width: Int,
        margin: Int,
        histogram: IntArray,
    ): RowFeatures {
        var sum = 0L
        var sumSq = 0L
        var chromaSum = 0L
        var edgeSum = 0L
        var ink = 0
        var marginSum = 0L
        var marginCount = 0
        var previous = -1
        for (x in 0 until width) {
            val c = pixels[base + x]
            val red = (c shr 16) and 0xFF
            val green = (c shr 8) and 0xFF
            val blue = c and 0xFF
            val luma = (red * 77 + green * 150 + blue * 29) shr 8
            sum += luma
            sumSq += luma.toLong() * luma
            histogram[luma]++
            chromaSum += maxOf(red, green, blue) - minOf(red, green, blue)
            if (luma < INK_LUMA) ink++
            if (x < margin || x >= width - margin) {
                marginSum += luma
                marginCount++
            }
            if (previous >= 0) edgeSum += abs(luma - previous)
            previous = luma
        }
        val mean = sum.toDouble() / width
        val variance = (sumSq.toDouble() / width - mean * mean).coerceAtLeast(0.0)
        var cumulative = 0
        var medianTone = 0
        for (tone in 0..255) {
            cumulative += histogram[tone]
            if (cumulative * 2 >= width) {
                medianTone = tone
                break
            }
        }
        var flat = 0
        val low = maxOf(0, medianTone - RowFeatures.FLAT_DELTA)
        val high = minOf(255, medianTone + RowFeatures.FLAT_DELTA)
        for (tone in low..high) flat += histogram[tone]
        return RowFeatures(
            y = y,
            luma = mean,
            std = sqrt(variance),
            chroma = chromaSum.toDouble() / width,
            edge = edgeSum.toDouble() / maxOf(1, width - 1),
            ink = ink.toDouble() / width,
            marginLuma = marginSum.toDouble() / maxOf(1, marginCount),
            flatFraction = flat.toDouble() / width,
        )
    }

    private fun median(values: List<Double>): Double {
        val sorted = values.sorted()
        val mid = sorted.size / 2
        return if (sorted.size % 2 == 0) (sorted[mid - 1] + sorted[mid]) / 2.0 else sorted[mid]
    }

    companion object {
        private const val BAND_ROWS = 512
        private const val INK_LUMA = 96
    }
}
