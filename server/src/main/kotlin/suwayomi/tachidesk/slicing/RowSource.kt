package suwayomi.tachidesk.slicing

import java.awt.image.BufferedImage
import java.nio.file.Path
import javax.imageio.ImageIO

/** A row-addressable pixel source. Rows are returned as ARGB ints, row-major. */
interface RowSource : AutoCloseable {
    val width: Int
    val height: Int

    /** Returns rows [y0, y1) as an ARGB array of `width * (y1 - y0)`. */
    fun readRows(
        y0: Int,
        y1: Int,
    ): IntArray

    override fun close() = Unit
}

class ImageRowSource(
    private val image: BufferedImage,
) : RowSource {
    override val width: Int = image.width
    override val height: Int = image.height

    override fun readRows(
        y0: Int,
        y1: Int,
    ): IntArray {
        require(y0 >= 0 && y1 <= height && y0 < y1) { "row range [$y0, $y1) outside 0..$height" }
        return image.getRGB(0, y0, width, y1 - y0, null, 0, width)
    }
}

/**
 * File-backed source that decodes the JPEG once, horizontally subsampled by [columnStride].
 * Columns do not carry gutter information, so sampling them keeps analysis memory at
 * `width/stride * height * 4` bytes instead of a full-resolution raster.
 */
class SubsampledFileRowSource(
    path: Path,
    columnStride: Int,
) : RowSource {
    private val image: BufferedImage = Jpeg.readSubsampled(path, columnStride)
    override val width: Int = image.width
    override val height: Int = image.height

    override fun readRows(
        y0: Int,
        y1: Int,
    ): IntArray {
        require(y0 >= 0 && y1 <= height && y0 < y1) { "row range [$y0, $y1) outside 0..$height" }
        return image.getRGB(0, y0, width, y1 - y0, null, 0, width)
    }
}

fun openRowSource(
    path: Path,
    columnStride: Int,
): RowSource {
    ImageIO.setUseCache(false)
    return SubsampledFileRowSource(path, columnStride)
}
