package suwayomi.tachidesk.slicing

/** One output image: rows [sourceY, sourceY + height) of the source, in reading order. */
data class Slice(
    val index: Int,
    val sourceY: Int,
    val height: Int,
) {
    val sourceEnd: Int get() = sourceY + height
}

enum class CutKind {
    /** Seam inside flat paper. */
    GUTTER,

    /** Seam through the quietest available art rows. */
    QUIET,

    /** Height pressure outweighed visual quality; content is still preserved. */
    FORCED,
}

data class CutDecision(
    val y: Int,
    val quality: Double,
    val kind: CutKind,
    val heightCost: Double,
)

/**
 * The slicing plan for one image. Construction enforces exact contiguous coverage of
 * `[0, sourceHeight)` in ascending reading order, which is the engine's hard invariant.
 */
class SlicePlan(
    val sourceWidth: Int,
    val sourceHeight: Int,
    val slices: List<Slice>,
    val cuts: List<CutDecision>,
    val totalCost: Double,
) {
    init {
        require(sourceWidth > 0 && sourceHeight > 0) { "empty source" }
        require(slices.isNotEmpty()) { "a plan needs at least one slice" }
        require(slices.first().sourceY == 0) { "plan must start at row 0, starts at ${slices.first().sourceY}" }
        require(slices.last().sourceEnd == sourceHeight) {
            "plan must end at $sourceHeight, ends at ${slices.last().sourceEnd}"
        }
        require(cuts.size == slices.size - 1) { "expected ${slices.size - 1} cuts, got ${cuts.size}" }
        slices.forEachIndexed { i, slice ->
            require(slice.index == i) { "slice $i has index ${slice.index}" }
            require(slice.height > 0) { "slice $i is empty" }
            if (i > 0) {
                require(slice.sourceY == slices[i - 1].sourceEnd) {
                    "slice $i starts at ${slice.sourceY}, previous ends at ${slices[i - 1].sourceEnd}"
                }
            }
        }
    }

    val sliceCount: Int get() = slices.size
}
