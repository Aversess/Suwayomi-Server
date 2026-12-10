package suwayomi.tachidesk.slicing

import kotlin.math.ceil
import kotlin.math.roundToInt

/**
 * Chooses seams by dynamic programming over a band-pruned candidate set.
 *
 * The cost of a plan is the sum of `qualityWeight * (1 - quality)` over its seams plus a height term
 * per slice. Coverage is a hard constraint (exact, contiguous, no dropped rows) and quality weight
 * dominates the height term, which encodes the agreed ladder: content coverage first, visual cut
 * quality second, preferred heights third. There is no slice-count limit anywhere.
 */
class SlicePlanner(
    private val config: SliceConfig = SliceConfig(),
) {
    fun plan(
        strip: RowStrip,
        outputWidth: Int = strip.width,
    ): SlicePlan {
        val qualities = CutScorer(config).qualities(strip)
        return plan(outputWidth, strip.height, qualities)
    }

    fun plan(
        width: Int,
        height: Int,
        qualities: DoubleArray,
    ): SlicePlan {
        require(width > 0 && height > 0) { "empty image" }
        require(qualities.size == height + 1) { "expected ${height + 1} boundary qualities, got ${qualities.size}" }

        if (height <= config.minSlicePixels * 2) return uniformPlan(width, height, qualities, 1)

        val bounds =
            buildList {
                add(0)
                addAll(selectCandidates(height, qualities))
                add(height)
            }
        val n = bounds.size
        val dp = DoubleArray(n) { Double.POSITIVE_INFINITY }
        val prev = IntArray(n) { -1 }
        dp[0] = 0.0

        for (i in 1 until n) {
            val y = bounds[i]
            val cutCost = if (y == height) 0.0 else config.qualityWeight * (1.0 - qualities[y]) + config.cutPenalty
            var j = i - 1
            while (j >= 0) {
                val sliceHeight = y - bounds[j]
                if (sliceHeight > config.maxSliceSearch) break
                if (sliceHeight >= config.minSlicePixels && dp[j].isFinite()) {
                    val candidate = dp[j] + cutCost + heightPenalty(sliceHeight)
                    if (candidate < dp[i]) {
                        dp[i] = candidate
                        prev[i] = j
                    }
                }
                j--
            }
        }

        if (dp[n - 1].isInfinite()) {
            val count = maxOf(1, ceil(height.toDouble() / config.preferredSliceHeight).roundToInt())
            return uniformPlan(width, height, qualities, count)
        }

        val path = ArrayList<Int>()
        var at = n - 1
        while (at >= 0) {
            path.add(at)
            at = prev[at]
        }
        path.reverse()
        if (path.first() != 0) return uniformPlan(width, height, qualities, 1)

        val slices = ArrayList<Slice>(path.size - 1)
        val cuts = ArrayList<CutDecision>(path.size - 1)
        for (k in 0 until path.size - 1) {
            val start = bounds[path[k]]
            val end = bounds[path[k + 1]]
            slices += Slice(k, start, end - start)
            if (end != height) {
                cuts +=
                    CutDecision(
                        y = end,
                        quality = qualities[end],
                        kind = kindOf(qualities[end]),
                        heightCost = heightPenalty(end - start),
                    )
            }
        }
        return SlicePlan(width, height, slices, cuts, dp[n - 1])
    }

    private fun kindOf(quality: Double): CutKind =
        when {
            quality >= GUTTER_KIND_MIN -> CutKind.GUTTER
            quality >= QUIET_KIND_MIN -> CutKind.QUIET
            else -> CutKind.FORCED
        }

    /**
     * Keeps the best few seams per band, at least [SliceConfig.candidateMinSeparation] apart, so a wide
     * gutter contributes several usable seams instead of one. This bounds DP work; it never limits the
     * number of slices.
     */
    private fun selectCandidates(
        height: Int,
        qualities: DoubleArray,
    ): List<Int> {
        val low = config.minSlicePixels
        val high = height - config.minSlicePixels
        if (high <= low) return emptyList()
        val chosen = ArrayList<Int>()
        val bands = (height + config.candidateBandHeight - 1) / config.candidateBandHeight
        val bandRows = ArrayList<Int>()
        for (band in 0 until bands) {
            bandRows.clear()
            val from = maxOf(low, band * config.candidateBandHeight)
            val to = minOf(high, (band + 1) * config.candidateBandHeight - 1)
            if (from > to) continue
            for (y in from..to) bandRows += y
            bandRows.sortByDescending { qualities[it] }
            val picked = ArrayList<Int>(config.candidatesPerBand)
            for (y in bandRows) {
                if (picked.size >= config.candidatesPerBand) break
                if (picked.all { kotlin.math.abs(it - y) >= config.candidateMinSeparation }) picked += y
            }
            chosen += picked
        }
        chosen.sort()
        return chosen
    }

    private fun uniformPlan(
        width: Int,
        height: Int,
        qualities: DoubleArray,
        count: Int,
    ): SlicePlan {
        val target = maxOf(1, count)
        val slices = ArrayList<Slice>(target)
        var y = 0
        for (k in 0 until target) {
            val end = if (k == target - 1) height else ((height.toLong() * (k + 1)) / target).toInt()
            if (end <= y) continue
            slices += Slice(slices.size, y, end - y)
            y = end
        }
        if (y < height) {
            val last = slices.removeAt(slices.size - 1)
            slices += Slice(last.index, last.sourceY, height - last.sourceY)
        }
        val cuts =
            slices.dropLast(1).map { slice ->
                val end = slice.sourceEnd
                CutDecision(end, qualities[end], CutKind.FORCED, heightPenalty(slice.height))
            }
        return SlicePlan(width, height, slices, cuts, Double.POSITIVE_INFINITY)
    }

    private fun heightPenalty(sliceHeight: Int): Double =
        when {
            sliceHeight < config.minSliceHeight -> {
                val shortfall = (config.minSliceHeight - sliceHeight).toDouble() / config.minSliceHeight
                config.heightWeight * shortfall * shortfall
            }

            sliceHeight > config.maxSliceHeight -> {
                val overshoot = (sliceHeight - config.maxSliceHeight).toDouble() / config.maxSliceHeight
                val curve = if (overshoot <= 1.0) overshoot * overshoot else overshoot * overshoot * overshoot
                config.heightWeight * curve
            }

            else -> {
                val drift = (sliceHeight - config.preferredSliceHeight).toDouble() / config.preferredSliceHeight
                config.balanceWeight * drift * drift
            }
        }

    companion object {
        private const val GUTTER_KIND_MIN = 0.60
        private const val QUIET_KIND_MIN = 0.20
    }
}
